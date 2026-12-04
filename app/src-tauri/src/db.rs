//! Log database: a single SQLite file (decisions in WIZJA.md, section "Baza lokalna").
//!
//! - WAL mode + synchronous=FULL: a saved QSO survives a sudden power loss,
//! - every change in its own transaction,
//! - `quick_check` on open: a damaged database stops the program instead of silently carrying on,
//! - main fields as columns, all other ADIF fields in `adif_extra` (JSON) — nothing is lost,
//! - time always UTC, ISO 8601 text with `Z` (display format is the UI's business).

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i64 = 12;

/// Program identifier (Tauri: the window's data directory; here: the database directory). Formerly "pl.sq8bwm.logger"
/// (working name "logger") — on the first Log4Wave start the directory is moved (`migrate_data_dir`).
pub const APP_ID: &str = "pl.sq8bwm.log4wave";
pub const OLD_APP_ID: &str = "pl.sq8bwm.logger";
/// Program log next to the database (formerly "logger.log").
pub const LOG_FILE: &str = "log4wave.log";

/// Default database location: ~/.local/share/pl.sq8bwm.log4wave/log.sqlite (XDG).
pub fn default_path() -> PathBuf {
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_ID).join("log.sqlite")
}

/// The program was renamed (logger → Log4Wave): the old data directory (database, backups, tiles, photos, cty.csv and
/// window settings — WebKit keeps them in the same directory) is moved as a whole when the new one does not exist yet; a
/// symlink to the new one stays in the old place (other tools and notes with the old path keep working);
/// `logger.log` → `log4wave.log`. Returns a description of the change (for the log) or None when there was nothing to do.
pub fn migrate_data_dir() -> Result<Option<String>, String> {
    let Some(base) = dirs::data_dir() else { return Ok(None) };
    let (old, new) = (base.join(OLD_APP_ID), base.join(APP_ID));
    let old_is_dir = std::fs::symlink_metadata(&old).map(|m| m.is_dir()).unwrap_or(false);   // symlink — already moved
    if new.exists() || !old_is_dir {
        return Ok(None);
    }
    std::fs::rename(&old, &new).map_err(|e| format!("moving {} → {}: {e}", old.display(), new.display()))?;
    let log_old = new.join("logger.log");
    if log_old.exists() && !new.join(LOG_FILE).exists() {
        let _ = std::fs::rename(&log_old, new.join(LOG_FILE));
    }
    #[cfg(unix)]
    let link = std::os::unix::fs::symlink(&new, &old).map(|_| " (symlink left in the old place)").unwrap_or("");
    #[cfg(not(unix))]
    let link = "";
    Ok(Some(format!("data directory moved: {} → {}{link}", old.display(), new.display())))
}

/// Names in the data directory (next to the database) that used to be Polish are renamed once at startup, before anything
/// uses them: `kopie/` → `backups/` (with the backup kinds inside, `backups::migrate`), `zdjecia/` → `photos/`,
/// `kafelki/` → `tiles/`, `okno.json` → `window.json`, `katalog-<prog>.json` → `catalog-<prog>.json`. Only when the new
/// name is free: nothing is overwritten or deleted (an old name next to an existing new one stays); idempotent.
/// Returns one line for the log, or None when there was nothing to do.
pub fn migrate_names(db_path: &Path) -> Option<String> {
    let dir = match db_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let mut done = crate::backups::migrate(&dir);
    let mut pairs: Vec<(String, String)> = vec![
        ("zdjecia".into(), crate::lookup::PHOTO_DIR.into()),
        ("kafelki".into(), crate::tiles::DIR.into()),
        ("okno.json".into(), crate::window::FILE.into()),
    ];
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let prog = name.strip_prefix("katalog-").and_then(|x| x.strip_suffix(".json")).unwrap_or("");
        if !prog.is_empty() && prog.bytes().all(|b| b.is_ascii_alphanumeric()) {
            pairs.push((name.clone(), crate::catalogs::file_name(prog)));
        }
    }
    for (old, new) in pairs {
        let (o, n) = (dir.join(&old), dir.join(&new));
        if std::fs::symlink_metadata(&o).is_err() {
            continue;
        }
        if std::fs::symlink_metadata(&n).is_ok() {
            done.push(format!("{old} left as is ({new} already exists)"));
            continue;
        }
        match std::fs::rename(&o, &n) {
            Ok(()) => done.push(format!("{old} → {new}")),
            Err(e) => done.push(format!("{old} → {new} failed: {e}")),
        }
    }
    (!done.is_empty()).then(|| format!("data directory {}: old names renamed: {}", dir.display(), done.join("; ")))
}

