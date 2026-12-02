//! Baza logu: jeden plik SQLite (decyzje w WIZJA.md, sekcja „Baza lokalna”).
//!
//! - tryb WAL + synchronous=FULL: zapisana łączność przetrwa nagłe wyłączenie zasilania,
//! - każda zmiana we własnej transakcji,
//! - `quick_check` przy otwarciu: uszkodzona baza zatrzymuje program, zamiast po cichu pracować dalej,
//! - główne pola jako kolumny, wszystkie pozostałe pola ADIF w `adif_extra` (JSON) — nic nie ginie,
//! - czas zawsze UTC, tekst ISO 8601 z `Z` (format wyświetlania to sprawa interfejsu).

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i64 = 12;

/// Identyfikator programu (Tauri: katalog danych okna; tu: katalog bazy). Do 26.11.2026 „pl.sq8bwm.logger” (nazwa robocza
/// „logger”) — przy pierwszym starcie Log4Wave katalog przenoszony (`migrate_data_dir`).
pub const APP_ID: &str = "pl.sq8bwm.log4wave";
pub const OLD_APP_ID: &str = "pl.sq8bwm.logger";
/// Dziennik programu obok bazy (do 26.11 „logger.log”).
pub const LOG_FILE: &str = "log4wave.log";

/// Domyślne miejsce bazy: ~/.local/share/pl.sq8bwm.log4wave/log.sqlite (XDG).
pub fn default_path() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_ID).join("log.sqlite")
}

/// Nazwa programu zmieniona 26.11.2026 (logger → Log4Wave, Marek): stary katalog danych (baza, kopie, kafelki, zdjęcia, cty.csv
/// i ustawienia okna — WebKit trzyma je w tym samym katalogu) przenoszony w całości, gdy nowego jeszcze nie ma; w starym miejscu
/// dowiązanie do nowego (inne narzędzia i notatki ze starą ścieżką działają dalej); `logger.log` → `log4wave.log`.
/// Zwraca opis zrobionej zmiany (do dziennika) albo None, gdy nic do zrobienia.
pub fn migrate_data_dir() -> Result<Option<String>, String> {
    let Some(base) = dirs::data_dir() else { return Ok(None) };
    let (old, new) = (base.join(OLD_APP_ID), base.join(APP_ID));
    let old_is_dir = std::fs::symlink_metadata(&old).map(|m| m.is_dir()).unwrap_or(false);   // dowiązanie — już przeniesione
    if new.exists() || !old_is_dir {
        return Ok(None);
    }
    std::fs::rename(&old, &new).map_err(|e| format!("przeniesienie {} → {}: {e}", old.display(), new.display()))?;
    let log_old = new.join("logger.log");
    if log_old.exists() && !new.join(LOG_FILE).exists() {
        let _ = std::fs::rename(&log_old, new.join(LOG_FILE));
    }
    #[cfg(unix)]
    let link = std::os::unix::fs::symlink(&new, &old).map(|_| " (dowiązanie w starym miejscu)").unwrap_or("");
    #[cfg(not(unix))]
    let link = "";
    Ok(Some(format!("katalog danych przeniesiony: {} → {}{link}", old.display(), new.display())))
}

/// Etap przygotowania bazy przy otwarciu — okno pokazuje go w pasku stanu (26.11, Marek: „program zastyga” przy zmianie
/// schematu; kopia przed zmianą to kilka sekund przy 50 tys. łączności).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Prep {
    Check,
    Backup { from: i64, to: i64 },
    Migrate { from: i64, to: i64 },
}

/// Przygotowanie bazy (sprawdzenie, kopia, zmiana schematu) — jedno naraz w całym programie: inne wątki otwierające bazę
/// (UDP WSJT-X, synchronizacja) czekają, aż start skończy, zamiast drugi raz robić kopię i zmieniać schemat równolegle.
static PREPARE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn open(path: &Path) -> Result<Connection, String> {
    let conn = connect(path)?;
    prepare(&conn, path, &|_| {})?;
    Ok(conn)
}

/// Samo połączenie (katalog, plik, ustawienia) — szybkie; bez sprawdzenia i zmiany schematu (to `prepare`).
pub fn connect(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("nie mogę utworzyć {}: {e}", dir.display()))?;
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("nie mogę otworzyć bazy {}: {e}", path.display()))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = FULL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(|e| format!("ustawienia bazy: {e}"))?;
    Ok(conn)
}

/// Sprawdzenie spójności, kopia przed zmianą schematu i sama zmiana; `progress` dostaje bieżący etap.
pub fn prepare(conn: &Connection, path: &Path, progress: &dyn Fn(Prep)) -> Result<(), String> {
    let _one = PREPARE.lock().unwrap_or_else(|e| e.into_inner());
    progress(Prep::Check);
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|e| format!("sprawdzenie spójności: {e}"))?;
    if check != "ok" {
        return Err(format!("baza {} jest uszkodzona: {check}", path.display()));
    }
    // przed zmianą schematu istniejącej bazy — kopia (backups.rs)
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if version > 0 && version < SCHEMA_VERSION {
        progress(Prep::Backup { from: version, to: SCHEMA_VERSION });
        let k = crate::backups::make(conn, path, &format!("przed-schematem-{SCHEMA_VERSION}"))?;
        eprintln!("kopia przed zmianą schematu {version} → {SCHEMA_VERSION}: {}", k.path);
    }
    if version < SCHEMA_VERSION {
        progress(Prep::Migrate { from: version, to: SCHEMA_VERSION });
    }
    migrate(conn)
}

fn migrate(conn: &Connection) -> Result<(), String> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if version >= SCHEMA_VERSION {
        return Ok(());
    }
    if version < 1 {
        migrate_v1(conn)?;
    }
    if version < 2 {
        migrate_v2(conn)?;
    }
    if version < 3 {
        migrate_v3(conn)?;
    }
    if version < 4 {
        migrate_v4(conn)?;
    }
    if version < 5 {
        migrate_v5(conn)?;
    }
    if version < 6 {
        conn.execute_batch(
            "BEGIN;
            -- operator łączności na stacjach tego konta (token klubowy: Wavelog nie podaje twórcy tokenu, a oficerowi
            -- zostawia OPERATOR z programu — 23.11, sesja krotkofalowcy.pulawy.pl); NULL = konto osobiste
            ALTER TABLE account ADD COLUMN operator TEXT;
            PRAGMA user_version = 6;
            COMMIT;",
        )
        .map_err(|e| format!("operator konta (schemat 6): {e}"))?;
    }
    if version < 7 {
        conn.execute_batch(
            "BEGIN;
            -- wybór stacji Waveloga konta: tablica JSON identyfikatorów stacji; NULL = domyślnie (konto osobiste: wszystkie;
            -- token klubowy: tylko stacje odpowiadające lokalizacjom loggera) — 23.11: token klubowy oficera widzi cały
            -- log klubu (SN0LPU: 7 stacji, 5755 QSO, z czego 464 nasze)
            ALTER TABLE account ADD COLUMN stations TEXT;
            PRAGMA user_version = 7;
            COMMIT;",
        )
        .map_err(|e| format!("wybór stacji konta (schemat 7): {e}"))?;
    }
    if version < 8 {
        conn.execute_batch(
            "BEGIN;
            -- dane o korespondencie z wyszukiwania (Wavelog /lookup: DXCC, strefy, LoTW, callbook serwera ze zdjęciem);
            -- found = 0: callbook nie zna znaku (pamiętane krócej — każde pytanie Waveloga idzie wtedy do HamQTH i QRZ)
            CREATE TABLE IF NOT EXISTS lookup_cache (
                call       TEXT NOT NULL,
                source     TEXT NOT NULL,
                data       TEXT NOT NULL,
                fetched_at TEXT NOT NULL,
                found      INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (call, source)
            );
            PRAGMA user_version = 8;
            COMMIT;",
        )
        .map_err(|e| format!("pamięć wyszukiwań (schemat 8): {e}"))?;
    }
    if version < 9 {
        conn.execute_batch(
            "BEGIN;
            -- usunięcie konta tylko je ukrywa (token kasowany); powiązania łączności i lokalizacji zostają, a ponowne dodanie
            -- tego samego konta (adres + user_id) je przywraca — 23.11: wymiana tokenu przez usuń/dodaj zerwała 28 442
            -- powiązania SQ8BWM (Marek: „nie powinno zrywać przy odnawianiu klucza API”)
            ALTER TABLE account ADD COLUMN removed_at TEXT;
            PRAGMA user_version = 9;
            COMMIT;",
        )
        .map_err(|e| format!("usuwanie kont bez zrywania powiązań (schemat 9): {e}"))?;
    }
    if version < 10 {
        conn.execute_batch(
            "BEGIN;
            -- lokalizacje zakładane w loggerze (24.11, Marek: „zajmij się tworzeniem lokalizacji”): kraj i strefy do stacji
            -- Waveloga (wymagane przez POST /station), „do założenia w Wavelogu” i ostatnia uwaga (odmowa, logbook)
            ALTER TABLE location ADD COLUMN dxcc INTEGER;
            ALTER TABLE location ADD COLUMN cqz INTEGER;
            ALTER TABLE location ADD COLUMN ituz INTEGER;
            ALTER TABLE location ADD COLUMN wavelog_pending INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE location ADD COLUMN wavelog_note TEXT;
            PRAGMA user_version = 10;
            COMMIT;",
        )
        .map_err(|e| format!("lokalizacje zakładane w loggerze (schemat 10): {e}"))?;
    }
    if version < 11 {
        conn.execute_batch(
            "BEGIN;
            -- nazwa / QTH lokalizacji zmienione w oknie — do wysłania do stacji Waveloga (PATCH /station), 24.11
            ALTER TABLE location ADD COLUMN wavelog_patch INTEGER NOT NULL DEFAULT 0;
            PRAGMA user_version = 11;
            COMMIT;",
        )
        .map_err(|e| format!("zmiany lokalizacji do Waveloga (schemat 11): {e}"))?;
    }
    if version < 12 {
        migrate_v12(conn)?;
    }
    Ok(())
}

