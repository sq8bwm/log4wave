//! Database backups (the logger is the main log; there is no other copy of the data).
//!
//! Backup = `VACUUM INTO` (consistent, also with the database open and a sync running) → `PRAGMA quick_check` on the
//! copy → gzip (≈ 9× smaller: 92 MB → 10 MB). Directory `backups/` next to the database, name
//! `log-<kind>-<YYYYMMDD-HHMMSS>Z.sqlite.gz` (UTC). Kinds: `daily` (automatic when the window starts and the latest is
//! older than ~20 h), `manual` (button, `log4wave --backup`), `before-schema-N` (before every database schema change).
//! Older versions used Polish names (`kopie/`, `dzienna`, `reczna`, `przed-schematem-N`): `migrate` renames them at
//! startup, and the list still reads the old kind names (mapped to the new ones) in case a file could not be renamed.
//! Kept: the 7 newest daily/manual ones, of the older ones — the newest from each of 4 consecutive weeks; of the
//! "before schema" ones — the 3 newest. Restore: close the program, `gunzip -k <backup>`, replace `log.sqlite`
//! (and delete `log.sqlite-wal`, `log.sqlite-shm`).

use rusqlite::{Connection, OpenFlags};
use std::fs;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

const KEEP_RECENT: usize = 7;
const KEEP_WEEKS: usize = 4;
const KEEP_SCHEMA: usize = 3;

#[derive(serde::Serialize, Clone, Debug)]
pub struct Backup {
    pub name: String,
    pub path: String,
    pub size: u64,
    /// creation time (UTC, ISO 8601) — from the file name
    pub created: String,
    pub kind: String,
}

pub const DIR: &str = "backups";
const OLD_DIR: &str = "kopie";
pub const DAILY: &str = "daily";
pub const MANUAL: &str = "manual";
/// Prefix of the kind made before a schema change: `before-schema-<new version>`.
pub const BEFORE_SCHEMA: &str = "before-schema-";

pub fn dir(db: &Path) -> PathBuf {
    db.with_file_name(DIR)
}

/// File name → (kind as written, `YYYYMMDD-HHMMSS`, time).
fn split(name: &str) -> Option<(&str, &str, chrono::NaiveDateTime)> {
    let stem = name.strip_prefix("log-")?.strip_suffix("Z.sqlite.gz")?;
    let (rest, time) = stem.rsplit_once('-')?;
    let (kind, date) = rest.rsplit_once('-')?;
    let ts = &stem[kind.len() + 1..];
    let t = chrono::NaiveDateTime::parse_from_str(&format!("{date}-{time}"), "%Y%m%d-%H%M%S").ok()?;
    (!kind.is_empty()).then_some((kind, ts, t))
}

/// New name of an old (Polish) kind; None — the kind is not an old one.
fn new_kind(kind: &str) -> Option<String> {
    match kind {
        "dzienna" => Some(DAILY.into()),
        "reczna" => Some(MANUAL.into()),
        k => k
            .strip_prefix("przed-schematem-")
            .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .map(|n| format!("{BEFORE_SCHEMA}{n}")),
    }
}

/// File name → (kind, time); old kind names are mapped to the new ones.
fn parse(name: &str) -> Option<(String, chrono::NaiveDateTime)> {
    let (kind, _, t) = split(name)?;
    Some((new_kind(kind).unwrap_or_else(|| kind.to_string()), t))
}

/// New file name for a backup with an old kind name (`log-dzienna-…` → `log-daily-…`); None — nothing to rename.
fn renamed(name: &str) -> Option<String> {
    let (kind, ts, _) = split(name)?;
    new_kind(kind).map(|k| format!("log-{k}-{ts}Z.sqlite.gz"))
}