/// Database preparation stage on open — the window shows it in the status bar (the program looked frozen during a schema
/// change; the backup before the change takes several seconds with 50k QSOs).
#[derive(Clone, Debug, serde::Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Prep {
    Check,
    Backup { from: i64, to: i64 },
    Migrate { from: i64, to: i64 },
}

/// Database preparation (check, backup, schema change) — one at a time in the whole program: other threads opening the
/// database (WSJT-X UDP, sync) wait for startup to finish instead of making a second backup and migrating in parallel.
static PREPARE: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn open(path: &Path) -> Result<Connection, String> {
    let conn = connect(path)?;
    prepare(&conn, path, &|_| {})?;
    Ok(conn)
}

/// Just the connection (directory, file, settings) — fast; no check and no schema change (that is `prepare`).
pub fn connect(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| tr!("cannot create {}: {e}", "nie mogę utworzyć {}: {e}", dir.display()))?;
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| tr!("cannot open database {}: {e}", "nie mogę otworzyć bazy {}: {e}", path.display()))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = FULL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(|e| tr!("database settings: {e}", "ustawienia bazy: {e}"))?;
    Ok(conn)
}

/// Integrity check, backup before a schema change and the change itself; `progress` receives the current stage.
pub fn prepare(conn: &Connection, path: &Path, progress: &dyn Fn(Prep)) -> Result<(), String> {
    let _one = PREPARE.lock().unwrap_or_else(|e| e.into_inner());
    progress(Prep::Check);
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|e| tr!("integrity check: {e}", "sprawdzenie spójności: {e}"))?;
    if check != "ok" {
        return Err(tr!("database {} is damaged: {check}", "baza {} jest uszkodzona: {check}", path.display()));
    }
    // before a schema change of an existing database — backup (backups.rs)
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(|e| e.to_string())?;
    if version > 0 && version < SCHEMA_VERSION {
        progress(Prep::Backup { from: version, to: SCHEMA_VERSION });
        let k = crate::backups::make(conn, path, &format!("{}{SCHEMA_VERSION}", crate::backups::BEFORE_SCHEMA))?;
        eprintln!("backup before schema change {version} → {SCHEMA_VERSION}: {}", k.path);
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
            -- QSO operator on this account's stations (club token: Wavelog does not report the token's creator and keeps
            -- the OPERATOR sent by the program); NULL = personal account
            ALTER TABLE account ADD COLUMN operator TEXT;
            PRAGMA user_version = 6;
            COMMIT;",
        )
        .map_err(|e| tr!("account operator (schema 6): {e}", "operator konta (schemat 6): {e}"))?;
    }
    if version < 7 {
        conn.execute_batch(
            "BEGIN;
            -- the account's chosen Wavelog stations: JSON array of station ids; NULL = default (personal account: all;
            -- club token: only stations matching logger locations) — an officer's club token sees the whole club log
            -- (SN0LPU: 7 stations, 5755 QSOs, of which 464 ours)
            ALTER TABLE account ADD COLUMN stations TEXT;
            PRAGMA user_version = 7;
            COMMIT;",
        )
        .map_err(|e| tr!("account station choice (schema 7): {e}", "wybór stacji konta (schemat 7): {e}"))?;
    }
    if version < 8 {
        conn.execute_batch(
            "BEGIN;
            -- contacted-station data from lookups (Wavelog /lookup: DXCC, zones, LoTW, the server's callbook with photo);
            -- found = 0: the callbook does not know the call (kept shorter — each such Wavelog query goes to HamQTH and QRZ)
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
        .map_err(|e| tr!("lookup cache (schema 8): {e}", "pamięć wyszukiwań (schemat 8): {e}"))?;
    }
    if version < 9 {
        conn.execute_batch(
            "BEGIN;
            -- removing an account only hides it (token deleted); QSO and location links stay, and re-adding the same
            -- account (address + user_id) restores them — replacing a token by remove/add once broke 28 442 links;
            -- renewing an API key must not break them
            ALTER TABLE account ADD COLUMN removed_at TEXT;
            PRAGMA user_version = 9;
            COMMIT;",
        )
        .map_err(|e| tr!("removing accounts without breaking links (schema 9): {e}", "usuwanie kont bez zrywania powiązań (schemat 9): {e}"))?;
    }
    if version < 10 {
        conn.execute_batch(
            "BEGIN;
            -- locations created in the logger: country and zones for the Wavelog station (required by POST /station),
            -- the to-be-created-in-Wavelog flag and the last note (refusal, logbook)
            ALTER TABLE location ADD COLUMN dxcc INTEGER;
            ALTER TABLE location ADD COLUMN cqz INTEGER;
            ALTER TABLE location ADD COLUMN ituz INTEGER;
            ALTER TABLE location ADD COLUMN wavelog_pending INTEGER NOT NULL DEFAULT 0;
            ALTER TABLE location ADD COLUMN wavelog_note TEXT;
            PRAGMA user_version = 10;
            COMMIT;",
        )
        .map_err(|e| tr!("locations created in the logger (schema 10): {e}", "lokalizacje zakładane w loggerze (schemat 10): {e}"))?;
    }
    if version < 11 {
        conn.execute_batch(
            "BEGIN;
            -- location name / QTH changed in the window — to be sent to the Wavelog station (PATCH /station)
            ALTER TABLE location ADD COLUMN wavelog_patch INTEGER NOT NULL DEFAULT 0;
            PRAGMA user_version = 11;
            COMMIT;",
        )
        .map_err(|e| tr!("location changes for Wavelog (schema 11): {e}", "zmiany lokalizacji do Waveloga (schemat 11): {e}"))?;
    }
    if version < 12 {
        migrate_v12(conn)?;
    }
    Ok(())
}

/// v12: several tokens of one club (two accounts can both hold the club's token). Account = server + token owner +
/// operator (before: UNIQUE (base_url, user_id) — a second club token would overwrite the first); a location (Wavelog
/// station) can belong to several accounts — `location_account`; `location.account_id` stays the account that creates
/// and changes the station (the first linked one, usually the officer). The account table is rebuilt with foreign keys
/// off (SQLite cannot drop a UNIQUE constraint otherwise).
fn migrate_v12(conn: &Connection) -> Result<(), String> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;").map_err(|e| tr!("schema 12: {e}", "schemat 12: {e}"))?;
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
        -- a QSO is recognised by its Wavelog id regardless of account (several tokens see the same one)
        CREATE INDEX IF NOT EXISTS qso_wavelog_id ON qso(wavelog_id) WHERE wavelog_id IS NOT NULL;
        PRAGMA user_version = 12;
        COMMIT;",
    );
    if r.is_err() {
        let _ = conn.execute_batch("ROLLBACK;");
    }
    let bad: i64 = conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap_or(0);
    conn.execute_batch("PRAGMA foreign_keys = ON;").map_err(|e| tr!("schema 12: {e}", "schemat 12: {e}"))?;
    r.map_err(|e| tr!("several tokens of one club (schema 12): {e}", "kilka tokenów jednego klubu (schemat 12): {e}"))?;
    if bad > 0 {
        eprintln!("schema 12: WARNING — {bad} foreign key violations after rebuilding the account table");
    }
    Ok(())
}