/// v12 (26.11, Marek: „oba konta mogą mieć i będą mieć token SN0LPU”): kilka tokenów jednego klubu. Konto = serwer +
/// właściciel tokenu + operator (dotąd UNIQUE (base_url, user_id) — drugi token klubu nadpisałby pierwszy); lokalizacja
/// (stacja Waveloga) może należeć do kilku kont — `location_account`; `location.account_id` zostaje kontem, które stację
/// zakłada i zmienia (pierwsze powiązane, zwykle oficer). Przebudowa tabeli kont przy wyłączonych kluczach obcych
/// (SQLite nie usuwa ograniczenia UNIQUE inaczej).
fn migrate_v12(conn: &Connection) -> Result<(), String> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;").map_err(|e| format!("schemat 12: {e}"))?;
    let r = conn.execute_batch(
        "BEGIN;
        CREATE TABLE account_v12 (
            id          INTEGER PRIMARY KEY,
            name        TEXT NOT NULL,
            base_url    TEXT NOT NULL,
            owner       TEXT NOT NULL DEFAULT '',
            user_id     INTEGER,
            scopes      TEXT NOT NULL DEFAULT '',
            last_sync   TEXT,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL,
            last_result TEXT,
            operator    TEXT,
            stations    TEXT,
            removed_at  TEXT
        );
        INSERT INTO account_v12 (id, name, base_url, owner, user_id, scopes, last_sync, created_at, updated_at, last_result, operator, stations, removed_at)
            SELECT id, name, base_url, owner, user_id, scopes, last_sync, created_at, updated_at, last_result, operator, stations, removed_at FROM account;
        DROP TABLE account;
        ALTER TABLE account_v12 RENAME TO account;
        CREATE UNIQUE INDEX account_key ON account(base_url, user_id, coalesce(operator, ''));
        CREATE TABLE location_account (
            location_id INTEGER NOT NULL REFERENCES location(id) ON DELETE CASCADE,
            account_id  INTEGER NOT NULL REFERENCES account(id),
            PRIMARY KEY (location_id, account_id)
        );
        INSERT INTO location_account (location_id, account_id) SELECT id, account_id FROM location WHERE account_id IS NOT NULL;
        -- łączność rozpoznawana po numerze w Wavelogu niezależnie od konta (kilka tokenów widzi tę samą)
        CREATE INDEX IF NOT EXISTS qso_wavelog_id ON qso(wavelog_id) WHERE wavelog_id IS NOT NULL;
        PRAGMA user_version = 12;
        COMMIT;",
    );
    if r.is_err() {
        let _ = conn.execute_batch("ROLLBACK;");
    }
    let bad: i64 = conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap_or(0);
    conn.execute_batch("PRAGMA foreign_keys = ON;").map_err(|e| format!("schemat 12: {e}"))?;
    r.map_err(|e| format!("kilka tokenów jednego klubu (schemat 12): {e}"))?;
    if bad > 0 {
        eprintln!("schemat 12: UWAGA — {bad} naruszeń kluczy obcych po przebudowie tabeli kont");
    }
    Ok(())
}

/// v4: synchronizacja w oknie. Stany wysyłki (`qso.sync_state`), pełna lista:
///   local   — nowa z tego programu, pójdzie przy synchronizacji (z importu: nie pójdzie bez decyzji)
///   off     — nie wysyłać (wyłączone przy zapisie albo decyzja „nie wysyłaj”)
///   send    — decyzja „wyślij” (np. łączność z QLoga, której QLog nie wysłał)
///   hold    — z importu, nigdy niewysłana, stacja jest w Wavelogu — czeka na decyzję
///   missing — według QLoga wysłana, a w Wavelogu jej nie ma — czeka na decyzję
///   queued  — zmieniona albo usunięta tutaj, zmiana pójdzie do Waveloga
///   synced  — zgodna z Wavelogiem
///   conflict — do decyzji: szczegóły w `sync_conflict` (JSON)
///   error   — wysyłka się nie udała, ponawiana przy następnej synchronizacji (opis w `sync_error`)
/// `account.last_result` — liczby z ostatniego przebiegu (do stanu kont w ustawieniach).
/// v5: dwie wersje pól tekstowych jak w QLogu (21.11, Marek). Kolumny `name`, `qth`, `comment`, `notes` — wersja
/// z polskimi literami (wyświetlana i wysyłana do Waveloga, który pokazuje zwykłe pola), obok `*_ascii` — wersja
/// ASCII (eksport ADIF, UDP; NULL = tekst już jest ASCII). Wersja ASCII z importu QLoga przechodzi z `adif_extra`.
fn migrate_v5(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "BEGIN;
        ALTER TABLE qso ADD COLUMN name_ascii TEXT;
        ALTER TABLE qso ADD COLUMN qth_ascii TEXT;
        ALTER TABLE qso ADD COLUMN comment_ascii TEXT;
        ALTER TABLE qso ADD COLUMN notes_ascii TEXT;
        -- pola do wysłania z polskimi literami mimo wersji ASCII w Wavelogu (wyrównanie; lista JSON nazw pól),
        -- czyszczone po udanej wysyłce
        ALTER TABLE qso ADD COLUMN wavelog_force TEXT;
        PRAGMA user_version = 5;
        COMMIT;",
    )
    .map_err(|e| format!("wersje ASCII pól tekstowych (schemat 5): {e}"))?;
    fill_ascii(conn)
}

/// Pola z dwiema wersjami (tekst / ASCII).
pub const ASCII_FIELDS: [&str; 4] = ["name", "qth", "comment", "notes"];