/// Whether something (also a dangling symlink) already has this name — a rename never replaces it.
fn taken(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

/// One-time rename of the old names in the data directory `data`: `kopie/` → `backups/` (as a whole when it holds only
/// backups and `backups/` does not exist yet; otherwise the backup files are moved one by one and anything else stays in
/// `kopie/`), then the old kind names inside (`log-dzienna-…` → `log-daily-…`). Never overwrites, never deletes;
/// idempotent. Returns lines for the log (empty — nothing to do).
pub fn migrate(data: &Path) -> Vec<String> {
    let mut log = Vec::new();
    let (old, new) = (data.join(OLD_DIR), data.join(DIR));
    if fs::metadata(&old).map(|m| m.is_dir()).unwrap_or(false) {
        let names: Vec<String> =
            fs::read_dir(&old).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        let only_backups = names.iter().all(|n| parse(n).is_some() || n.starts_with(".tmp-"));
        if !taken(&new) && only_backups {
            match fs::rename(&old, &new) {
                Ok(()) => log.push(format!("backups: directory {} renamed to {}", old.display(), new.display())),
                Err(e) => log.push(format!("backups: cannot rename {} to {}: {e}", old.display(), new.display())),
            }
        } else if names.iter().any(|n| parse(n).is_some()) {
            if let Err(e) = fs::create_dir_all(&new) {
                log.push(format!("backups: cannot create {}: {e}", new.display()));
                return log;
            }
            let (mut moved, mut left) = (0, 0);
            for n in names.iter().filter(|n| parse(n).is_some()) {
                let target = new.join(renamed(n).unwrap_or_else(|| n.clone()));
                if !taken(&target) && fs::rename(old.join(n), &target).is_ok() {
                    moved += 1;
                } else {
                    left += 1;
                }
            }
            log.push(format!("backups: {moved} files moved from {} to {}, {left} left in place (name taken or error), \
                other files untouched",
                old.display(), new.display()));
        }
    }
    let (mut n, mut left) = (0, 0);
    for name in fs::read_dir(&new).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()) {
        let Some(to) = renamed(&name) else { continue };
        if !taken(&new.join(&to)) && fs::rename(new.join(&name), new.join(&to)).is_ok() {
            n += 1;
        } else {
            left += 1;
        }
    }
    if n + left > 0 {
        log.push(format!("backups: {n} files renamed to the new kind names (daily, manual, before-schema-N), {left} left \
            (name taken or error)"));
    }
    log
}

/// Backups in the directory, newest first.
pub fn list(db: &Path) -> Vec<Backup> {
    let mut v: Vec<(chrono::NaiveDateTime, Backup)> = fs::read_dir(dir(db))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let (kind, t) = parse(&name)?;
            let size = e.metadata().ok()?.len();
            Some((t, Backup { path: e.path().display().to_string(), name, size, created: t.format("%Y-%m-%dT%H:%M:%SZ").to_string(), kind }))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// New backup: VACUUM INTO a temporary file, check, compress; the temporary file is always deleted.
pub fn make(conn: &Connection, db: &Path, kind: &str) -> Result<Backup, String> {
    let d = dir(db);
    fs::create_dir_all(&d).map_err(|e| tr!("backup directory {}: {e}", "katalog kopii {}: {e}", d.display()))?;
    let now = chrono::Utc::now();
    let name = format!("log-{kind}-{}Z.sqlite.gz", now.format("%Y%m%d-%H%M%S"));
    let fin = d.join(&name);
    if fin.exists() {
        return Err(tr!("backup {} already exists", "kopia {} już istnieje", fin.display()));
    }
    let tmp = d.join(format!(".tmp-{}.sqlite", std::process::id()));
    let _ = fs::remove_file(&tmp); // leftover of an interrupted write by this same process
    let r = (|| -> Result<(), String> {
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()]).map_err(|e| format!("VACUUM INTO: {e}"))?;
        let c = Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| tr!("opening the backup: {e}", "otwarcie kopii: {e}"))?;
        let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|e| tr!("checking the backup: {e}", "sprawdzenie kopii: {e}"))?;
        drop(c);
        if check != "ok" {
            return Err(tr!("backup damaged: {check}", "kopia uszkodzona: {check}"));
        }
        let mut src = BufReader::new(fs::File::open(&tmp).map_err(|e| e.to_string())?);
        let part = d.join(format!(".tmp-{}.gz", std::process::id()));
        let out = fs::File::create(&part).map_err(|e| tr!("writing the backup: {e}", "zapis kopii: {e}"))?;
        let mut gz = flate2::write::GzEncoder::new(BufWriter::new(out), flate2::Compression::new(6));
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = src.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            gz.write_all(&buf[..n]).map_err(|e| tr!("compressing the backup: {e}", "pakowanie kopii: {e}"))?;
        }
        let w = gz.finish().map_err(|e| tr!("compressing the backup: {e}", "pakowanie kopii: {e}"))?;
        w.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(|e| e.to_string())?;
        fs::rename(&part, &fin).map_err(|e| tr!("writing the backup: {e}", "zapis kopii: {e}"))?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(d.join(format!(".tmp-{}.gz", std::process::id())));
    r?;
    list(db).into_iter().find(|k| k.name == name).ok_or_else(|| tr!("the backup disappeared", "kopia zniknęła"))
}