/// v4: sync in the window. Upload states (`qso.sync_state`), full list:
///   local   — new from this program, goes out on sync (from an import: not without a decision)
///   off     — do not send (switched off when saving, or a "don't send" decision)
///   send    — "send" decision (e.g. a QSO from QLog that QLog never uploaded)
///   hold    — from an import, never sent, the station is in Wavelog — waits for a decision
///   missing — sent according to QLog, but missing in Wavelog — waits for a decision
///   queued  — changed or deleted here, the change goes to Wavelog
///   synced  — matches Wavelog
///   conflict — to decide: details in `sync_conflict` (JSON)
///   error   — upload failed, retried on the next sync (description in `sync_error`)
/// `account.last_result` — numbers from the last run (for the account status in settings).
/// v5: two versions of text fields as in QLog. Columns `name`, `qth`, `comment`, `notes` — the version with Polish
/// letters (displayed and sent to Wavelog, which shows the plain fields), next to `*_ascii` — the ASCII version (ADIF
/// export, UDP; NULL = the text is already ASCII). The ASCII version from a QLog import is taken from `adif_extra`.
fn migrate_v5(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(
        "BEGIN;
        ALTER TABLE qso ADD COLUMN name_ascii TEXT;
        ALTER TABLE qso ADD COLUMN qth_ascii TEXT;
        ALTER TABLE qso ADD COLUMN comment_ascii TEXT;
        ALTER TABLE qso ADD COLUMN notes_ascii TEXT;
        -- fields to send with Polish letters despite the ASCII version in Wavelog (alignment; JSON list of field
        -- names), cleared after a successful upload
        ALTER TABLE qso ADD COLUMN wavelog_force TEXT;
        PRAGMA user_version = 5;
        COMMIT;",
    )
    .map_err(|e| tr!("ASCII versions of text fields (schema 5): {e}", "wersje ASCII pól tekstowych (schemat 5): {e}"))?;
    fill_ascii(conn)
}