/// Wersje ASCII: z `adif_extra` (QLog: zwykłe pole różne od `*_intl`) do kolumn, brakujące — wyliczone. Po migracji
/// i po imporcie z QLoga.
pub fn fill_ascii(conn: &Connection) -> Result<(), String> {
    let e = |x: rusqlite::Error| format!("wersje ASCII: {x}");
    conn.execute_batch("BEGIN").map_err(e)?;
    let r = (|| -> Result<(), String> {
        for k in ASCII_FIELDS {
            conn.execute(
                &format!(
                    "UPDATE qso SET {k}_ascii = json_extract(adif_extra, '$.{k}'), adif_extra = json_remove(adif_extra, '$.{k}')
                     WHERE json_type(adif_extra, '$.{k}') = 'text'"
                ),
                [],
            )
            .map_err(e)?;
        }
        let mut st = conn
            .prepare("SELECT id, name, qth, comment, notes, name_ascii, qth_ascii, comment_ascii, notes_ascii FROM qso")
            .map_err(e)?;
        let rows: Vec<(i64, [Option<String>; 8])> = st
            .query_map([], |r| {
                Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?]))
            })
            .map_err(e)?
            .collect::<Result<_, _>>()
            .map_err(e)?;
        for (id, v) in rows {
            for (i, k) in ASCII_FIELDS.iter().enumerate() {
                if v[4 + i].is_none() {
                    if let Some(a) = v[i].as_deref().and_then(crate::adif::to_ascii) {
                        conn.execute(&format!("UPDATE qso SET {k}_ascii = ?2 WHERE id = ?1"), rusqlite::params![id, a]).map_err(e)?;
                    }
                }
            }
        }
        Ok(())
    })();
    match r {
        Ok(()) => conn.execute_batch("COMMIT").map_err(e),
        Err(x) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(x)
        }
    }
}

fn migrate_v4(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "BEGIN;
        ALTER TABLE qso ADD COLUMN sync_conflict TEXT;
        ALTER TABLE account ADD COLUMN last_result TEXT;
        CREATE INDEX IF NOT EXISTS qso_sync_state ON qso(sync_state) WHERE sync_state NOT IN ('synced', 'local');
        PRAGMA user_version = 4;
        COMMIT;",
    )
    .map_err(|e| format!("synchronizacja w oknie (schemat 4): {e}"))
}

/// v3: konta Waveloga (token w sejfie haseł, tu tylko adres i właściciel), powiązanie lokalizacji ze stacją konta,
/// ostatni widziany stan łączności w Wavelogu (`wavelog_snapshot`) — Wavelog nie podaje, co się zmieniło,
/// więc zmiany i usunięcia po jego stronie wykrywa porównanie z tym stanem.
fn migrate_v3(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "BEGIN;
        CREATE TABLE IF NOT EXISTS account (
            id          INTEGER PRIMARY KEY,
            name        TEXT NOT NULL,
            base_url    TEXT NOT NULL,
            owner       TEXT NOT NULL DEFAULT '',
            user_id     INTEGER,
            scopes      TEXT NOT NULL DEFAULT '',
            last_sync   TEXT,
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL,
            UNIQUE (base_url, user_id)
        );
        ALTER TABLE location ADD COLUMN account_id INTEGER REFERENCES account(id);
        ALTER TABLE qso ADD COLUMN wavelog_account_id INTEGER;
        ALTER TABLE qso ADD COLUMN wavelog_snapshot TEXT;
        ALTER TABLE qso ADD COLUMN sync_error TEXT;
        CREATE INDEX IF NOT EXISTS qso_wavelog ON qso(wavelog_account_id, wavelog_id) WHERE wavelog_id IS NOT NULL;
        PRAGMA user_version = 3;
        COMMIT;",
    )
    .map_err(|e| format!("konta Waveloga (schemat 3): {e}"))
}

/// v2: lokalizacje stacji (jak w Wavelogu: znak, lokator, QTH, moje referencje). Puste referencje to '' (nie NULL),
/// żeby unikalność działała. Zasilane z logu (`seed_locations`), później łączone z lokalizacjami Waveloga.
fn migrate_v2(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "BEGIN;
        CREATE TABLE IF NOT EXISTS location (
            id          INTEGER PRIMARY KEY,
            callsign    TEXT NOT NULL,
            name        TEXT NOT NULL,
            grid        TEXT NOT NULL DEFAULT '',
            qth         TEXT NOT NULL DEFAULT '',
            my_pota_ref TEXT NOT NULL DEFAULT '', my_wwff_ref TEXT NOT NULL DEFAULT '', my_sota_ref TEXT NOT NULL DEFAULT '',
            my_sig      TEXT NOT NULL DEFAULT '', my_sig_info TEXT NOT NULL DEFAULT '',
            active      INTEGER NOT NULL DEFAULT 0,
            wavelog_station_id INTEGER,
            source      TEXT NOT NULL,                 -- log | manual | wavelog
            created_at  TEXT NOT NULL,
            updated_at  TEXT NOT NULL,
            UNIQUE (callsign, grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info)
        );
        PRAGMA user_version = 2;
        COMMIT;",
    )
    .map_err(|e| format!("tabela lokalizacji: {e}"))?;
    seed_locations(conn)?;
    Ok(())
}

/// Lokalizacje z logu: grupy (znak, 6 znaków lokatora, moje referencje). MY_SIG powtarzający referencję POTA/WWFF/SOTA
/// (np. „POTA:PL-0371”) to duplikat, nie osobny program. Aktywna = najczęstsza lokalizacja znaku. Istniejących nie rusza.
pub fn seed_locations(conn: &Connection) -> Result<usize, String> {
    let now = now_iso();
    let mut st = conn
        .prepare(
            "SELECT station_callsign, upper(substr(coalesce(my_grid,''),1,6)) g,
                    upper(coalesce(my_pota_ref,'')), upper(coalesce(my_wwff_ref,'')), upper(coalesce(my_sota_ref,'')),
                    upper(coalesce(my_sig,'')), upper(coalesce(my_sig_info,'')), count(*) n
             FROM qso WHERE deleted_at IS NULL AND station_callsign <> ''
             GROUP BY 1,2,3,4,5,6,7 ORDER BY 1, n DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<(String, String, String, String, String, String, String, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let mut merged: Vec<(String, String, String, String, String, String, String, i64)> = Vec::new();
    for (call, g, p, w, so, mut sig, mut info, n) in rows {
        // MY_SIG = POTA/WWFF/SOTA z tą samą referencją co pole główne → duplikat
        if (sig == "POTA" && info == p) || (sig == "WWFF" && info == w) || (sig == "SOTA" && info == so) {
            sig.clear();
            info.clear();
        }
        if let Some(m) = merged.iter_mut().find(|m| m.0 == call && m.1 == g && m.2 == p && m.3 == w && m.4 == so && m.5 == sig && m.6 == info) {
            m.7 += n;
        } else {
            merged.push((call, g, p, w, so, sig, info, n));
        }
    }
    merged.sort_by(|a, b| a.0.cmp(&b.0).then(b.7.cmp(&a.7)));
    let mut added = 0;
    let mut seen_call = std::collections::HashSet::new();
    let has_active = |c: &str| -> bool {
        conn.query_row("SELECT count(*) FROM location WHERE callsign = ?1 AND active = 1", [c], |r| r.get::<_, i64>(0)).unwrap_or(0) > 0
    };
    for (call, g, p, w, so, sig, info, _n) in merged {
        let first = seen_call.insert(call.clone());
        let refs: Vec<String> = [("POTA", &p), ("WWFF", &w), ("SOTA", &so)]
            .iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k} {v}"))
            .chain((!sig.is_empty()).then(|| format!("{sig} {info}")))
            .collect();
        // pełny lokator (np. 8 znaków KO11BB44) z najnowszej łączności w grupie — grupowanie po 6 znakach nie może
        // obniżać dokładności zapisywanej w nowych łącznościach
        let full: String = conn
            .query_row(
                "SELECT upper(coalesce(my_grid,'')) FROM qso WHERE deleted_at IS NULL AND station_callsign = ?1
                   AND upper(substr(coalesce(my_grid,''),1,6)) = ?2 ORDER BY length(coalesce(my_grid,'')) > 0 DESC, start_utc DESC LIMIT 1",
                rusqlite::params![call, g],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| g.clone());
        let g = if full.starts_with(&g) { full } else { g };
        let name = if !refs.is_empty() { format!("Aktywacja {}", refs.join(" · ")) }
                   else if g.is_empty() { "bez lokatora".to_string() } else { g.clone() };
        let active = first && !has_active(&call);
        added += conn
            .execute(
                "INSERT OR IGNORE INTO location (callsign, name, grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info,
                                                 active, source, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'log', ?10, ?10)",
                rusqlite::params![call, name, g, p, w, so, sig, info, active as i64, now],
            )
            .map_err(|e| format!("lokalizacja: {e}"))?;
    }
    Ok(added)
}