/// Deletes old backups according to the rules in the module header. Returns the names of the deleted ones.
pub fn prune(db: &Path) -> Vec<String> {
    let all = list(db); // newest first
    let mut keep: Vec<&Backup> = Vec::new();
    let (schema, regular): (Vec<&Backup>, Vec<&Backup>) = all.iter().partition(|k| k.kind.starts_with(BEFORE_SCHEMA));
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

/// Daily backup if the newest one (of any kind except "before schema") is older than `hours`.
pub fn if_due(conn: &Connection, db: &Path, hours: i64) -> Result<Option<Backup>, String> {
    let last = list(db).into_iter().find(|k| !k.kind.starts_with(BEFORE_SCHEMA));
    let due = match last.and_then(|k| chrono::NaiveDateTime::parse_from_str(&k.created, "%Y-%m-%dT%H:%M:%SZ").ok()) {
        Some(t) => chrono::Utc::now().naive_utc() - t > chrono::Duration::hours(hours),
        None => true,
    };
    if due { make(conn, db, DAILY).map(Some) } else { Ok(None) }
}

/// Unpacks a backup into the given file (checking and manual restore / tests).
pub fn unpack(gz: &Path, out: &Path) -> Result<(), String> {
    if out.exists() {
        return Err(tr!("{} already exists", "{} już istnieje", out.display()));
    }
    let mut d = flate2::read::GzDecoder::new(BufReader::new(fs::File::open(gz).map_err(|e| e.to_string())?));
    let mut w = BufWriter::new(fs::File::create(out).map_err(|e| e.to_string())?);
    std::io::copy(&mut d, &mut w).map_err(|e| tr!("unpacking: {e}", "rozpakowanie: {e}"))?;
    w.flush().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_rules() {
        assert_eq!(parse("log-daily-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("daily"));
        assert_eq!(parse("log-before-schema-5-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("before-schema-5"));
        // old (Polish) kind names are still read, as the new kinds
        assert_eq!(parse("log-dzienna-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("daily"));
        assert_eq!(parse("log-reczna-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("manual"));
        assert_eq!(parse("log-przed-schematem-5-20261121-183000Z.sqlite.gz").map(|x| x.0).as_deref(), Some("before-schema-5"));
        assert!(parse("something-else.gz").is_none());
        // backup, check, unpack — on a small database in a new directory
        let d = std::env::temp_dir().join(format!("log4wave-test-backups-{}", std::process::id()));
        let db = d.join("log.sqlite");
        let conn = crate::db::open(&db).unwrap();
        conn.execute("INSERT INTO account (name, base_url, created_at, updated_at) VALUES ('x', 'http://x', 'a', 'a')", []).unwrap();
        let k = make(&conn, &db, MANUAL).unwrap();
        assert!(k.size > 0 && k.kind == "manual" && k.name.starts_with("log-manual-") && Path::new(&k.path).parent() == Some(&*dir(&db)), "{k:?}");
        let out = d.join("restored.sqlite");
        unpack(Path::new(&k.path), &out).unwrap();
        let c = Connection::open(&out).unwrap();
        assert_eq!(c.query_row("SELECT name FROM account", [], |r| r.get::<_, String>(0)).unwrap(), "x");
        // rules: 12 fake backups from different days/weeks + 5 "before schema" (3 of them under the old name — they must
        // count as "before schema", not as regular ones)
        for i in 0..12 {
            let t = chrono::Utc::now() - chrono::Duration::days(i * 4 + 1);
            fs::write(dir(&db).join(format!("log-daily-{}Z.sqlite.gz", t.format("%Y%m%d-%H%M%S"))), b"x").unwrap();
        }
        for i in 0..5 {
            let t = chrono::Utc::now() - chrono::Duration::days(i + 1);
            let kind = if i < 3 { "przed-schematem" } else { "before-schema" };
            fs::write(dir(&db).join(format!("log-{kind}-{}-{}Z.sqlite.gz", i + 1, t.format("%Y%m%d-%H%M%S"))), b"x").unwrap();
        }
        let removed = prune(&db);
        let left = list(&db);
        let reg = left.iter().filter(|k| !k.kind.starts_with(BEFORE_SCHEMA)).count();
        let sch = left.iter().filter(|k| k.kind.starts_with(BEFORE_SCHEMA)).count();
        assert_eq!(sch, KEEP_SCHEMA, "before schema: {left:?}");
        assert!(reg <= KEEP_RECENT + KEEP_WEEKS && reg >= KEEP_RECENT, "regular: {reg}, deleted {removed:?}");
        assert!(left.iter().any(|x| x.name == k.name), "the newest manual backup is kept");
        drop(conn);
        let _ = fs::remove_dir_all(&d);
    }

    fn files(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(d).map(|r| r.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        v.sort();
        v
    }

    #[test]
    fn migrate_old_names() {
        let base = std::env::temp_dir().join(format!("log4wave-test-backup-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // 1) only backups in kopie/, no backups/ — the directory is renamed, then the files inside
        let a = base.join("a");
        fs::create_dir_all(a.join("kopie")).unwrap();
        for n in ["log-dzienna-20261121-183000Z.sqlite.gz", "log-reczna-20261120-100000Z.sqlite.gz",
                  "log-przed-schematem-12-20261119-090000Z.sqlite.gz", "log-daily-20261122-183000Z.sqlite.gz", ".tmp-77.gz"] {
            fs::write(a.join("kopie").join(n), n).unwrap();
        }
        let log = migrate(&a);
        assert!(!a.join("kopie").exists(), "{log:?}");
        assert_eq!(files(&a.join("backups")), [".tmp-77.gz", "log-before-schema-12-20261119-090000Z.sqlite.gz", "log-daily-20261121-183000Z.sqlite.gz",
            "log-daily-20261122-183000Z.sqlite.gz", "log-manual-20261120-100000Z.sqlite.gz"]);
        assert_eq!(fs::read_to_string(a.join("backups/log-daily-20261121-183000Z.sqlite.gz")).unwrap(), "log-dzienna-20261121-183000Z.sqlite.gz", "content kept");
        assert_eq!(log.len(), 2, "{log:?}");
        assert!(migrate(&a).is_empty(), "second run: nothing to do");
        let kinds: Vec<String> = list(&a.join("log.sqlite")).into_iter().map(|k| k.kind).collect();
        assert_eq!(kinds, ["daily", "daily", "manual", "before-schema-12"]);

        // 2) kopie/ with a file of the user's and backups/ already there: backups move one by one, a taken name and the
        //    foreign file stay; nothing is overwritten
        let b = base.join("b");
        fs::create_dir_all(b.join("kopie")).unwrap();
        fs::create_dir_all(b.join("backups")).unwrap();
        fs::write(b.join("kopie/notes.txt"), "mine").unwrap();
        fs::write(b.join("kopie/log-dzienna-20261121-183000Z.sqlite.gz"), "old").unwrap();
        fs::write(b.join("kopie/log-reczna-20261120-100000Z.sqlite.gz"), "old manual").unwrap();
        fs::write(b.join("backups/log-daily-20261121-183000Z.sqlite.gz"), "new").unwrap();
        fs::write(b.join("backups/log-przed-schematem-3-20261101-000000Z.sqlite.gz"), "s").unwrap();
        fs::write(b.join("backups/log-before-schema-3-20261101-000000Z.sqlite.gz"), "s new").unwrap();
        let log = migrate(&b);
        assert_eq!(files(&b.join("kopie")), ["log-dzienna-20261121-183000Z.sqlite.gz", "notes.txt"], "{log:?}");
        assert_eq!(files(&b.join("backups")), ["log-before-schema-3-20261101-000000Z.sqlite.gz", "log-daily-20261121-183000Z.sqlite.gz",
            "log-manual-20261120-100000Z.sqlite.gz", "log-przed-schematem-3-20261101-000000Z.sqlite.gz"]);
        assert_eq!(fs::read_to_string(b.join("backups/log-daily-20261121-183000Z.sqlite.gz")).unwrap(), "new", "not overwritten");
        assert_eq!(fs::read_to_string(b.join("backups/log-before-schema-3-20261101-000000Z.sqlite.gz")).unwrap(), "s new", "not overwritten");
        assert_eq!(fs::read_to_string(b.join("kopie/notes.txt")).unwrap(), "mine");
        let again = migrate(&b);
        assert_eq!((files(&b.join("kopie")).len(), files(&b.join("backups")).len()), (2, 4), "second run changes nothing: {again:?}");

        // 3) kopie/ with a foreign file only (no backups) — left alone, no backups/ created
        let c = base.join("c");
        fs::create_dir_all(c.join("kopie")).unwrap();
        fs::write(c.join("kopie/photo.jpg"), "x").unwrap();
        assert!(migrate(&c).is_empty() && !c.join("backups").exists() && c.join("kopie/photo.jpg").exists());
        // 4) nothing there at all
        assert!(migrate(&base.join("none")).is_empty());
        let _ = fs::remove_dir_all(&base);
    }
}
