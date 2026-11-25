//! Kopie bazy (21.11.2026 — logger jest głównym logiem Marka, QLog porzucony).
//!
//! Kopia = `VACUUM INTO` (spójna, także przy otwartej bazie i trwającej synchronizacji) → `PRAGMA quick_check` na
//! kopii → gzip (≈ 9× mniej: 92 MB → 10 MB). Katalog `kopie/` obok bazy, nazwa `log-<rodzaj>-<RRRRMMDD-GGMMSS>Z.sqlite.gz`
//! (czas UTC). Rodzaje: `dzienna` (sama, przy uruchomieniu okna, gdy ostatnia starsza niż ~20 h), `reczna` (przycisk,
//! `logger --backup`), `przed-schematem-N` (przed każdą zmianą schematu bazy).
//! Zostają: 7 najnowszych dziennych/ręcznych, z wcześniejszych — najnowsza z każdego z 4 kolejnych tygodni; kopii
//! „przed schematem” — 3 najnowsze. Odtworzenie: zamknąć program, `gunzip -k <kopia>`, podmienić `log.sqlite`
//! (i usunąć `log.sqlite-wal`, `log.sqlite-shm`).

use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

const KEEP_RECENT: usize = 7;
const KEEP_WEEKS: usize = 4;
const KEEP_SCHEMA: usize = 3;

#[derive(serde::Serialize, Clone, Debug)]
pub struct Kopia {
    pub name: String,
    pub path: String,
    pub size: u64,
    /// czas utworzenia (UTC, ISO 8601) — z nazwy pliku
    pub created: String,
    pub kind: String,
}

pub fn dir(db: &Path) -> PathBuf {
    db.with_file_name("kopie")
}

fn parse(name: &str) -> Option<(String, chrono::NaiveDateTime)> {
    let stem = name.strip_prefix("log-")?.strip_suffix("Z.sqlite.gz")?;
    let (kind, ts) = stem.rsplit_once('-').and_then(|(k, t)| k.rsplit_once('-').map(|(k2, d)| (k2.to_string(), format!("{d}-{t}"))))?;
    let t = chrono::NaiveDateTime::parse_from_str(&ts, "%Y%m%d-%H%M%S").ok()?;
    Some((kind, t))
}

/// Kopie w katalogu, od najnowszej.
pub fn list(db: &Path) -> Vec<Kopia> {
    let mut v: Vec<(chrono::NaiveDateTime, Kopia)> = fs::read_dir(dir(db))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let (kind, t) = parse(&name)?;
            let size = e.metadata().ok()?.len();
            Some((t, Kopia { path: e.path().display().to_string(), name, size, created: t.format("%Y-%m-%dT%H:%M:%SZ").to_string(), kind }))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// Nowa kopia: VACUUM INTO do pliku tymczasowego, sprawdzenie, spakowanie; plik tymczasowy usuwany zawsze.
pub fn make(conn: &Connection, db: &Path, kind: &str) -> Result<Kopia, String> {
    let d = dir(db);
    fs::create_dir_all(&d).map_err(|e| format!("katalog kopii {}: {e}", d.display()))?;
    let now = chrono::Utc::now();
    let name = format!("log-{kind}-{}Z.sqlite.gz", now.format("%Y%m%d-%H%M%S"));
    let fin = d.join(&name);
    if fin.exists() {
        return Err(format!("kopia {} już istnieje", fin.display()));
    }
    let tmp = d.join(format!(".tmp-{}.sqlite", std::process::id()));
    let _ = fs::remove_file(&tmp); // pozostałość po przerwanym zapisie tego samego procesu
    let r = (|| -> Result<(), String> {
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()]).map_err(|e| format!("VACUUM INTO: {e}"))?;
        let c = Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| format!("otwarcie kopii: {e}"))?;
        let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|e| format!("sprawdzenie kopii: {e}"))?;
        drop(c);
        if check != "ok" {
            return Err(format!("kopia uszkodzona: {check}"));
        }
        let mut src = BufReader::new(fs::File::open(&tmp).map_err(|e| e.to_string())?);
        let part = d.join(format!(".tmp-{}.gz", std::process::id()));
        let out = fs::File::create(&part).map_err(|e| format!("zapis kopii: {e}"))?;
        let mut gz = flate2::write::GzEncoder::new(BufWriter::new(out), flate2::Compression::new(6));
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = src.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            gz.write_all(&buf[..n]).map_err(|e| format!("pakowanie kopii: {e}"))?;
        }
        let w = gz.finish().map_err(|e| format!("pakowanie kopii: {e}"))?;
        w.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&part, &fin).map_err(|e| format!("zapis kopii: {e}"))?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(d.join(format!(".tmp-{}.gz", std::process::id())));
    r?;
    list(db).into_iter().find(|k| k.name == name).ok_or_else(|| "kopia zniknęła".into())
}