#[derive(serde::Serialize)]
pub struct Location {
    pub id: i64,
    pub callsign: String,
    pub name: String,
    pub grid: String,
    pub qth: String,
    pub refs: Vec<(String, String)>,
    pub active: bool,
    pub qsos: i64,
    /// konto Waveloga i stacja (None — lokalizacja tylko w loggerze)
    pub account_id: Option<i64>,
    pub station_id: Option<i64>,
    /// czeka na założenie stacji w Wavelogu
    pub pending: bool,
    /// ostatnia uwaga o stacji w Wavelogu (odmowa, logbook) — do okna
    pub note: Option<String>,
    /// nazwa / QTH zmienione w oknie, jeszcze niewysłane do stacji Waveloga
    pub patch: bool,
    /// wszystkie konta (tokeny) z tą stacją — kilka tokenów jednego klubu (schemat 12); bez usuniętych
    pub accounts: Vec<i64>,
}

/// Lokalizacje z liczbą łączności (do kolejności profili w interfejsie).
pub fn list_locations(conn: &Connection) -> Result<Vec<Location>, String> {
    let mut st = conn
        .prepare(
            "SELECT l.id, l.callsign, l.name, l.grid, l.qth, l.my_pota_ref, l.my_wwff_ref, l.my_sota_ref, l.my_sig, l.my_sig_info, l.active,
                    (SELECT count(*) FROM qso q WHERE q.deleted_at IS NULL AND q.station_callsign = l.callsign
                       AND upper(substr(coalesce(q.my_grid,''),1,6)) = substr(l.grid,1,6)
                       AND upper(coalesce(q.my_pota_ref,'')) = l.my_pota_ref AND upper(coalesce(q.my_wwff_ref,'')) = l.my_wwff_ref
                       AND upper(coalesce(q.my_sota_ref,'')) = l.my_sota_ref),
                    l.account_id, l.wavelog_station_id, l.wavelog_pending, l.wavelog_note, l.wavelog_patch,
                    (SELECT group_concat(la.account_id) FROM location_account la JOIN account a ON a.id = la.account_id
                       WHERE la.location_id = l.id AND a.removed_at IS NULL)
             FROM location l ORDER BY l.callsign, l.active DESC, l.id",
        )
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            let mut refs = Vec::new();
            for (i, k) in [(5, "POTA"), (6, "WWFF"), (7, "SOTA")] {
                let v: String = r.get(i)?;
                if !v.is_empty() { refs.push((k.to_string(), v)); }
            }
            let sig: String = r.get(8)?;
            if !sig.is_empty() { refs.push((sig, r.get(9)?)); }
            Ok(Location { id: r.get(0)?, callsign: r.get(1)?, name: r.get(2)?, grid: r.get(3)?, qth: r.get(4)?, refs,
                          active: r.get::<_, i64>(10)? != 0, qsos: r.get(11)?, account_id: r.get(12)?, station_id: r.get(13)?,
                          pending: r.get::<_, i64>(14)? != 0, note: r.get(15)?, patch: r.get::<_, i64>(16)? != 0,
                          accounts: r.get::<_, Option<String>>(17)?.map(|s| s.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default() })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Nowa lokalizacja z okna (24.11). Puste pola referencji to '' jak przy lokalizacjach z logu.
#[derive(serde::Deserialize, Default)]
#[serde(default)]
pub struct LocationIn {
    pub callsign: String,
    pub name: String,
    pub grid: String,
    pub qth: String,
    pub pota: String,
    pub wwff: String,
    pub sota: String,
    pub sig: String,
    pub sig_info: String,
    pub active: bool,
    /// konto Waveloga znaku (None — tylko w loggerze); stacja zakładana, gdy token ma `station:write`
    pub account_id: Option<i64>,
    pub dxcc: Option<i64>,
    pub cq: Option<i64>,
    pub itu: Option<i64>,
}

fn grid_ok(g: &str) -> bool {
    let b = g.as_bytes();
    let pair = |i: usize, lo: u8, hi: u8| b.len() > i + 1 && (lo..=hi).contains(&b[i]) && (lo..=hi).contains(&b[i + 1]);
    match b.len() {
        0 => true,
        4 => pair(0, b'A', b'R') && pair(2, b'0', b'9'),
        6 => pair(0, b'A', b'R') && pair(2, b'0', b'9') && pair(4, b'A', b'X'),
        8 => pair(0, b'A', b'R') && pair(2, b'0', b'9') && pair(4, b'A', b'X') && pair(6, b'0', b'9'),
        _ => false,
    }
}

/// Zapisuje nową lokalizację; zwraca jej numer. Ta sama lokalizacja (znak, 6 znaków lokatora, referencje) już jest —
/// błąd z jej nazwą. `active` — zostaje domyślną (★) znaku. Konto z `station:write` → „do założenia w Wavelogu”.
pub fn add_location(conn: &Connection, l: &LocationIn) -> Result<i64, String> {
    let up = |x: &str| x.trim().to_uppercase();
    let call = up(&l.callsign);
    if call.is_empty() || !call.chars().all(|c| c.is_ascii_alphanumeric() || c == '/') || !call.chars().any(|c| c.is_ascii_digit()) {
        return Err(format!("loc.err.call|{call}"));
    }
    let grid = up(&l.grid);
    if !grid_ok(&grid) {
        return Err(format!("loc.err.grid|{grid}"));
    }
    let (p, w, so) = (up(&l.pota), up(&l.wwff), up(&l.sota));
    let (mut sig, mut info) = (up(&l.sig), up(&l.sig_info));
    if (sig == "POTA" && info == p) || (sig == "WWFF" && info == w) || (sig == "SOTA" && info == so) {
        sig.clear();
        info.clear();
    }
    if sig.is_empty() != info.is_empty() {
        return Err("loc.err.sig|".into());
    }
    let dup: Option<String> = conn
        .query_row(
            "SELECT name FROM location WHERE callsign = ?1 AND substr(grid,1,6) = substr(?2,1,6) AND my_pota_ref = ?3 AND my_wwff_ref = ?4
               AND my_sota_ref = ?5 AND my_sig = ?6 AND my_sig_info = ?7",
            rusqlite::params![call, grid, p, w, so, sig, info],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(n) = dup {
        return Err(format!("loc.err.dup|{n}"));
    }
    let refs: Vec<String> = [("POTA", &p), ("WWFF", &w), ("SOTA", &so)]
        .iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k} {v}"))
        .chain((!sig.is_empty()).then(|| format!("{sig} {info}")))
        .collect();
    let name = match l.name.trim() {
        "" if !refs.is_empty() => format!("Aktywacja {}", refs.join(" · ")),
        "" if grid.is_empty() => "bez lokatora".to_string(),
        "" => grid.clone(),
        n => n.to_string(),
    };
    let scopes: Option<String> = match l.account_id {
        Some(a) => Some(
            conn.query_row("SELECT scopes FROM account WHERE id = ?1 AND removed_at IS NULL", [a], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("nie ma konta {a}"))?,
        ),
        None => None,
    };
    let pending = scopes.as_deref().is_some_and(|s| s.split(|c: char| c == ',' || c.is_whitespace()).any(|x| x == "station:write"));
    let has_any: i64 = conn.query_row("SELECT count(*) FROM location WHERE callsign = ?1", [&call], |r| r.get(0)).map_err(|e| e.to_string())?;
    let active = l.active || has_any == 0;
    let now = now_iso();
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    if active {
        tx.execute("UPDATE location SET active = 0, updated_at = ?2 WHERE callsign = ?1 AND active = 1", rusqlite::params![call, now])
            .map_err(|e| e.to_string())?;
    }
    tx.execute(
        "INSERT INTO location (callsign, name, grid, qth, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, active,
                               account_id, dxcc, cqz, ituz, wavelog_pending, source, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 'manual', ?16, ?16)",
        rusqlite::params![call, name, grid, l.qth.trim(), p, w, so, sig, info, active as i64, l.account_id, l.dxcc, l.cq, l.itu, pending as i64, now],
    )
    .map_err(|e| format!("lokalizacja: {e}"))?;
    let id = tx.last_insert_rowid();
    if let Some(acc) = l.account_id {
        tx.execute("INSERT OR IGNORE INTO location_account (location_id, account_id) VALUES (?1, ?2)", rusqlite::params![id, acc])
            .map_err(|e| format!("lokalizacja: {e}"))?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(id)
}

/// Zmiana istniejącej lokalizacji z okna (24.11): nazwa, QTH, domyślna ★. Lokator i referencje się nie zmieniają (inne
/// miejsce = nowa lokalizacja + przeniesienie łączności). Powiązana ze stacją Waveloga i zmieniona nazwa/QTH → do wysłania
/// (`wavelog_patch`); ★ tylko w loggerze (decyzja Marka — aktywnej stacji Waveloga nie ruszamy). Zwraca: czy do wysłania.
pub fn update_location(conn: &Connection, id: i64, name: &str, qth: &str, active: bool) -> Result<bool, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("loc.err.name|".into());
    }
    let (call, old_name, old_qth, linked): (String, String, String, bool) = conn
        .query_row(
            "SELECT callsign, name, qth, account_id IS NOT NULL AND wavelog_station_id IS NOT NULL FROM location WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("nie ma lokalizacji {id}"))?;
    let patch = linked && (name != old_name || qth.trim() != old_qth);
    let now = now_iso();
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    if active {
        tx.execute("UPDATE location SET active = 0, updated_at = ?2 WHERE callsign = ?1 AND active = 1 AND id <> ?3", rusqlite::params![call, now, id])
            .map_err(|e| e.to_string())?;
    }
    tx.execute(
        "UPDATE location SET name = ?2, qth = ?3, active = CASE WHEN ?4 THEN 1 ELSE active END,
                wavelog_patch = CASE WHEN ?5 THEN 1 ELSE wavelog_patch END, updated_at = ?6 WHERE id = ?1",
        rusqlite::params![id, name, qth.trim(), active, patch, now],
    )
    .map_err(|e| format!("lokalizacja: {e}"))?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(patch)
}

/// Usunięcie lokalizacji (24.11, Marek) — tylko bez łączności (dopasowanie jak w `list_locations`: znak, 6 znaków lokatora,
/// POTA/WWFF/SOTA). Domyślna ★ przechodzi na lokalizację znaku z największą liczbą łączności. Stacji w Wavelogu nie rusza
/// (DELETE /station kasuje jej łączności; token i tak nie ma station:delete) — jeśli stacja nadal tam jest, synchronizacja
/// odtworzy lokalizację; okno o tym ostrzega.
pub fn delete_location(conn: &Connection, id: i64) -> Result<(), String> {
    let n: i64 = list_locations(conn)?.iter().find(|l| l.id == id).map(|l| l.qsos).ok_or_else(|| format!("nie ma lokalizacji {id}"))?;
    if n > 0 {
        return Err(format!("loc.err.used|{n}"));
    }
    let (call, active): (String, bool) = conn
        .query_row("SELECT callsign, active FROM location WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?;
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM location WHERE id = ?1", [id]).map_err(|e| e.to_string())?;
    if active {
        let next = list_locations(&tx)?.into_iter().filter(|l| l.callsign == call).max_by_key(|l| (l.qsos, -l.id)).map(|l| l.id);
        if let Some(nid) = next {
            tx.execute("UPDATE location SET active = 1, updated_at = ?2 WHERE id = ?1", rusqlite::params![nid, now_iso()]).map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

fn migrate_v1(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "BEGIN;
        CREATE TABLE IF NOT EXISTS qso (
            id              INTEGER PRIMARY KEY,
            uuid            TEXT NOT NULL UNIQUE,      -- stały identyfikator (synchronizacja, powiązania)
            station_callsign TEXT NOT NULL,            -- mój znak (profil)
            operator        TEXT,
            call            TEXT NOT NULL,
            start_utc       TEXT NOT NULL,             -- ISO 8601, UTC, z „Z”
            end_utc         TEXT,
            freq_mhz        REAL,
            band            TEXT,
            mode            TEXT,
            submode         TEXT,
            rst_sent        TEXT,
            rst_rcvd        TEXT,
            tx_pwr          REAL,
            name            TEXT,
            qth             TEXT,
            grid            TEXT,
            country         TEXT,
            dxcc            INTEGER,
            pota_ref        TEXT, wwff_ref TEXT, sota_ref TEXT, iota TEXT, sig TEXT, sig_info TEXT,
            my_grid         TEXT,
            my_pota_ref     TEXT, my_wwff_ref TEXT, my_sota_ref TEXT, my_sig TEXT, my_sig_info TEXT,
            comment         TEXT,
            notes           TEXT,
            adif_extra      TEXT NOT NULL DEFAULT '{}', -- pozostałe pola ADIF (JSON, nazwy małymi literami)
            group_uuid      TEXT,                       -- wspólne QSO zapisane na kilka znaków
            wavelog_id      INTEGER,
            wavelog_station_id INTEGER,
            sync_state      TEXT NOT NULL DEFAULT 'local', -- local | queued | synced | conflict | error
            sync_version    INTEGER NOT NULL DEFAULT 0,
            udp_sent_at     TEXT,
            source          TEXT NOT NULL,              -- manual | qlog | adif | wavelog
            source_ref      TEXT,                       -- np. id łączności w QLogu
            created_at      TEXT NOT NULL,
            updated_at      TEXT NOT NULL,
            deleted_at      TEXT                        -- usunięcie = znacznik, do potwierdzenia przez Wavelog
        );
        CREATE UNIQUE INDEX IF NOT EXISTS qso_source ON qso(source, source_ref) WHERE source_ref IS NOT NULL;
        CREATE INDEX IF NOT EXISTS qso_start ON qso(start_utc);
        CREATE INDEX IF NOT EXISTS qso_call ON qso(call);
        CREATE INDEX IF NOT EXISTS qso_station ON qso(station_callsign);
        PRAGMA user_version = 1;
        COMMIT;",
    )
    .map_err(|e| format!("tworzenie schematu: {e}"))?;
    Ok(())
}

/// Czas z QLoga („2026-10-12T10:28:16.318+00:00” albo „…Z”) → „2026-10-12T10:28:16.318Z”.
pub fn to_utc_iso(s: &str) -> Option<String> {
    let t = chrono::DateTime::parse_from_rfc3339(s.trim()).ok()?;
    Some(t.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

pub fn now_iso() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

#[derive(serde::Serialize)]
pub struct Stats {
    pub total: i64,
    pub by_station: Vec<(String, i64)>,
    pub first: Option<String>,
    pub last: Option<String>,
}

pub fn stats(conn: &Connection) -> Result<Stats, String> {
    let total = conn
        .query_row("SELECT count(*) FROM qso WHERE deleted_at IS NULL", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let (first, last) = conn
        .query_row("SELECT min(start_utc), max(start_utc) FROM qso WHERE deleted_at IS NULL", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut st = conn
        .prepare("SELECT station_callsign, count(*) FROM qso WHERE deleted_at IS NULL GROUP BY 1 ORDER BY 2 DESC")
        .map_err(|e| e.to_string())?;
    let by_station = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    Ok(Stats { total, by_station, first, last })
}

/// Łączności dla interfejsu, w kształcie, którego używa makieta (app.js).
const QSO_COLS: &str = "start_utc, coalesce(end_utc, start_utc), call, band, mode, submode, freq_mhz,
                    rst_sent, rst_rcvd, station_callsign, name, qth, grid, country,
                    pota_ref, wwff_ref, sota_ref, iota, sig, sig_info, comment, sync_state, tx_pwr, uuid, group_uuid, sync_error, source,
                    EXISTS (SELECT 1 FROM location l JOIN location_account la ON la.location_id = l.id JOIN account a ON a.id = la.account_id WHERE l.callsign = qso.station_callsign AND a.removed_at IS NULL),
                    CAST(nullif(dxcc, '') AS INTEGER),
                    my_grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, upper(coalesce(operator, '')), wavelog_id IS NOT NULL";

pub fn list_qsos(conn: &Connection, limit: i64) -> Result<Vec<serde_json::Value>, String> {
    let mut st = conn
        .prepare(&format!("SELECT {QSO_COLS} FROM qso WHERE deleted_at IS NULL ORDER BY start_utc DESC LIMIT ?1"))
        .map_err(|e| e.to_string())?;
    let rows = st.query_map([limit], qso_row).map_err(|e| e.to_string())?;
    rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

/// Jedna łączność w formacie list_qsos (np. dopisana z WSJT-X — zdarzenie do okna).
pub fn qso_json(conn: &Connection, uuid: &str) -> Result<serde_json::Value, String> {
    conn.query_row(&format!("SELECT {QSO_COLS} FROM qso WHERE uuid = ?1"), [uuid], qso_row).map_err(|e| e.to_string())
}

fn qso_row(r: &rusqlite::Row) -> rusqlite::Result<serde_json::Value> {
    let s = |r: &rusqlite::Row, i: usize| -> rusqlite::Result<String> {
        Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default())
    };
    {
        {
            Ok(serde_json::json!({
                "start_time": s(r, 0)?, "end_time": s(r, 1)?, "callsign": s(r, 2)?, "band": s(r, 3)?,
                "mode": s(r, 4)?, "submode": s(r, 5)?, "freq": r.get::<_, Option<f64>>(6)?,
                "rs": s(r, 7)?, "rr": s(r, 8)?, "st": s(r, 9)?, "name": s(r, 10)?, "qth": s(r, 11)?,
                "grid": s(r, 12)?, "country": s(r, 13)?, "pota": s(r, 14)?, "wwff": s(r, 15)?,
                "sota": s(r, 16)?, "iota": s(r, 17)?, "sig": s(r, 18)?, "sig_info": s(r, 19)?,
                "comment": s(r, 20)?,
                "sync": ui_sync_state(&s(r, 21)?, &s(r, 26)?, r.get::<_, bool>(27)?),
                "sync_error": r.get::<_, Option<String>>(25)?,
                "tx_pwr": r.get::<_, Option<f64>>(22)?,
                "uuid": s(r, 23)?, "group_uuid": r.get::<_, Option<String>>(24)?,
                // kraj DXCC (numer ADIF; z importu QLoga — dla nowych liczy okno z cty.csv)
                "dxcc": r.get::<_, Option<i64>>(28)?,
                // moja lokalizacja (lokator i referencje) — okno dopasowuje ją do lokalizacji znaku (kolumna „Lokalizacja”, 24.11)
                "my_grid": s(r, 29)?, "my_pota": s(r, 30)?, "my_wwff": s(r, 31)?, "my_sota": s(r, 32)?, "my_sig": s(r, 33)?, "my_sig_info": s(r, 34)?,
                // powiązana z łącznością w Wavelogu — znak stacji bez zmiany w oknie edycji i zmianie masowej (29.11)
                "linked": r.get::<_, bool>(36)?,
                // operator — przypisanie znaków do operatorów z historii (Ustawienia → Znaki i lokalizacje, 26.11)
                "operator": s(r, 35)?,
            }))
        }
    }
}

/// Źródła, których nowe łączności („local”) idą do Waveloga same: okno i WSJT-X. Z importu — tylko po decyzji.
pub fn sendable_source(source: &str) -> bool {
    matches!(source, "manual" | "wsjtx")
}

/// Pasmo ADIF z częstotliwości (MHz); poza pasmami — pusty.
pub fn band_of(mhz: f64) -> String {
    const B: &[(f64, f64, &str)] = &[(0.1357, 0.1378, "2190m"), (0.472, 0.479, "630m"), (1.8, 2.0, "160m"), (3.5, 4.0, "80m"),
        (5.06, 5.45, "60m"), (7.0, 7.3, "40m"), (10.1, 10.15, "30m"), (14.0, 14.35, "20m"), (18.068, 18.168, "17m"), (21.0, 21.45, "15m"),
        (24.89, 24.99, "12m"), (28.0, 29.7, "10m"), (50.0, 54.0, "6m"), (70.0, 71.0, "4m"), (144.0, 148.0, "2m"), (222.0, 225.0, "1.25m"),
        (420.0, 450.0, "70cm"), (1240.0, 1300.0, "23cm"), (2300.0, 2450.0, "13cm")];
    B.iter().find(|(a, b, _)| mhz >= *a && mhz <= *b).map(|x| x.2.to_string()).unwrap_or_default()
}

/// Stan wysyłki dla interfejsu (kolumna „Wavelog”): ok ✓, wait ⏳, off —, hold ? (do decyzji), conflict ⚠, err ✗,
/// noacc — (czeka, ale znak stacji nie ma konta Waveloga — nic jej nie wyśle; wcześniej mylące ⏳).
pub fn ui_sync_state(state: &str, source: &str, has_account: bool) -> &'static str {
    if !has_account && matches!(state, "local" | "send" | "queued" | "error") && (state != "local" || sendable_source(source)) {
        return "noacc";
    }
    match state {
        "synced" => "ok",
        "conflict" => "conflict",
        "error" => "err",
        "off" => "off",
        "hold" | "missing" => "hold",
        "local" if !sendable_source(source) => "off", // z importu, bez stacji w Wavelogu — nigdzie nie pójdzie
        _ => "wait",
    }
}

/// Łączność z interfejsu (nazwy pól jak w app.js).
#[derive(serde::Deserialize, Debug)]
pub struct QsoIn {
    pub start_time: String,
    pub end_time: Option<String>,
    pub callsign: String,
    pub band: Option<String>,
    pub mode: Option<String>,
    pub submode: Option<String>,
    pub freq: Option<f64>,
    pub tx_pwr: Option<f64>,
    pub rs: Option<String>,
    pub rr: Option<String>,
    pub st: String,
    pub name: Option<String>,
    pub qth: Option<String>,
    pub grid: Option<String>,
    pub pota: Option<String>,
    pub wwff: Option<String>,
    pub sota: Option<String>,
    pub iota: Option<String>,
    pub sig: Option<String>,
    pub sig_info: Option<String>,
    pub comment: Option<String>,
    pub group_uuid: Option<String>,
    pub location_id: Option<i64>,
    /// przełącznik „Wavelog” przy zapisie: false = nie wysyłać (stan „off”); brak = wysyłać
    pub wavelog: Option<bool>,
    /// operator z rekordu (WSJT-X: OPERATOR); brak — z konta stacji (`account.operator`), inaczej znak stacji
    #[serde(default)]
    pub operator: Option<String>,
}

fn opt(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

fn check(q: &QsoIn) -> Result<(String, Option<String>), String> {
    let call = q.callsign.trim().to_uppercase();
    if call.is_empty() {
        return Err("brak znaku korespondenta".into());
    }
    if q.st.trim().is_empty() {
        return Err("brak mojego znaku (profilu)".into());
    }
    let start = to_utc_iso(&q.start_time).ok_or_else(|| format!("zły czas początku: {}", q.start_time))?;
    let end = match q.end_time.as_deref() {
        Some(e) if !e.trim().is_empty() => Some(to_utc_iso(e).ok_or_else(|| format!("zły czas końca: {e}"))?),
        _ => None,
    };
    let _ = call;
    Ok((start, end))
}

/// Nowa łączność — jedna transakcja; zwraca uuid.
pub fn add_qso(conn: &Connection, q: &QsoIn) -> Result<String, String> {
    add_qso_src(conn, q, "manual")
}

/// Nowa łączność z podanym źródłem (manual — okno, wsjtx — UDP z WSJT-X).
pub fn add_qso_src(conn: &Connection, q: &QsoIn, source: &str) -> Result<String, String> {
    let (start, end) = check(q)?;
    let uuid = uuid::Uuid::new_v4().to_string();
    let now = now_iso();
    // moje dane (lokator, referencje aktywacji) z wybranej lokalizacji — musi należeć do tego samego znaku
    let loc: Option<(String, String, String, String, String, String)> = match q.location_id {
        Some(id) => Some(
            conn.query_row(
                "SELECT grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info FROM location WHERE id = ?1 AND callsign = ?2",
                rusqlite::params![id, q.st.trim().to_uppercase()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .map_err(|_| format!("lokalizacja {id} nie należy do znaku {}", q.st))?,
        ),
        None => None,
    };
    let nz = |s: &str| (!s.is_empty()).then(|| s.to_string());
    let (mg, mp, mw, ms, msig, minfo) = loc
        .as_ref()
        .map(|l| (nz(&l.0), nz(&l.1), nz(&l.2), nz(&l.3), nz(&l.4), nz(&l.5)))
        .unwrap_or((None, None, None, None, None, None));
    conn.execute(
        "INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode,
                          rst_sent, rst_rcvd, tx_pwr, name, qth, grid, pota_ref, wwff_ref, sota_ref, iota, sig, sig_info,
                          comment, group_uuid, my_grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info,
                          sync_state, source, created_at, updated_at)
         VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                 ?22, ?23, ?25, ?26, ?27, ?28, ?29, ?30, ?31, ?32, ?24, ?24)",
        rusqlite::params![
            uuid, q.st.trim().to_uppercase(), q.callsign.trim().to_uppercase(), start, end, q.freq, opt(&q.band),
            opt(&q.mode), opt(&q.submode), opt(&q.rs), opt(&q.rr), q.tx_pwr, opt(&q.name), opt(&q.qth),
            opt(&q.grid).map(str::to_uppercase), opt(&q.pota), opt(&q.wwff), opt(&q.sota), opt(&q.iota), opt(&q.sig),
            opt(&q.sig_info), opt(&q.comment), opt(&q.group_uuid), now, mg, mp, mw, ms, msig, minfo,
            if q.wavelog == Some(false) { "off" } else { "local" }, source
        ],
    )
    .map_err(|e| format!("zapis łączności: {e}"))?;
    // operator: z rekordu; brak — operator konta, do którego należy lokalizacja (token klubowy); inaczej znak stacji
    let acc_op: Option<String> = match q.location_id {
        Some(id) => conn
            .query_row("SELECT a.operator FROM location l JOIN account a ON a.id = l.account_id WHERE l.id = ?1 AND a.removed_at IS NULL", [id], |r| r.get(0))
            .unwrap_or(None),
        None => None,
    };
    // znak z osobistym kontem Waveloga (SQ8BWM, SQ8BWA) — operator zawsze ten znak, także gdy rekord WSJT-X podaje innego
    // (23.11, Marek: „SQ8BWM — operator SQ8BWM zawsze, SQ8BWA — operator SQ8BWA zawsze”)
    let personal: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM account WHERE upper(owner) = upper(?1) AND coalesce(trim(operator), '') = '' AND removed_at IS NULL)",
            [q.st.trim()],
            |r| r.get(0),
        )
        .unwrap_or(false);
    let chosen = if personal { None } else { opt(&q.operator).map(str::to_uppercase).or_else(|| acc_op.filter(|o| !o.trim().is_empty()).map(|o| o.trim().to_uppercase())) };
    if let Some(op) = chosen {
        conn.execute("UPDATE qso SET operator = ?2 WHERE uuid = ?1", rusqlite::params![uuid, op]).map_err(|e| format!("zapis operatora: {e}"))?;
    }
    let a = |v: &Option<String>| opt(v).and_then(crate::adif::to_ascii);
    conn.execute(
        "UPDATE qso SET name_ascii = ?2, qth_ascii = ?3, comment_ascii = ?4 WHERE uuid = ?1",
        rusqlite::params![uuid, a(&q.name), a(&q.qth), a(&q.comment)],
    )
    .map_err(|e| format!("zapis łączności (wersja ASCII): {e}"))?;
    Ok(uuid)
}

/// Zmiana łączności; pola spoza formularza (adif_extra, my_*, operator) zostają nietknięte. Zgodna z Wavelogiem
/// (i ta, której wysłanie zmiany się nie udało) → „queued”; pozostałe stany zostają (decyzje, „nie wysyłać”, konflikt).
/// Zwraca stan wysyłki dla interfejsu.
pub fn update_qso(conn: &Connection, uuid: &str, q: &QsoIn) -> Result<&'static str, String> {
    let (start, end) = check(q)?;
    // znak stacji łączności już w Wavelogu — bez zmiany (29.11, Marek: „zablokuj na razie”): PATCH nie przenosi łączności do logu
    // innego konta, zmiana zostałaby tylko tutaj; docelowo przeniesienie (najpierw wysyłka na nowe konto, potem usunięcie ze starego)
    let linked: Option<String> = conn
        .query_row("SELECT station_callsign FROM qso WHERE uuid = ?1 AND wavelog_id IS NOT NULL AND deleted_at IS NULL", [uuid], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if let Some(old) = linked {
        if !old.eq_ignore_ascii_case(q.st.trim()) {
            return Err(format!("qso.err.st_linked|{old}"));
        }
    }
    let n = conn
        .execute(
            "UPDATE qso SET station_callsign = ?2, call = ?3, start_utc = ?4, end_utc = ?5, freq_mhz = ?6, band = ?7,
                    mode = ?8, submode = ?9, rst_sent = ?10, rst_rcvd = ?11, tx_pwr = coalesce(?12, tx_pwr), name = ?13,
                    qth = ?14, grid = ?15, pota_ref = ?16, wwff_ref = ?17, sota_ref = ?18, iota = ?19, sig = ?20,
                    sig_info = ?21, comment = ?22, updated_at = ?23, sync_version = sync_version + 1,
                    -- zmienione imię / QTH / komentarz: wersja ASCII od nowa; niezmienione — zostaje (np. ta z QLoga)
                    name_ascii = CASE WHEN coalesce(name, '') <> coalesce(?13, '') THEN ?24 ELSE name_ascii END,
                    qth_ascii = CASE WHEN coalesce(qth, '') <> coalesce(?14, '') THEN ?25 ELSE qth_ascii END,
                    comment_ascii = CASE WHEN coalesce(comment, '') <> coalesce(?22, '') THEN ?26 ELSE comment_ascii END,
                    sync_state = CASE WHEN sync_state = 'synced' OR (sync_state = 'error' AND wavelog_id IS NOT NULL)
                                      THEN 'queued' ELSE sync_state END
             WHERE uuid = ?1 AND deleted_at IS NULL",
            rusqlite::params![
                uuid, q.st.trim().to_uppercase(), q.callsign.trim().to_uppercase(), start, end, q.freq, opt(&q.band),
                opt(&q.mode), opt(&q.submode), opt(&q.rs), opt(&q.rr), q.tx_pwr, opt(&q.name), opt(&q.qth),
                opt(&q.grid).map(str::to_uppercase), opt(&q.pota), opt(&q.wwff), opt(&q.sota), opt(&q.iota),
                opt(&q.sig), opt(&q.sig_info), opt(&q.comment), now_iso(),
                opt(&q.name).and_then(crate::adif::to_ascii), opt(&q.qth).and_then(crate::adif::to_ascii),
                opt(&q.comment).and_then(crate::adif::to_ascii)
            ],
        )
        .map_err(|e| format!("zmiana łączności: {e}"))?;
    if n != 1 {
        return Err(format!("nie ma łączności {uuid} (albo jest usunięta)"));
    }
    let (st, src, acc): (String, String, bool) = conn
        .query_row(
            "SELECT sync_state, source, EXISTS (SELECT 1 FROM location l JOIN location_account la ON la.location_id = l.id JOIN account a ON a.id = la.account_id WHERE l.callsign = qso.station_callsign AND a.removed_at IS NULL)
             FROM qso WHERE uuid = ?1",
            [uuid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;
    Ok(ui_sync_state(&st, &src, acc))
}

/// Usunięcie = znacznik (do potwierdzenia przez Wavelog przy synchronizacji). Wszystkie albo żadna.
pub fn delete_qsos(conn: &mut Connection, uuids: &[String]) -> Result<usize, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let now = now_iso();
    let mut n = 0;
    {
        let mut st = tx
            // powiązana z Wavelogiem → kolejka (usunięcie pójdzie przy synchronizacji); niewysłana zostaje „local”
            .prepare("UPDATE qso SET deleted_at = ?2, updated_at = ?2, sync_version = sync_version + 1,
                             sync_state = CASE WHEN wavelog_id IS NOT NULL THEN 'queued' ELSE sync_state END,
                             sync_conflict = NULL
                      WHERE uuid = ?1 AND deleted_at IS NULL")
            .map_err(|e| e.to_string())?;
        for u in uuids {
            n += st.execute(rusqlite::params![u, now]).map_err(|e| e.to_string())?;
        }
    }
    if n != uuids.len() {
        return Err(format!("usuniętych {n} z {} — nic nie zmieniono", uuids.len())); // tx bez commit = wycofanie
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(n)
}

/// Język formatu czasu z systemu: LC_ALL, potem LC_TIME, potem LANG („pl_PL.UTF-8” → „pl-PL”).
pub fn system_locale() -> String {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .map(|v| v.split(['.', '@']).next().unwrap_or("").replace('_', "-"))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "en-US".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(st: &str, call: &str, loc: Option<i64>, op: Option<&str>) -> QsoIn {
        QsoIn {
            start_time: "2026-11-23T10:00:00Z".into(), end_time: None, callsign: call.into(), band: Some("20m".into()), mode: Some("FT8".into()),
            submode: None, freq: Some(14.074), tx_pwr: None, rs: None, rr: None, st: st.into(), name: None, qth: None, grid: None, pota: None,
            wwff: None, sota: None, iota: None, sig: None, sig_info: None, comment: None, group_uuid: None, location_id: loc, wavelog: None,
            operator: op.map(String::from),
        }
    }

    /// Operator: znak z kontem osobistym — zawsze on; inaczej z rekordu > z konta stacji (token klubowy) > znak stacji;
    /// stan „noacc” dla znaku bez konta Waveloga.
    #[test]
    fn operator_i_brak_konta() {
        let dir = std::env::temp_dir().join(format!("logger-test-operator-{}-{}", std::process::id(), now_iso().replace(':', "")));
        let conn = open(&dir.join("log.sqlite")).unwrap();
        conn.execute_batch(
            "INSERT INTO account (id, name, base_url, owner, created_at, updated_at, operator) VALUES (1, 'SN0LPU', 'http://x', 'SN0LPU', 'a', 'a', 'SQ8BWM');
             INSERT INTO location (id, callsign, name, grid, source, created_at, updated_at, account_id, wavelog_station_id)
               VALUES (1, 'SN0LPU', 'Dom', 'KO11BB', 'log', 'a', 'a', 1, 6), (2, 'SN8N', 'Dom', 'KO11BB', 'log', 'a', 'a', NULL, NULL);
             INSERT INTO account (id, name, base_url, owner, user_id, created_at, updated_at) VALUES (2, 'SQ8BWM', 'http://x', 'SQ8BWM', 2, 'a', 'a');
             INSERT INTO location (id, callsign, name, grid, source, created_at, updated_at, account_id, wavelog_station_id)
               VALUES (3, 'SQ8BWM', 'Dom', 'KO11BB', 'log', 'a', 'a', 2, 5);
             INSERT INTO location_account (location_id, account_id) VALUES (1, 1), (3, 2);",
        )
        .unwrap();
        let op = |u: &str| conn.query_row("SELECT operator FROM qso WHERE uuid = ?1", [u], |r| r.get::<_, String>(0)).unwrap();
        let a = add_qso(&conn, &q("SN0LPU", "TE5TA", Some(1), None)).unwrap();
        assert_eq!(op(&a), "SQ8BWM", "z konta klubowego");
        let b = add_qso_src(&conn, &q("SN0LPU", "TE5TB", Some(1), Some("sq8bwa")), "wsjtx").unwrap();
        assert_eq!(op(&b), "SQ8BWA", "z rekordu (WSJT-X)");
        let c = add_qso(&conn, &q("SN8N", "TE5TC", Some(2), None)).unwrap();
        assert_eq!(op(&c), "SN8N", "bez konta — znak stacji");
        let d = add_qso_src(&conn, &q("SQ8BWM", "TE5TD", Some(3), Some("SQ8BWA")), "wsjtx").unwrap();
        assert_eq!(op(&d), "SQ8BWM", "konto osobiste — zawsze znak stacji, mimo innego operatora w rekordzie");
        let st = |u: &str| qso_json(&conn, u).unwrap()["sync"].as_str().unwrap().to_string();
        assert_eq!(st(&a), "wait");
        assert_eq!(st(&c), "noacc", "znak bez konta Waveloga — nie ⏳");
        assert_eq!(update_qso(&conn, &c, &q("SN8N", "TE5TC", Some(2), None)).unwrap(), "noacc");
        // znak stacji łączności już w Wavelogu — bez zmiany (29.11); niewysłanej — zmiana dozwolona
        conn.execute("UPDATE qso SET wavelog_id = 777, wavelog_account_id = 2, sync_state = 'synced' WHERE uuid = ?1", [&d]).unwrap();
        let e = update_qso(&conn, &d, &q("SQ8BWA", "TE5TD", Some(3), None)).unwrap_err();
        assert!(e.starts_with("qso.err.st_linked|SQ8BWM"), "{e}");
        assert_eq!(conn.query_row("SELECT station_callsign FROM qso WHERE uuid = ?1", [&d], |r| r.get::<_, String>(0)).unwrap(), "SQ8BWM");
        assert!(update_qso(&conn, &d, &q("SQ8BWM", "TE5TE", Some(3), None)).is_ok(), "ten sam znak, inna zmiana — dozwolona");
        assert!(update_qso(&conn, &c, &q("SN0LPU", "TE5TC", Some(2), None)).is_ok(), "niewysłana — zmiana znaku dozwolona");
    }

    /// Pusta baza (pierwsze uruchomienie): otwiera się, ma schemat, a interfejs dostaje zero lokalizacji i łączności
    /// (= stan „brak profilu” w app.js; test31 makiety sprawdza drugą stronę). Plik w nowym katalogu w /tmp.
    #[test]
    fn pusta_baza() {
        let dir = std::env::temp_dir().join(format!("logger-test-pusta-{}-{}", std::process::id(), now_iso().replace(':', "")));
        let path = dir.join("log.sqlite");
        assert!(!path.exists());
        let conn = open(&path).expect("otwarcie pustej bazy");
        assert!(list_locations(&conn).unwrap().is_empty());
        assert!(list_qsos(&conn, 1_000_000).unwrap().is_empty());
        assert_eq!(seed_locations(&conn).unwrap(), 0);
        assert!(list_locations(&conn).unwrap().is_empty());
        drop(conn);
        let conn = open(&path).expect("ponowne otwarcie (migracje już wykonane)");
        assert!(list_locations(&conn).unwrap().is_empty());
    }
}