/// Fields with two versions (text / ASCII).
pub const ASCII_FIELDS: [&str; 4] = ["name", "qth", "comment", "notes"];

/// ASCII versions: from `adif_extra` (QLog: the plain field differs from `*_intl`) into the columns, missing ones are
/// computed. After the migration and after a QLog import.
pub fn fill_ascii(conn: &Connection) -> Result<(), String> {
    let e = |x: rusqlite::Error| tr!("ASCII versions: {x}", "wersje ASCII: {x}");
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
    .map_err(|e| tr!("sync in the window (schema 4): {e}", "synchronizacja w oknie (schemat 4): {e}"))
}

/// v3: Wavelog accounts (token in the password store, here only address and owner), link between a location and the
/// account's station, last seen state of a QSO in Wavelog (`wavelog_snapshot`) — Wavelog does not report what changed,
/// so changes and deletions on its side are detected by comparing with this state.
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
    .map_err(|e| tr!("Wavelog accounts (schema 3): {e}", "konta Waveloga (schemat 3): {e}"))
}

/// v2: station locations (as in Wavelog: callsign, grid, QTH, my references). Empty references are '' (not NULL) so that
/// uniqueness works. Seeded from the log (`seed_locations`), later merged with Wavelog's locations.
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
    .map_err(|e| tr!("location table: {e}", "tabela lokalizacji: {e}"))?;
    seed_locations(conn)?;
    Ok(())
}

/// Locations from the log: groups (callsign, 6 grid characters, my references). MY_SIG repeating a POTA/WWFF/SOTA
/// reference (e.g. "POTA:PL-0371") is a duplicate, not a separate programme. Active = the callsign's most frequent
/// location. Existing ones are left alone.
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
        // MY_SIG = POTA/WWFF/SOTA with the same reference as the main field → duplicate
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
        // full grid (e.g. 8 characters KO11BB44) from the newest QSO in the group — grouping by 6 characters must not
        // lower the precision saved in new QSOs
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
            .map_err(|e| tr!("location: {e}", "lokalizacja: {e}"))?;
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
    /// Wavelog account and station (None — location only in the logger)
    pub account_id: Option<i64>,
    pub station_id: Option<i64>,
    /// waiting for the station to be created in Wavelog
    pub pending: bool,
    /// last note about the Wavelog station (refusal, logbook) — for the window
    pub note: Option<String>,
    /// name / QTH changed in the window, not yet sent to the Wavelog station
    pub patch: bool,
    /// all accounts (tokens) with this station — several tokens of one club (schema 12); removed ones excluded
    pub accounts: Vec<i64>,
}