/// Usuwa stare kopie według zasad z nagłówka. Zwraca nazwy usuniętych.
pub fn prune(db: &Path) -> Vec<String> {
    let all = list(db); // od najnowszej
    let mut keep: Vec<&Kopia> = Vec::new();
    let (schema, regular): (Vec<&Kopia>, Vec<&Kopia>) = all.iter().partition(|k| k.kind.starts_with("przed-schematem"));
    keep.extend(schema.iter().take(KEEP_SCHEMA));
    keep.extend(regular.iter().take(KEEP_RECENT));
    let mut weeks: Vec<(i32, u32)> = Vec::new();
    for k in regular.iter().skip(KEEP_RECENT) {
        let Ok(t) = chrono::NaiveDateTime::parse_from_str(&k.created, "%Y-%m-%dT%H:%M:%SZ") else { continue };
        let w = chrono::Datelike::iso_week(&t.date());
        let key = (w.year(), w.week());
        if !weeks.contains(&key) && weeks.len() < KEEP_WEEKS {
            weeks.push(key);
            keep.push(k);
        }
    }
    let mut removed = Vec::new();
    for k in &all {
        if !keep.iter().any(|x| x.name == k.name) && fs::remove_file(&k.path).is_ok() {
            removed.push(k.name.clone());
        }
    }
    removed
}

/// Dzienna kopia, jeśli najnowsza (dowolnego rodzaju poza „przed schematem”) jest starsza niż `hours`.
pub fn if_due(conn: &Connection, db: &Path, hours: i64) -> Result<Option<Kopia>, String> {
    let last = list(db).into_iter().find(|k| !k.kind.starts_with("przed-schematem"));
    let due = match last.and_then(|k| chrono::NaiveDateTime::parse_from_str(&k.created, "%Y-%m-%dT%H:%M:%SZ").ok()) {
        Some(t) => chrono::Utc::now().naive_utc() - t > chrono::Duration::hours(hours),
        None => true,
    };
    if due { make(conn, db, "dzienna").map(Some) } else { Ok(None) }
}

/// Rozpakowanie kopii do wskazanego pliku (sprawdzenie i odtwarzanie ręczne / w testach).
pub fn unpack(gz: &Path, out: &Path) -> Result<(), String> {
    if out.exists() {
        return Err(format!("{} już istnieje", out.display()));
    }
    let mut d = flate2::read::GzDecoder::new(BufReader::new(fs::File::open(gz).map_err(|e| e.to_string())?));
    let mut w = BufWriter::new(fs::File::create(out).map_err(|e| e.to_string())?);
    std::io::copy(&mut d, &mut w).map_err(|e| format!("rozpakowanie: {e}"))?;
    w.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nazwy_i_zasady() {
        assert_eq!(parse("log-dzienna-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("dzienna"));
        assert_eq!(parse("log-przed-schematem-5-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("przed-schematem-5"));
        assert!(parse("cos-innego.gz").is_none());
        // kopia, sprawdzenie, rozpakowanie — na małej bazie w nowym katalogu
        let d = std::env::temp_dir().join(format!("logger-test-kopie-{}", std::process::id()));
        let db = d.join("log.sqlite");
        let conn = crate::db::open(&db).unwrap();
        conn.execute("INSERT INTO account (name, base_url, created_at, updated_at) VALUES ('x', 'http://x', 'a', 'a')", []).unwrap();
        let k = make(&conn, &db, "reczna").unwrap();
        assert!(k.size > 0 && k.kind == "reczna");
        let out = d.join("odtworzona.sqlite");
        unpack(Path::new(&k.path), &out).unwrap();
        let c = Connection::open(&out).unwrap();
        assert_eq!(c.query_row("SELECT name FROM account", [], |r| r.get::<_, String>(0)).unwrap(), "x");
        // zasady: 12 sztucznych kopii z różnych dni/tygodni + 5 „przed schematem”
        for i in 0..12 {
            let t = chrono::Utc::now() - chrono::Duration::days(i * 4 + 1);
            fs::write(dir(&db).join(format!("log-dzienna-{}Z.sqlite.gz", t.format("%Y%m%d-%H%M%S"))), b"x").unwrap();
        }
        for i in 0..5 {
            let t = chrono::Utc::now() - chrono::Duration::days(i + 1);
            fs::write(dir(&db).join(format!("log-przed-schematem-{}-{}Z.sqlite.gz", i + 1, t.format("%Y%m%d-%H%M%S"))), b"x").unwrap();
        }
        let removed = prune(&db);
        let left = list(&db);
        let reg = left.iter().filter(|k| !k.kind.starts_with("przed")).count();
        let sch = left.iter().filter(|k| k.kind.starts_with("przed")).count();
        assert_eq!(sch, KEEP_SCHEMA, "przed schematem: {left:?}");
        assert!(reg <= KEEP_RECENT + KEEP_WEEKS && reg >= KEEP_RECENT, "zwykłe: {reg}, usunięte {removed:?}");
        assert!(left.iter().any(|x| x.name == k.name), "najnowsza ręczna zostaje");
    }
}