/// Locations with QSO counts (for the order of profiles in the UI).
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

/// New location from the window. Empty reference fields are '' as for locations from the log.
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
    /// the callsign's Wavelog account (None — logger only); the station is created when the token has `station:write`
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

/// Saves a new location; returns its id. The same location (callsign, 6 grid characters, references) already exists —
/// error with its name. `active` — becomes the callsign's default (★). Account with `station:write` → "to be created in
/// Wavelog".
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
                .ok_or_else(|| tr!("no account {a}", "nie ma konta {a}"))?,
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
    .map_err(|e| tr!("location: {e}", "lokalizacja: {e}"))?;
    let id = tx.last_insert_rowid();
    if let Some(acc) = l.account_id {
        tx.execute("INSERT OR IGNORE INTO location_account (location_id, account_id) VALUES (?1, ?2)", rusqlite::params![id, acc])
            .map_err(|e| tr!("location: {e}", "lokalizacja: {e}"))?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(id)
}

/// Change of an existing location from the window: name, QTH, default ★. Grid and references do not change (another
/// place = new location + moving QSOs). Linked to a Wavelog station and name/QTH changed → to be sent (`wavelog_patch`);
/// ★ only in the logger (by design — Wavelog's active station is left alone). Returns: whether there is something to send.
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
        .ok_or_else(|| tr!("no location {id}", "nie ma lokalizacji {id}"))?;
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
    .map_err(|e| tr!("location: {e}", "lokalizacja: {e}"))?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(patch)
}

/// Location deletion — only without QSOs (matched as in `list_locations`: callsign, 6 grid characters, POTA/WWFF/SOTA).
/// The default ★ moves to the callsign's location with the most QSOs. The Wavelog station is left alone (DELETE /station
/// wipes its QSOs; the token has no station:delete anyway) — if the station is still there, sync will recreate the
/// location; the window warns about it.
pub fn delete_location(conn: &Connection, id: i64) -> Result<(), String> {
    let n: i64 = list_locations(conn)?.iter().find(|l| l.id == id).map(|l| l.qsos).ok_or_else(|| tr!("no location {id}", "nie ma lokalizacji {id}"))?;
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
            uuid            TEXT NOT NULL UNIQUE,      -- permanent identifier (sync, links)
            station_callsign TEXT NOT NULL,            -- my callsign (profile)
            operator        TEXT,
            call            TEXT NOT NULL,
            start_utc       TEXT NOT NULL,             -- ISO 8601, UTC, with Z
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
            adif_extra      TEXT NOT NULL DEFAULT '{}', -- other ADIF fields (JSON, lower-case names)
            group_uuid      TEXT,                       -- one QSO saved under several callsigns
            wavelog_id      INTEGER,
            wavelog_station_id INTEGER,
            sync_state      TEXT NOT NULL DEFAULT 'local', -- local | queued | synced | conflict | error
            sync_version    INTEGER NOT NULL DEFAULT 0,
            udp_sent_at     TEXT,
            source          TEXT NOT NULL,              -- manual | qlog | adif | wavelog
            source_ref      TEXT,                       -- e.g. QSO id in QLog
            created_at      TEXT NOT NULL,
            updated_at      TEXT NOT NULL,
            deleted_at      TEXT                        -- deletion = marker, to be confirmed by Wavelog
        );
        CREATE UNIQUE INDEX IF NOT EXISTS qso_source ON qso(source, source_ref) WHERE source_ref IS NOT NULL;
        CREATE INDEX IF NOT EXISTS qso_start ON qso(start_utc);
        CREATE INDEX IF NOT EXISTS qso_call ON qso(call);
        CREATE INDEX IF NOT EXISTS qso_station ON qso(station_callsign);
        PRAGMA user_version = 1;
        COMMIT;",
    )
    .map_err(|e| tr!("creating the schema: {e}", "tworzenie schematu: {e}"))?;
    Ok(())
}

/// Time from QLog ("2026-10-12T10:28:16.318+00:00" or "…Z") → "2026-10-12T10:28:16.318Z".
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

/// QSOs for the UI, in the shape the mock-up uses (app.js).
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

/// One QSO in the list_qsos format (e.g. added from WSJT-X — event to the window).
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
                // DXCC country (ADIF number; from the QLog import — for new ones the window computes it from cty.csv)
                "dxcc": r.get::<_, Option<i64>>(28)?,
                // my location (grid and references) — the window matches it to the callsign's location ("Location" column)
                "my_grid": s(r, 29)?, "my_pota": s(r, 30)?, "my_wwff": s(r, 31)?, "my_sota": s(r, 32)?, "my_sig": s(r, 33)?, "my_sig_info": s(r, 34)?,
                // linked to a QSO in Wavelog — station callsign locked in the edit window and in bulk change
                "linked": r.get::<_, bool>(36)?,
                // operator — assigning callsigns to operators from history (Settings → Callsigns and locations)
                "operator": s(r, 35)?,
            }))
        }
    }
}

/// Sources whose new QSOs ("local") go to Wavelog on their own: the window and WSJT-X. From an import — only after a decision.
pub fn sendable_source(source: &str) -> bool {
    matches!(source, "manual" | "wsjtx")
}

/// ADIF band from frequency (MHz); outside the bands — empty.
pub fn band_of(mhz: f64) -> String {
    const B: &[(f64, f64, &str)] = &[(0.1357, 0.1378, "2190m"), (0.472, 0.479, "630m"), (1.8, 2.0, "160m"), (3.5, 4.0, "80m"),
        (5.06, 5.45, "60m"), (7.0, 7.3, "40m"), (10.1, 10.15, "30m"), (14.0, 14.35, "20m"), (18.068, 18.168, "17m"), (21.0, 21.45, "15m"),
        (24.89, 24.99, "12m"), (28.0, 29.7, "10m"), (50.0, 54.0, "6m"), (70.0, 71.0, "4m"), (144.0, 148.0, "2m"), (222.0, 225.0, "1.25m"),
        (420.0, 450.0, "70cm"), (1240.0, 1300.0, "23cm"), (2300.0, 2450.0, "13cm")];
    B.iter().find(|(a, b, _)| mhz >= *a && mhz <= *b).map(|x| x.2.to_string()).unwrap_or_default()
}

/// Upload state for the UI ("Wavelog" column): ok ✓, wait ⏳, off —, hold ? (to decide), conflict ⚠, err ✗,
/// noacc — (waiting, but the station callsign has no Wavelog account — nothing will send it; previously a misleading ⏳).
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
        "local" if !sendable_source(source) => "off", // from an import, no station in Wavelog — goes nowhere
        _ => "wait",
    }
}

/// QSO from the UI (field names as in app.js).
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
    /// "Wavelog" switch when saving: false = do not send (state "off"); absent = send
    pub wavelog: Option<bool>,
    /// operator from the record (WSJT-X: OPERATOR); absent — from the station's account (`account.operator`), else the station callsign
    #[serde(default)]
    pub operator: Option<String>,
}

fn opt(s: &Option<String>) -> Option<&str> {
    s.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

pub(crate) fn check(q: &QsoIn) -> Result<(String, Option<String>), String> {
    if q.callsign.trim().is_empty() {
        return Err(tr!("missing the contacted station's callsign", "brak znaku korespondenta"));
    }
    if q.st.trim().is_empty() {
        return Err(tr!("missing my callsign (profile)", "brak mojego znaku (profilu)"));
    }
    let start = to_utc_iso(&q.start_time).ok_or_else(|| tr!("bad start time: {}", "zły czas początku: {}", q.start_time))?;
    let end = match q.end_time.as_deref() {
        Some(e) if !e.trim().is_empty() => Some(to_utc_iso(e).ok_or_else(|| tr!("bad end time: {e}", "zły czas końca: {e}"))?),
        _ => None,
    };
    Ok((start, end))
}

/// New QSO — one transaction; returns the uuid.
pub fn add_qso(conn: &Connection, q: &QsoIn) -> Result<String, String> {
    add_qso_src(conn, q, "manual")
}

/// New QSO with the given source (manual — the window, wsjtx — UDP from WSJT-X).
pub fn add_qso_src(conn: &Connection, q: &QsoIn, source: &str) -> Result<String, String> {
    let (start, end) = check(q)?;
    let uuid = uuid::Uuid::new_v4().to_string();
    let now = now_iso();
    // my data (grid, activation references) from the chosen location — it must belong to the same callsign
    let loc: Option<(String, String, String, String, String, String)> = match q.location_id {
        Some(id) => Some(
            conn.query_row(
                "SELECT grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info FROM location WHERE id = ?1 AND callsign = ?2",
                rusqlite::params![id, q.st.trim().to_uppercase()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .map_err(|_| tr!("location {id} does not belong to callsign {}", "lokalizacja {id} nie należy do znaku {}", q.st))?,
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
    .map_err(|e| tr!("saving the QSO: {e}", "zapis łączności: {e}"))?;
    // operator: from the record; absent — the operator of the location's account (club token); else the station callsign
    let acc_op: Option<String> = match q.location_id {
        Some(id) => conn
            .query_row("SELECT a.operator FROM location l JOIN account a ON a.id = l.account_id WHERE l.id = ?1 AND a.removed_at IS NULL", [id], |r| r.get(0))
            .unwrap_or(None),
        None => None,
    };
    // a callsign with a personal Wavelog account (SQ8BWM, SQ8BWA) — the operator is always that callsign, even when the
    // WSJT-X record names another
    let personal = personal_call(conn, &q.st).unwrap_or(false);
    let chosen = if personal { None } else { opt(&q.operator).map(str::to_uppercase).or_else(|| acc_op.filter(|o| !o.trim().is_empty()).map(|o| o.trim().to_uppercase())) };
    if let Some(op) = chosen {
        conn.execute("UPDATE qso SET operator = ?2 WHERE uuid = ?1", rusqlite::params![uuid, op]).map_err(|e| tr!("saving the operator: {e}", "zapis operatora: {e}"))?;
    }
    let a = |v: &Option<String>| opt(v).and_then(crate::adif::to_ascii);
    conn.execute(
        "UPDATE qso SET name_ascii = ?2, qth_ascii = ?3, comment_ascii = ?4 WHERE uuid = ?1",
        rusqlite::params![uuid, a(&q.name), a(&q.qth), a(&q.comment)],
    )
    .map_err(|e| tr!("saving the QSO (ASCII version): {e}", "zapis łączności (wersja ASCII): {e}"))?;
    Ok(uuid)
}

/// A callsign with a personal Wavelog account (SQ8BWM, SQ8BWA) — the operator of its QSOs is always that callsign.
pub fn personal_call(conn: &Connection, call: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM account WHERE upper(owner) = upper(?1) AND coalesce(trim(operator), '') = '' AND removed_at IS NULL)",
        [call.trim()],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

/// QSO change; fields outside the form (adif_extra, my_*, operator) stay untouched. In sync with Wavelog (and one whose
/// change upload failed) → "queued"; other states stay (decisions, "don't send", conflict).
/// Returns the upload state for the UI.
pub fn update_qso(conn: &Connection, uuid: &str, q: &QsoIn) -> Result<&'static str, String> {
    let (start, end) = check(q)?;
    // station callsign of a QSO already in Wavelog — only through the move (sync::move_qsos: first upload to the new
    // account, then delete from the old one); PATCH does not move a QSO to another account's log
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
                    -- changed name / QTH / comment: ASCII version recomputed; unchanged — kept (e.g. the one from QLog)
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
        .map_err(|e| tr!("changing the QSO: {e}", "zmiana łączności: {e}"))?;
    if n != 1 {
        return Err(tr!("no QSO {uuid} (or it is deleted)", "nie ma łączności {uuid} (albo jest usunięta)"));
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

/// Deletion = marker (to be confirmed by Wavelog on sync). All or none.
pub fn delete_qsos(conn: &mut Connection, uuids: &[String]) -> Result<usize, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let now = now_iso();
    let mut n = 0;
    {
        let mut st = tx
            // linked to Wavelog → queue (the deletion goes out on sync); an unsent one stays "local"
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
        return Err(tr!("deleted {n} of {} — nothing changed", "usuniętych {n} z {} — nic nie zmieniono", uuids.len())); // tx without commit = rollback
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(n)
}

/// Time format language from the system: LC_ALL, then LC_TIME, then LANG ("pl_PL.UTF-8" → "pl-PL").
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

    /// Operator: a callsign with a personal account — always itself; otherwise from the record > from the station's
    /// account (club token) > the station callsign; state "noacc" for a callsign without a Wavelog account.
    #[test]
    fn operator_and_no_account() {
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
        assert_eq!(op(&a), "SQ8BWM", "from the club account");
        let b = add_qso_src(&conn, &q("SN0LPU", "TE5TB", Some(1), Some("sq8bwa")), "wsjtx").unwrap();
        assert_eq!(op(&b), "SQ8BWA", "from the record (WSJT-X)");
        let c = add_qso(&conn, &q("SN8N", "TE5TC", Some(2), None)).unwrap();
        assert_eq!(op(&c), "SN8N", "no account — station callsign");
        let d = add_qso_src(&conn, &q("SQ8BWM", "TE5TD", Some(3), Some("SQ8BWA")), "wsjtx").unwrap();
        assert_eq!(op(&d), "SQ8BWM", "personal account — always the station callsign despite another operator in the record");
        let st = |u: &str| qso_json(&conn, u).unwrap()["sync"].as_str().unwrap().to_string();
        assert_eq!(st(&a), "wait");
        assert_eq!(st(&c), "noacc", "callsign without a Wavelog account — not ⏳");
        assert_eq!(update_qso(&conn, &c, &q("SN8N", "TE5TC", Some(2), None)).unwrap(), "noacc");
        // station callsign of a QSO already in Wavelog — locked; of an unsent one — change allowed
        conn.execute("UPDATE qso SET wavelog_id = 777, wavelog_account_id = 2, sync_state = 'synced' WHERE uuid = ?1", [&d]).unwrap();
        let e = update_qso(&conn, &d, &q("SQ8BWA", "TE5TD", Some(3), None)).unwrap_err();
        assert!(e.starts_with("qso.err.st_linked|SQ8BWM"), "{e}");
        assert_eq!(conn.query_row("SELECT station_callsign FROM qso WHERE uuid = ?1", [&d], |r| r.get::<_, String>(0)).unwrap(), "SQ8BWM");
        assert!(update_qso(&conn, &d, &q("SQ8BWM", "TE5TE", Some(3), None)).is_ok(), "same callsign, another change — allowed");
        assert!(update_qso(&conn, &c, &q("SN0LPU", "TE5TC", Some(2), None)).is_ok(), "unsent — callsign change allowed");
    }

    /// Empty database (first run): it opens, has the schema, and the UI gets zero locations and QSOs (= the "no profile"
    /// state in app.js; the mock-up's test31 checks the other side). File in a new directory in /tmp.
    #[test]
    fn empty_database() {
        let dir = std::env::temp_dir().join(format!("logger-test-pusta-{}-{}", std::process::id(), now_iso().replace(':', "")));
        let path = dir.join("log.sqlite");
        assert!(!path.exists());
        let conn = open(&path).expect("opening an empty database");
        assert!(list_locations(&conn).unwrap().is_empty());
        assert!(list_qsos(&conn, 1_000_000).unwrap().is_empty());
        assert_eq!(seed_locations(&conn).unwrap(), 0);
        assert!(list_locations(&conn).unwrap().is_empty());
        drop(conn);
        let conn = open(&path).expect("reopening (migrations already done)");
        assert!(list_locations(&conn).unwrap().is_empty());
    }
}
