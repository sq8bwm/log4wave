//! Log4Wave: SQLite database, QLog import, the window (Tauri) and a command-line mode.
//!
//! Command-line mode (no window — for importing and checking):
//!   log4wave --version | -V
//!   log4wave --import-qlog <qlog.db> [--db <log.sqlite>]
//!   log4wave --stats [--db <log.sqlite>]
//!   log4wave --add-account <Wavelog address> [--name <name>] [--operator <call>] [--db …]   (wl2_… token from standard
//!     input; --operator for a club token — the call of the person logging; a club's first token also needs --club)
//!   log4wave --replace-token <account id> [--db …]   (new token from standard input; the same Wavelog user)
//!   log4wave --accounts | --remove-account <id> | --rename-account <id> --name <name>
//!   log4wave --sync [--account <id>] [--dry-run] [--json] [--diffs <file.jsonl>] [--db …]
//!   log4wave --dxc <host:port> --call <call> [--cmd "sh/dx 10;set/nobeep"] [--seconds N]   (DX Cluster without a window, JSON)
//!   log4wave --lookup <call> [--raw] [--cache-days N] [--db …]   (contacted-station data via Wavelog; --raw — the whole server response)
//!   log4wave --account-stations <id> [--set <id,id…>|default]   (the account's Wavelog stations: chosen, default, location)
//!   log4wave --sync --push [--account <id>] [--json]     (only upload what is waiting, as after saving in the window)
//!   log4wave --backup | --backups [--db …]                                (database backup now / list of backups)
//!   log4wave --unpack <backup.sqlite.gz> <new file>                       (unpack a backup — restore)
//!   log4wave --udp-listen <addr:port>[,<addr:port>…] [--seconds N] [--db …]   (WSJT-X listener without a window; JSON events)
//!   log4wave --pending [--db …]                                          (QSOs waiting for a decision, JSON)
//!   log4wave --resolve <decision> <uuid>[,<uuid>…] [--db …]                (decisions as in the window: sync::resolve)
//! Without these options: the application window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
mod tr; // first: the tr! macro is used by the modules below
mod adif;
mod adif_file;
mod adif_import;
mod cat;
mod cty;
mod db;
mod dxcluster;
mod import_qlog;
mod knob;
mod catalogs;
mod backups;
mod lookup;
mod window;
mod rigctld;
mod spotsrc;
mod tiles;
mod secrets;
mod sync;
mod udp_out;
mod updates;
mod wsjtx;
mod wavelog;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::Emitter;

struct AppState {
    db: Mutex<rusqlite::Connection>,
    /// sync runs in its own thread with its own connection to the same file (WAL)
    db_path: PathBuf,
    sync_running: Arc<AtomicBool>,
    /// request for an upload-only run during another run — the thread does it after the current one ends
    push_again: Arc<AtomicBool>,
    /// database startup stage (`startup_status`)
    start: Arc<Mutex<serde_json::Value>>,
}

#[tauri::command]
async fn list_qsos(state: tauri::State<'_, AppState>, limit: Option<i64>) -> Result<Vec<serde_json::Value>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let r = db::list_qsos(&conn, limit.unwrap_or(5000));
    eprintln!("list_qsos(limit={limit:?}) -> {}", match &r { Ok(v) => format!("{} QSOs", v.len()), Err(e) => format!("error: {e}") });
    r
}

/// Version for the window and the log: "0.1.0 · 5758a5e · 2026-12-01" (build.rs; "+" — built with uncommitted changes).
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " · ", env!("LOG4WAVE_COMMIT"), " · ", env!("LOG4WAVE_BUILT"));

#[tauri::command]
fn app_info(state: tauri::State<'_, AppState>) -> serde_json::Value {
    let dir = state.db_path.parent().map(|d| d.display().to_string()).unwrap_or_default();
    serde_json::json!({"version": VERSION, "data_dir": dir, "log": state.db_path.with_file_name(db::LOG_FILE).display().to_string()})
}

/// Latest release on GitHub (updates.rs) — the window asks at startup and once a day; only a notice in the status bar.
#[tauri::command]
async fn update_check() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(updates::check).await.map_err(|e| e.to_string())?
}

/// Data directory (database, backups, log4wave.log) in the file manager — for reporting problems.
#[tauri::command]
fn open_data_dir(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let dir = state.db_path.parent().ok_or_else(|| tr!("no data directory", "brak katalogu danych"))?.to_path_buf();
    #[cfg(windows)]
    let r = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&dir).spawn();
    r.map(|_| ()).map_err(|e| tr!("opening {}: {e}", "otwieranie {}: {e}", dir.display()))
}

/// A callsign's page in the system browser (log menu: QRZ.com, HamQTH). Only https:// without spaces and quotes.
#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c.is_control()) {
        return Err(tr!("not opening address: {url}", "nie otwieram adresu: {url}"));
    }
    // system browser: Windows — FileProtocolHandler (no cmd and its special characters), macOS — open, others — xdg-open
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&url).spawn();
    r.map_err(|e| tr!("opening the page: {e}", "otwieranie strony: {e}"))?;
    Ok(())
}

/// Messages from the page (loading stages, JavaScript errors) to the program log.
#[tauri::command]
fn js_log(msg: String) {
    eprintln!("[page] {msg}");
}

// Writes from the window as async commands: they do not block the main (drawing) thread while waiting for the database
// lock held by sync (reconciliation in an IMMEDIATE transaction; busy_timeout).
#[tauri::command]
async fn add_qso(app: tauri::AppHandle, state: tauri::State<'_, AppState>, q: db::QsoIn) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let uuid = db::add_qso(&conn, &q)?;
    // new QSO → UDP targets (RadioDyplom Bridge, HamConnect…); a send error does not undo the save; paused by the switch — nothing
    if !udp_out::auto() {
        return Ok(uuid);
    }
    match udp_out::send(&conn, &uuid, &udp_out::targets(), false) {
        Ok(sent) if !sent.is_empty() => {
            let _ = app.emit("udp", serde_json::json!({"uuid": uuid, "call": q.callsign, "sent": sent}));
        }
        Ok(_) => {}
        Err(e) => {
            let _ = app.emit("udp", serde_json::json!({"uuid": uuid, "call": q.callsign, "error": e}));
        }
    }
    Ok(uuid)
}

/// "UDP" switch in the top bar — pausing and resuming sending of new QSOs.
#[tauri::command]
fn udp_out_auto(on: bool) {
    if udp_out::auto() != on {
        eprintln!("UDP: sending new QSOs {}", if on { "resumed" } else { "paused" });
    }
    udp_out::set_auto(on);
}

/// ADIF export, field chooser: fields the chosen QSOs have, with counts.
#[tauri::command]
async fn adif_fields(state: tauri::State<'_, AppState>, uuids: Vec<String>) -> Result<Vec<(String, usize)>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    adif_file::field_counts(&conn, &uuids)
}

/// ADIF export to a file chosen in the system "Save as" window. `fields` — only these (None: all); `dir` — the folder
/// the window opens in (the last one used). None — the window was cancelled; otherwise the path and the record count.
#[tauri::command]
async fn adif_export(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    uuids: Vec<String>,
    fields: Option<Vec<String>>,
    utf8: bool,
    name: String,
    dir: Option<String>,
    set: Option<String>,
) -> Result<Option<serde_json::Value>, String> {
    use tauri_plugin_dialog::DialogExt;
    let want: Option<std::collections::HashSet<String>> = fields.map(|f| f.into_iter().map(|x| x.to_uppercase()).collect());
    // the text first, while the database lock is held for a moment; the window may stay open for a long time
    let (text, n) = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        adif_file::export(&conn, &uuids, want.as_ref(), utf8, env!("CARGO_PKG_VERSION"), set.as_deref().unwrap_or(""))?
    };
    let mut d = app.dialog().file().set_file_name(&name).add_filter("ADIF", &["adi", "adif"]);
    if let Some(dir) = dir.filter(|d| std::path::Path::new(d).is_dir()).or_else(|| dirs::document_dir().map(|p| p.display().to_string())) {
        d = d.set_directory(dir);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || d.blocking_save_file()).await.map_err(|e| e.to_string())?;
    let Some(fp) = picked else { return Ok(None) };
    let path = fp.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, text.as_bytes()).map_err(|e| tr!("writing {}: {e}", "zapis {}: {e}", path.display()))?;
    eprintln!("ADIF export: {n} QSOs -> {}", path.display());
    Ok(Some(serde_json::json!({"path": path.display().to_string(), "count": n})))
}

/// One file of a split export: its name and its QSOs.
#[derive(serde::Deserialize)]
struct AdifPart {
    name: String,
    uuids: Vec<String>,
}

/// ADIF export to separate files (one per station callsign) in a folder chosen in the system window. Files that already
/// exist are not overwritten — then nothing is written. None — the window was cancelled; otherwise the folder and the
/// files with their record counts.
#[tauri::command]
async fn adif_export_split(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    parts: Vec<AdifPart>,
    fields: Option<Vec<String>>,
    utf8: bool,
    dir: Option<String>,
    set: Option<String>,
) -> Result<Option<serde_json::Value>, String> {
    use tauri_plugin_dialog::DialogExt;
    let want: Option<std::collections::HashSet<String>> = fields.map(|f| f.into_iter().map(|x| x.to_uppercase()).collect());
    let mut texts = Vec::new();
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        for p in parts {
            let (text, n) = adif_file::export(&conn, &p.uuids, want.as_ref(), utf8, env!("CARGO_PKG_VERSION"), set.as_deref().unwrap_or(""))?;
            texts.push((p.name, text, n));
        }
    }
    let mut d = app.dialog().file();
    if let Some(dir) = dir.filter(|d| std::path::Path::new(d).is_dir()).or_else(|| dirs::document_dir().map(|p| p.display().to_string())) {
        d = d.set_directory(dir);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || d.blocking_pick_folder()).await.map_err(|e| e.to_string())?;
    let Some(fp) = picked else { return Ok(None) };
    let folder = fp.into_path().map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for (path, name, n) in adif_file::write_parts(&folder, texts)? {
        eprintln!("ADIF export: {n} QSOs -> {}", path.display());
        files.push(serde_json::json!({"path": path.display().to_string(), "name": name, "count": n}));
    }
    Ok(Some(serde_json::json!({"dir": folder.display().to_string(), "files": files})))
}

/// ADIF import: a file chosen in the system "Open" window (`dir` — the folder it opens in). None — cancelled.
#[tauri::command]
async fn adif_import_pick(app: tauri::AppHandle, dir: Option<String>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file().add_filter("ADIF", &["adi", "adif", "ADI", "ADIF"]);
    if let Some(dir) = dir.filter(|d| std::path::Path::new(d).is_dir()).or_else(|| dirs::download_dir().map(|p| p.display().to_string())) {
        d = d.set_directory(dir);
    }
    let picked = tauri::async_runtime::spawn_blocking(move || d.blocking_pick_file()).await.map_err(|e| e.to_string())?;
    match picked {
        Some(fp) => Ok(Some(fp.into_path().map_err(|e| e.to_string())?.display().to_string())),
        None => Ok(None),
    }
}

/// ADIF import: the plan (`write` false — nothing is written) or the import itself (adif_import.rs).
#[tauri::command]
async fn adif_import(state: tauri::State<'_, AppState>, path: String, opts: adif_import::Opts, write: bool) -> Result<adif_import::Plan, String> {
    let bytes = std::fs::read(&path).map_err(|e| tr!("reading {path}: {e}", "odczyt {path}: {e}"))?;
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    adif_import::run(&conn, &bytes, &opts, write)
}

/// UDP send targets (from the window settings).
#[tauri::command]
fn udp_out_config(targets: Vec<udp_out::Target>) {
    udp_out::set_targets(targets);
}

/// "Send again via UDP" for the selected QSOs: number sent and errors.
#[tauri::command]
async fn udp_resend(state: tauri::State<'_, AppState>, uuids: Vec<String>) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let ts = udp_out::targets();
    let (mut ok, mut errors) = (0usize, Vec::new());
    for u in &uuids {
        for s in udp_out::send(&conn, u, &ts, false)? {
            if s.ok { ok += 1 } else { errors.push(format!("{}: {}", s.target, s.error.unwrap_or_default())) }
        }
    }
    errors.dedup();
    Ok(serde_json::json!({"sent": ok, "errors": errors}))
}

#[tauri::command]
async fn update_qso(state: tauri::State<'_, AppState>, uuid: String, q: db::QsoIn) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::update_qso(&conn, &uuid, &q).map(String::from)
}

#[tauri::command]
async fn delete_qsos(state: tauri::State<'_, AppState>, uuids: Vec<String>) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    db::delete_qsos(&mut conn, &uuids)
}

/// Sync with Wavelog in the background: accounts one by one, "sync" events to the window:
///   {type: "start", accounts, dry_run} · {type: "progress", account, stage, n, total}
///   {type: "report", account, name, report} · {type: "error", account, name, message} · {type: "done", dry_run}
#[tauri::command]
fn sync_start(app: tauri::AppHandle, state: tauri::State<AppState>, accounts: Option<Vec<i64>>, dry_run: bool, push_only: Option<bool>) -> Result<String, String> {
    let push_only = push_only.unwrap_or(false);
    if state.sync_running.swap(true, Ordering::SeqCst) {
        if push_only {
            // another run is going on: upload only right after it (a save during a full sync does not wait until tomorrow)
            state.push_again.store(true, Ordering::SeqCst);
            return Ok("queued".into());
        }
        return Err("sync.busy".into());
    }
    let running = state.sync_running.clone();
    let push_again = state.push_again.clone();
    let path = state.db_path.clone();
    std::thread::spawn(move || {
        struct Reset(Arc<AtomicBool>); // also after a panic — otherwise the button would stay blocked forever
        impl Drop for Reset {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _reset = Reset(running);
        let emit = |v: serde_json::Value| {
            let _ = app.emit("sync", v);
        };
        // a thread crash (panic) also ends with "error" + "done" — otherwise the window would wait forever (the progress
        // counter once kept spinning for 450 s after the thread was gone)
        let cur_mode = std::cell::Cell::new(if push_only { "push" } else { "sync" });
        let body = std::panic::AssertUnwindSafe(|| {
        let mut conn = match db::open(&path) {
            Ok(c) => c,
            Err(x) => {
                emit(serde_json::json!({"type": "error", "account": null, "message": x}));
                emit(serde_json::json!({"type": "done", "dry_run": dry_run}));
                return;
            }
        };
        let all = sync::list_accounts(&conn).unwrap_or_default();
        let list: Vec<sync::Account> = all.into_iter().filter(|a| accounts.as_ref().map_or(true, |ids| ids.contains(&a.id))).collect();
        let mut push_only = push_only;
        loop {
        let mode = if push_only { "push" } else { "sync" };
        cur_mode.set(mode);
        emit(serde_json::json!({"type": "start", "accounts": list.iter().map(|a| a.id).collect::<Vec<_>>(), "dry_run": dry_run, "mode": mode}));
        for a in &list {
            // progress at most every 150 ms (uploading thousands of QSOs does not flood the window with events)
            let last = std::cell::Cell::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
            let progress = |stage: &str, n: usize, total: usize| {
                if last.get().elapsed().as_millis() >= 150 || n == 0 || n == total {
                    last.set(std::time::Instant::now());
                    emit(serde_json::json!({"type": "progress", "account": a.id, "stage": stage, "n": n, "total": total, "mode": mode}));
                }
            };
            let r = if push_only { sync::push(&mut conn, a.id, &progress) } else { sync::sync(&mut conn, a.id, dry_run, &progress) };
            match r {
                Ok(rep) => emit(serde_json::json!({"type": "report", "account": a.id, "name": a.name, "report": rep, "mode": mode})),
                Err(x) => emit(serde_json::json!({"type": "error", "account": a.id, "name": a.name, "message": x, "mode": mode})),
            }
        }
        emit(serde_json::json!({"type": "done", "dry_run": dry_run, "mode": mode}));
        // a save in the window during the run asked for an upload — one more run (upload only)
        if push_again.swap(false, Ordering::SeqCst) && !dry_run {
            push_only = true;
            continue;
        }
        break;
        }
        });
        if let Err(p) = std::panic::catch_unwind(body) {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            eprintln!("sync aborted — program error: {msg}");
            emit(serde_json::json!({"type": "error", "account": null, "message": tr!("program error: {msg}", "błąd programu: {msg}"), "mode": cur_mode.get()}));
            emit(serde_json::json!({"type": "done", "dry_run": dry_run, "mode": cur_mode.get()}));
        }
    });
    Ok("started".into())
}

/// The log would otherwise grow for years (rigctld writes to it too): at startup, when larger than LOG_MAX, it moves to
/// `log4wave.1.log` (replacing the previous such copy) and a new one starts — at most ~2 × LOG_MAX remains.
const LOG_MAX: u64 = 5 * 1024 * 1024;
fn rotate_log(path: &std::path::Path) -> Option<u64> {
    let size = std::fs::metadata(path).ok()?.len();
    if size <= LOG_MAX {
        return None;
    }
    let old = path.with_extension("1.log");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(path, &old).ok().map(|_| size)
}

/// Window mode: program messages (stderr, panics too) are appended to `log4wave.log` next to the database — a program
/// started from the menu or from a closed terminal otherwise leaves no trace (once it was impossible to tell why sync
/// stopped). `LOG4WAVE_LOG=terminal` keeps stderr in the terminal.
#[cfg(unix)]
fn log_to_file(db_path: &std::path::Path) {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    if std::env::var("LOG4WAVE_LOG").as_deref() == Ok("terminal") {
        return;
    }
    let path = db_path.with_file_name(db::LOG_FILE);
    let rotated = rotate_log(&path);
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(f, "\n=== {} Log4Wave {} — database {}", db::now_iso(), VERSION, db_path.display());
    if let Some(n) = rotated {
        let _ = writeln!(f, "(previous log, {} MB, moved to {})", n / 1_048_576, path.with_extension("1.log").display());
    }
    // SAFETY: dup2 on an open file descriptor; stderr (2) is replaced, the file lives until the process ends
    unsafe {
        libc::dup2(f.as_raw_fd(), 2);
    }
    std::mem::forget(f);
}
/// Windows: a GUI program has no console — stderr goes to `log4wave.log` via SetStdHandle (std reads the handle on every
/// write). Panics and eprintln! land in the file as on Linux.
#[cfg(windows)]
fn log_to_file(db_path: &std::path::Path) {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;
    if std::env::var("LOG4WAVE_LOG").as_deref() == Ok("terminal") {
        return;
    }
    let path = db_path.with_file_name(db::LOG_FILE);
    let rotated = rotate_log(&path);
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(f, "\n=== {} Log4Wave {} — database {}", db::now_iso(), VERSION, db_path.display());
    if let Some(n) = rotated {
        let _ = writeln!(f, "(previous log, {} MB, moved to {})", n / 1_048_576, path.with_extension("1.log").display());
    }
    // SAFETY: handle of an open file; the file lives until the process ends (forget)
    unsafe {
        windows_sys::Win32::System::Console::SetStdHandle(windows_sys::Win32::System::Console::STD_ERROR_HANDLE, f.as_raw_handle() as _);
    }
    std::mem::forget(f);
}
#[cfg(not(any(unix, windows)))]
fn log_to_file(_db_path: &std::path::Path) {}

/// Daily backup (startup thread, after the database is prepared — the window does not wait): when the newest is older
/// than 20 h; then pruning by the rules (backups.rs); "backup" event — the status bar shows the new date.
fn daily_backup(h: &tauri::AppHandle, p: &std::path::Path) {
    match db::open(p).and_then(|c| backups::if_due(&c, p, 20)) {
        Ok(Some(k)) => {
            eprintln!("daily backup: {} ({} B)", k.path, k.size);
            for n in backups::prune(p) {
                eprintln!("removed old backup: {n}");
            }
            let _ = h.emit("backup", &k);
        }
        Ok(None) => {}
        Err(e) => eprintln!("daily backup FAILED: {e}"),
    }
}

/// Database startup stage for the window: connect → check → backup → migrate → ready | error (with a description).
#[tauri::command]
fn startup_status(state: tauri::State<'_, AppState>) -> serde_json::Value {
    state.start.lock().map(|v| v.clone()).unwrap_or_default()
}

/// CAT (rigctld) — channel to the CAT thread (cat.rs); configuration and tuning from the window.
struct CatState(Mutex<std::sync::mpsc::Sender<cat::Cmd>>);
struct KnobState(Mutex<std::sync::mpsc::Sender<knob::KnobCfg>>);

/// USB knob: enabled / device path / device in input-remapper.
#[tauri::command]
fn knob_config(state: tauri::State<KnobState>, cfg: knob::KnobCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cfg).map_err(|e| e.to_string())
}
struct DxcState(Mutex<std::sync::mpsc::Sender<dxcluster::Msg>>);
/// Spots from the programmes' services (POTA, WWFF, LLOTA) — spotsrc.rs.
struct SpotSrcState(Mutex<std::sync::mpsc::Sender<spotsrc::SrcCfg>>);

/// Reference catalogues PGA / POTA / WWFF (catalogs.rs): state (how many, from when), PGA gmina list, POTA prefixes.
#[tauri::command]
async fn ref_catalogs(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    Ok(catalogs::info(state.db_path.parent().ok_or_else(|| tr!("no data directory", "brak katalogu danych"))?))
}

/// Reference names from the catalogues: [[programme, reference]] → {"PROG REF": [name, active, extra] | null}.
#[tauri::command]
async fn ref_names(state: tauri::State<'_, AppState>, refs: Vec<(String, String)>) -> Result<serde_json::Value, String> {
    Ok(catalogs::names(state.db_path.parent().ok_or_else(|| tr!("no data directory", "brak katalogu danych"))?, &refs))
}

/// "Refresh now" in the settings: all catalogues in the background, result in the "catalogs" event.
#[tauri::command]
fn ref_catalogs_refresh(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let dir = state.db_path.parent().ok_or_else(|| tr!("no data directory", "brak katalogu danych"))?.to_path_buf();
    std::thread::spawn(move || catalogs_refresh(&app, &dir, 0));
    Ok(())
}

fn catalogs_refresh(app: &tauri::AppHandle, dir: &std::path::Path, days: u64) {
    let res: Vec<serde_json::Value> = catalogs::refresh_if_old(dir, days)
        .into_iter()
        .map(|(p, r)| {
            match &r {
                Ok(Some(n)) => eprintln!("catalogue {p}: downloaded, {n} entries"),
                Err(e) => eprintln!("catalogue {e}"),
                Ok(None) => {}
            }
            serde_json::json!({"prog": p, "n": r.as_ref().ok().cloned().flatten(), "error": r.err()})
        })
        .collect();
    let _ = app.emit("catalogs", serde_json::json!({"results": res, "info": catalogs::info(dir)}));
}

/// Spots from the programmes' services (POTA, WWFF, LLOTA): which are on (DX Cluster settings, spot list menu).
#[tauri::command]
fn spot_sources(state: tauri::State<SpotSrcState>, cfg: spotsrc::SrcCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cfg).map_err(|e| e.to_string())
}

/// DX Cluster: server, callsign, commands after login (from the window settings); "dxc" events.
#[tauri::command]
fn dxc_config(state: tauri::State<DxcState>, cfg: dxcluster::DxcCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(dxcluster::Msg::Config(cfg)).map_err(|e| e.to_string())
}

/// DXCC country table (cty.csv) for marking spots; a newer one from the network when older than 14 days (used on the next read).
#[tauri::command]
async fn cty_table(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let p = state.db_path.clone();
    std::thread::spawn(move || match cty::refresh_if_old(&p, 14) {
        Ok(true) => eprintln!("cty.csv: downloaded a newer country table"),
        Ok(false) => {}
        Err(e) => eprintln!("cty.csv: {e}"),
    });
    cty::table(&state.db_path)
}

/// A line to the cluster (spot "DX <kHz> <call> <comment>", command); result in the "dxc" event (sent / send_error).
#[tauri::command]
fn dxc_send(state: tauri::State<DxcState>, line: String) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(dxcluster::Msg::Send(line)).map_err(|e| e.to_string())
}

#[tauri::command]
fn cat_config(state: tauri::State<CatState>, cfg: cat::CatCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::Config(cfg)).map_err(|e| e.to_string())
}

/// Radio models from Hamlib (`rigctld -l`) — the list in the settings for the "radio via USB" source.
#[tauri::command]
async fn cat_models() -> Result<Vec<serde_json::Value>, String> {
    rigctld::models()
}

/// Serial ports with device names (Windows: COMn, Linux: /dev/serial/by-id, ttyUSB, ttyACM).
#[tauri::command]
async fn cat_ports() -> Vec<serde_json::Value> {
    rigctld::ports()
}

#[tauri::command]
fn cat_set_freq(state: tauri::State<CatState>, hz: u64) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetFreq(hz)).map_err(|e| e.to_string())
}

/// Connect to the radio again with the same settings (radio bar menu); our own rigctld is restarted.
#[tauri::command]
fn cat_reconnect(state: tauri::State<CatState>) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::Reconnect).map_err(|e| e.to_string())
}

/// Radio power on/off: `\set_powerstat 1/0` via the CAT thread.
#[tauri::command]
fn cat_set_powerstat(state: tauri::State<CatState>, on: bool) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetPowerstat(on)).map_err(|e| e.to_string())
}

/// Transmit: `T 1` / `T 0` via the CAT thread.
#[tauri::command]
fn cat_set_ptt(state: tauri::State<CatState>, on: bool) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetPtt(on)).map_err(|e| e.to_string())
}

/// Power in watts to the radio (CAT).
#[tauri::command]
fn cat_set_power(state: tauri::State<CatState>, watts: f64) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetPower(watts)).map_err(|e| e.to_string())
}

#[tauri::command]
fn cat_set_mode(state: tauri::State<CatState>, mode: String) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetMode(mode)).map_err(|e| e.to_string())
}

/// UDP from WSJT-X — channel to the listener thread (wsjtx.rs).
struct UdpState(Mutex<std::sync::mpsc::Sender<wsjtx::UdpCfg>>);

#[tauri::command]
fn udp_config(state: tauri::State<UdpState>, cfg: wsjtx::UdpCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cfg).map_err(|e| e.to_string())
}

/// Database backups for the settings window: directory and list (newest first).
#[tauri::command]
async fn backup_list(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    // database path with "~" instead of the home directory — for the status bar
    let db = state.db_path.display().to_string();
    let db = match dirs::home_dir().map(|h| h.display().to_string()) {
        Some(h) if db.starts_with(&h) => format!("~{}", &db[h.len()..]),
        _ => db,
    };
    Ok(serde_json::json!({"dir": backups::dir(&state.db_path).display().to_string(), "db": db, "items": backups::list(&state.db_path)}))
}

/// Backup now (button) — own connection, the window does not wait for the lock.
#[tauri::command]
async fn backup_now(state: tauri::State<'_, AppState>) -> Result<backups::Backup, String> {
    let path = state.db_path.clone();
    let conn = db::open(&path)?;
    let k = backups::make(&conn, &path, backups::MANUAL)?;
    backups::prune(&path);
    Ok(k)
}

#[tauri::command]
fn sync_running(state: tauri::State<AppState>) -> bool {
    state.sync_running.load(Ordering::SeqCst)
}

#[tauri::command]
async fn list_pending(state: tauri::State<'_, AppState>) -> Result<Vec<sync::Pending>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::list_pending(&conn)
}

#[tauri::command]
async fn resolve(state: tauri::State<'_, AppState>, uuids: Vec<String>, action: String) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::resolve(&mut conn, &uuids, &action)
}

/// New account from the window: the token is checked in Wavelog (GET /token) and goes only to the password store.
#[tauri::command]
async fn add_account(
    state: tauri::State<'_, AppState>, url: String, name: Option<String>, token: String, operator: Option<String>, club: Option<bool>,
) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let name = name.filter(|n| !n.trim().is_empty());
    let (a, missing, replaced) = sync::add_account(&conn, &url, name.as_deref(), &token, operator.as_deref(), club.unwrap_or(false))?;
    Ok(serde_json::json!({"account": a, "missing": missing, "replaced": replaced}))
}

/// The account's Wavelog stations for the choice dialog (asks Wavelog for the station list; the database is locked only while comparing).
#[tauri::command]
async fn account_stations(state: tauri::State<'_, AppState>, id: i64) -> Result<Vec<serde_json::Value>, String> {
    let acc = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        sync::list_accounts(&conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| tr!("no account {id}", "nie ma konta {id}"))?
    };
    let token = acc.token()?;
    let r = wavelog::Client::new(&acc.base_url, &token).request("GET", "station", None)?;
    if !r.ok() {
        return Err(tr!("station list: {}", "lista stacji: {}", r.error_text()));
    }
    let all: Vec<serde_json::Value> = r.body["data"].as_array().cloned().unwrap_or_default();
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::station_choices(&conn, &acc, &all)
}

/// Contacted-station data from Wavelog (result cache: `cache_days`, 0 — always from the network). Without an account with
/// `lookup:read` — {"noaccount": true} (the window shows a hint instead of an error).
#[tauri::command]
async fn lookup_call(state: tauri::State<'_, AppState>, call: String, cache_days: Option<i64>) -> Result<serde_json::Value, String> {
    let call = call.trim().to_uppercase();
    if call.len() < 3 {
        return Ok(serde_json::Value::Null);
    }
    let days = cache_days.unwrap_or(10);
    let acc = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        if let Some((d, at)) = lookup::cached(&conn, &call, days)? {
            let name = lookup::lookup_account(&conn)?.map(|a| a.name).unwrap_or_default();
            return Ok(lookup::for_ui(&d, &at, true, &name));
        }
        match lookup::lookup_account(&conn)? {
            Some(a) => a,
            None => return Ok(serde_json::json!({"noaccount": true})),
        }
    };
    let data = lookup::fetch(&acc, &call)?;
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let at = lookup::store(&conn, &call, &data)?;
    Ok(lookup::for_ui(&data, &at, false, &acc.name))
}

/// Contacted station's photo (`data:` URL) — downloaded by the program and kept in the `zdjecia/` directory next to the database.
#[tauri::command]
async fn lookup_photo(state: tauri::State<'_, AppState>, url: String) -> Result<String, String> {
    lookup::photo(&state.db_path, &url)
}

/// The account's station choice (None — default rule).
#[tauri::command]
async fn set_account_stations(state: tauri::State<'_, AppState>, id: i64, stations: Option<Vec<i64>>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::set_stations(&conn, id, stations.as_deref())
}

/// Account name — change from the settings window.
#[tauri::command]
async fn rename_account(state: tauri::State<'_, AppState>, id: i64, name: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::rename_account(&conn, id, &name)
}

/// Replacing an account's token (card in the settings) — sync::replace_token.
#[tauri::command]
async fn replace_token(state: tauri::State<'_, AppState>, id: i64, token: String) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let (a, missing) = sync::replace_token(&conn, id, &token)?;
    Ok(serde_json::json!({"account": a, "missing": missing}))
}

/// Account operator (club token) — change from the settings window.
#[tauri::command]
async fn set_account_operator(state: tauri::State<'_, AppState>, id: i64, operator: Option<String>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::set_operator(&conn, id, operator.as_deref())
}

#[tauri::command]
async fn remove_account(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    if state.sync_running.load(Ordering::SeqCst) {
        return Err("sync.busy".into());
    }
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::remove_account(&mut conn, id)
}

/// New location from the window; returns its id and whether it waits for a Wavelog station (the window then starts an upload).
#[tauri::command]
async fn add_location(state: tauri::State<'_, AppState>, loc: db::LocationIn) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let id = db::add_location(&conn, &loc)?;
    let pending: bool = conn.query_row("SELECT wavelog_pending FROM location WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? != 0;
    eprintln!("new location {id}: {} {} \"{}\"{}", loc.callsign, loc.grid, loc.name, if pending { " — to be created in Wavelog" } else { "" });
    Ok(serde_json::json!({"id": id, "pending": pending}))
}

/// Location change from the window: name, QTH, ★. Returns whether the change waits to be sent to the Wavelog station.
#[tauri::command]
async fn update_location(state: tauri::State<'_, AppState>, id: i64, name: String, qth: String, active: bool) -> Result<bool, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let r = db::update_location(&conn, id, &name, &qth, active)?;
    eprintln!("location {id}: \"{name}\", QTH \"{qth}\"{}{}", if active { ", default" } else { "" }, if r { " — to be sent to Wavelog" } else { "" });
    Ok(r)
}

/// Moving QSOs to another location (dry run — classification with a Wavelog read; for real — the changes). Own database
/// connection: reads and deletions in Wavelog take time, and the window keeps saving meanwhile.
#[tauri::command]
async fn move_qsos(
    state: tauri::State<'_, AppState>,
    uuids: Vec<String>,
    location_id: i64,
    operator: Option<String>,
    dry_run: bool,
) -> Result<sync::MoveReport, String> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = db::open(&path)?;
        let r = sync::move_qsos(&mut c, &uuids, location_id, operator.as_deref(), dry_run)?;
        if !dry_run {
            eprintln!(
                "moving {} QSOs to location {location_id}{}: done {}, untouched {}",
                uuids.len(),
                operator.as_deref().map(|o| format!(", operator {o}")).unwrap_or_default(),
                r.done,
                r.blocked.len()
            );
        }
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Callsign grids from the lookup cache (map) — no network.
#[tauri::command]
async fn cached_grids(state: tauri::State<'_, AppState>, calls: Vec<String>) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    lookup::cached_grids(&conn, &calls)
}

/// OpenStreetMap tile — data: URL; on-disk cache next to the database, at most 2 downloads at once.
#[tauri::command]
async fn map_tile(state: tauri::State<'_, AppState>, z: u32, x: u32, y: u32) -> Result<String, String> {
    let p = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || tiles::tile(&p, z, x, y)).await.map_err(|e| e.to_string())?
}

/// Deleting a location without QSOs.
#[tauri::command]
async fn delete_location(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::delete_location(&conn, id)?;
    eprintln!("location {id} deleted");
    Ok(())
}

#[tauri::command]
async fn list_locations(state: tauri::State<'_, AppState>) -> Result<Vec<db::Location>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::list_locations(&conn)
}

/// Wavelog accounts for the settings window (without tokens — those are only in the password store).
#[tauri::command]
async fn list_accounts(state: tauri::State<'_, AppState>) -> Result<Vec<sync::Account>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::list_accounts(&conn)
}

/// UI size: zoom of the whole view (like Ctrl + in a browser) and the minimum window in the same proportion — in page
/// units the window is always at least 1200 × 600, so the layout does not overlap.
#[tauri::command]
fn set_ui_zoom(window: tauri::WebviewWindow, zoom: f64) -> Result<(), String> {
    let z = zoom.clamp(0.5, 2.0);
    window.set_zoom(z).map_err(|e| tr!("zoom: {e}", "powiększenie: {e}"))?;
    let min = tauri::LogicalSize::new(1200.0 * z, 600.0 * z);
    window.set_min_size(Some(min)).map_err(|e| tr!("minimum size: {e}", "minimalny rozmiar: {e}"))?;
    // window smaller than the new minimum — enlarge it (the window manager enforces the minimum only on resize)
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let cur = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(scale);
    if cur.width < min.width || cur.height < min.height {
        window
            .set_size(tauri::LogicalSize::new(cur.width.max(min.width), cur.height.max(min.height)))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// System fonts (Linux: fontconfig): all families and monospace families. Elsewhere — empty lists (the name can be typed
/// in the settings).
#[tauri::command]
fn list_fonts() -> serde_json::Value {
    let fams = |pattern: &str| -> Vec<String> {
        let out = std::process::Command::new("fc-list").args([pattern, "family"]).output();
        let mut v: Vec<String> = match out {
            Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
                .lines()
                .filter_map(|l| l.split(',').next())
                .map(|f| f.trim().replace('\\', ""))
                .filter(|f| !f.is_empty() && !f.starts_with('.'))
                .collect(),
            _ => Vec::new(),
        };
        v.sort_by_key(|f| f.to_lowercase());
        v.dedup();
        v
    };
    serde_json::json!({ "all": fams(":"), "mono": fams(":spacing=mono") })
}

#[tauri::command]
fn system_locale() -> String {
    db::system_locale()
}

/// Language of the window ("pl", "en"…) — the language of backend messages (tr.rs).
#[tauri::command]
fn set_ui_lang(lang: String) {
    tr::set(&lang);
}

#[tauri::command]
async fn stats(state: tauri::State<'_, AppState>) -> Result<db::Stats, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::stats(&conn)
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn print_stats(conn: &rusqlite::Connection) -> Result<(), String> {
    let s = db::stats(conn)?;
    println!("QSOs: {}", s.total);
    println!("from {} to {}", s.first.unwrap_or_default(), s.last.unwrap_or_default());
    for (st, n) in s.by_station {
        println!("  {st:<12} {n}");
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // version without a window and without touching data (packages, bug reports)
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Log4Wave {VERSION}");
        return;
    }
    // the program was renamed (logger → Log4Wave): the old data directory is moved — only with the default database
    let moved = if arg_value(&args, "--db").is_none() { db::migrate_data_dir() } else { Ok(None) };
    let db_path = arg_value(&args, "--db").map(PathBuf::from).unwrap_or_else(db::default_path);
    match &moved {
        Ok(Some(m)) => eprintln!("{m}"),
        Ok(None) => {}
        Err(e) => eprintln!("error: {e}"),
    }
    // names in the data directory that used to be Polish (kopie/ → backups/, okno.json → window.json, …): renamed before
    // anything (backups, catalogues, tiles, photos, the window) uses them; also for command-line runs
    let renamed = db::migrate_names(&db_path);
    if let Some(m) = &renamed {
        eprintln!("{m}");
    }

    if let Some(src) = arg_value(&args, "--import-qlog") {
        let result = db::open(&db_path).and_then(|mut conn| {
            let r = import_qlog::import(&PathBuf::from(&src), &mut conn)?;
            println!("database: {}", db_path.display());
            println!(
                "read: {}, added: {}, already present: {}, without a valid time: {}, callsigns stripped of whitespace: {}",
                r.read, r.inserted, r.already, r.bad_time, r.trimmed_calls
            );
            let n = db::seed_locations(&conn)?;
            println!("new locations from the log: {n}");
            print_stats(&conn)
        });
        if let Err(e) = result {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    // password store test: write, read, delete a test entry (touches nothing else)
    if let Some(file) = arg_value(&args, "--adif-import") {
        // plan (--dry-run) or import; --station CALL for all QSOs, --comment TEXT appended, --no-wavelog; --json — the plan as JSON
        let r = (|| -> Result<adif_import::Plan, String> {
            let bytes = std::fs::read(&file).map_err(|e| format!("{file}: {e}"))?;
            let c = db::open(&db_path)?;
            let mut opts = adif_import::Opts { wavelog: Some(!args.iter().any(|a| a == "--no-wavelog")), ..Default::default() };
            if let Some(st) = arg_value(&args, "--station") {
                opts.overrides.push(adif_import::Override { field: "station_callsign".into(), value: st, mode: "always".into() });
            }
            if let Some(cm) = arg_value(&args, "--comment") {
                opts.overrides.push(adif_import::Override { field: "comment".into(), value: cm, mode: "append".into() });
            }
            adif_import::run(&c, &bytes, &opts, !args.iter().any(|a| a == "--dry-run"))
        })();
        match r {
            Ok(p) if args.iter().any(|a| a == "--json") => println!("{}", serde_json::to_string_pretty(&p).unwrap_or_default()),
            Ok(p) => {
                println!("rows {} (joined {}), new {}, duplicates {}, errors {}, added {}", p.rows, p.merged, p.new, p.dups, p.errors, p.added);
                for g in &p.groups {
                    println!("  {} {} {} — {} QSOs → {}{}", g.callsign, g.grid, g.refs.join(" "), g.n, g.name, if g.location.is_none() { " (new)" } else { "" });
                }
                for e in &p.ex_err {
                    println!("  error: {e}");
                }
            }
            Err(e) => { eprintln!("error: {e}"); std::process::exit(1); }
        }
        return;
    }
    if let Some(out) = arg_value(&args, "--adif-export") {
        // all QSOs (or --station CALL) to an ADIF file; --utf8 — with Polish letters; never overwrites
        let r = (|| -> Result<usize, String> {
            if std::path::Path::new(&out).exists() {
                return Err(format!("{out} already exists"));
            }
            let c = db::open(&db_path)?;
            let station = arg_value(&args, "--station").map(|s| s.to_uppercase());
            let mut st = c
                .prepare("SELECT uuid FROM qso WHERE deleted_at IS NULL AND (?1 IS NULL OR upper(station_callsign) = ?1) ORDER BY start_utc")
                .map_err(|e| e.to_string())?;
            let ids: Vec<String> = st.query_map([station], |r| r.get(0)).map_err(|e| e.to_string())?.collect::<Result<_, _>>().map_err(|e| e.to_string())?;
            let (text, n) = adif_file::export(&c, &ids, None, args.iter().any(|a| a == "--utf8"), env!("CARGO_PKG_VERSION"), "all fields")?;
            std::fs::write(&out, text).map_err(|e| e.to_string())?;
            Ok(n)
        })();
        match r {
            Ok(n) => println!("exported {n} QSOs to {out}"),
            Err(e) => { eprintln!("error: {e}"); std::process::exit(1); }
        }
        return;
    }
    if args.iter().any(|a| a == "--test-secrets") {
        let user = "test:usun-mnie";
        let r = secrets::set(user, "wartosc-probna-123")
            .and_then(|_| secrets::get(user))
            .and_then(|v| { println!("read: {}", if v.as_deref() == Some("wartosc-probna-123") { "matches" } else { "DOES NOT MATCH" }); secrets::delete(user) })
            .and_then(|_| secrets::get(user))
            .map(|v| println!("after deletion: {}", if v.is_none() { "no entry" } else { "the entry is still there!" }));
        if let Err(e) = r { eprintln!("error: {e}"); std::process::exit(1); }
        return;
    }
    if let Some(id) = arg_value(&args, "--replace-token") {
        // replace the token of account <id>; token from standard input (like --add-account)
        let mut token = String::new();
        let _ = std::io::stdin().read_line(&mut token);
        let id: i64 = id.parse().unwrap_or(0);
        match db::open(&db_path).and_then(|c| sync::replace_token(&c, id, &token)) {
            Ok((a, missing)) => {
                println!("account {} \"{}\": token replaced (owner {}), scopes: {}", a.id, a.name, a.owner, a.scopes);
                if !missing.is_empty() {
                    println!("WARNING: missing scopes {}", missing.join(", "));
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(url) = arg_value(&args, "--add-account") {
        // token only from standard input — in the arguments it would be visible in `ps` and in the shell history
        let mut token = String::new();
        if let Err(e) = std::io::stdin().read_line(&mut token) {
            eprintln!("error: reading the token: {e}");
            std::process::exit(1);
        }
        let name = arg_value(&args, "--name");
        let operator = arg_value(&args, "--operator");
        let club = args.iter().any(|a| a == "--club");   // confirmation: a club station's token (the owner's first token)
        match db::open(&db_path).and_then(|c| sync::add_account(&c, &url, name.as_deref(), &token, operator.as_deref(), club)) {
            Err(e) if e.starts_with("acc.err.club_confirm|") => {
                let p: Vec<&str> = e.split('|').collect();
                eprintln!("error: the token belongs to {} — if it is a club station's token used by operator {}, add --club; if it is a personal one, leave out --operator",
                    p.get(1).unwrap_or(&""), p.get(2).unwrap_or(&""));
                std::process::exit(1);
            }
            Ok((a, missing, replaced)) => {
                if replaced {
                    println!("the account was already on the list — only the token was replaced (name and operator unchanged)");
                }
                println!("account {}: \"{}\", owner {} (user_id {:?}), operator {}, {}", a.id, a.name, a.owner, a.user_id,
                    a.operator.as_deref().unwrap_or("—"), a.base_url);
                println!("scopes: {}", a.scopes);
                if !missing.is_empty() {
                    println!("WARNING: missing scopes {} — sync will not be complete", missing.join(", "));
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--accounts") {
        match db::open(&db_path).and_then(|c| sync::list_accounts(&c)) {
            Ok(v) => {
                for a in v {
                    println!("{}  \"{}\"  {}  owner {}  last {}", a.id, a.name, a.base_url, a.owner, a.last_sync.unwrap_or("—".into()));
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(t) = arg_value(&args, "--tile") {
        // tile z/x/y (cache tests): prints the data: URL length or the error
        let v: Vec<u32> = t.split('/').filter_map(|x| x.parse().ok()).collect();
        let r = match v[..] { [z, x, y] => tiles::tile(&db_path, z, x, y), _ => Err("--tile z/x/y".into()) };
        match r {
            Ok(u) => println!("ok {}", u.len()),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(path) = arg_value(&args, "--knob") {
        // knob without a window (tests, key discovery): JSON events for --seconds N; --remapper "" — no input-remapper
        let secs: u64 = arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(10);
        let tx = knob::start_with(Arc::new(|v| println!("{}", serde_json::json!({"event": "knob", "data": v}))));
        let remapper = arg_value(&args, "--remapper").unwrap_or_else(|| knob::DEFAULT_REMAPPER.into());
        let _ = tx.send(knob::KnobCfg { enabled: true, path, remapper });
        std::thread::sleep(std::time::Duration::from_secs(secs));
        drop(tx);
        knob::release();
        return;
    }
    if let Some(id) = arg_value(&args, "--delete-location") {
        let r = id.parse::<i64>().map_err(|_| format!("bad number: {id}")).and_then(|id| db::open(&db_path).and_then(|c| db::delete_location(&c, id)));
        match r {
            Ok(()) => println!("deleted"),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(js) = arg_value(&args, "--update-location") {
        // {"id", "name", "qth", "active"} — as from the window; `--sync --push` then sends the station change to Wavelog
        let r = serde_json::from_str::<serde_json::Value>(&js).map_err(|e| format!("bad JSON: {e}")).and_then(|v| {
            let c = db::open(&db_path)?;
            db::update_location(&c, v["id"].as_i64().ok_or("missing id")?, v["name"].as_str().unwrap_or(""), v["qth"].as_str().unwrap_or(""), v["active"].as_bool().unwrap_or(false))
        });
        match r {
            Ok(p) => println!("{}", if p { "to send" } else { "saved" }),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(list) = arg_value(&args, "--move-qsos") {
        // uuid,uuid… --location N [--operator CALL] [--dry-run] — report JSON (MoveReport)
        let uuids: Vec<String> = list.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let r = arg_value(&args, "--location").and_then(|x| x.parse::<i64>().ok()).ok_or_else(|| "missing --location N".to_string())
            .and_then(|lid| db::open(&db_path).and_then(|mut c| sync::move_qsos(&mut c, &uuids, lid, arg_value(&args, "--operator").as_deref(), args.iter().any(|a| a == "--dry-run"))));
        match r {
            Ok(rep) => println!("{}", serde_json::to_string(&rep).unwrap_or_default()),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(js) = arg_value(&args, "--add-location") {
        // new location (JSON as from the window: callsign, name, grid, pota…, account_id, dxcc, cq, itu); `--sync --push`
        // then creates the station in Wavelog
        let r = serde_json::from_str::<db::LocationIn>(&js).map_err(|e| format!("bad location JSON: {e}"))
            .and_then(|l| db::open(&db_path).and_then(|c| db::add_location(&c, &l)));
        match r {
            Ok(id) => println!("{id}"),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(id) = arg_value(&args, "--rename-account") {
        let name = arg_value(&args, "--name").unwrap_or_default();
        let r = id.parse::<i64>().map_err(|_| format!("bad account number: {id}"))
            .and_then(|id| db::open(&db_path).and_then(|c| sync::rename_account(&c, id, &name)));
        match r {
            Ok(()) => println!("account {id}: name \"{}\"", name.trim()),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(id) = arg_value(&args, "--remove-account") {
        let r = id.parse::<i64>().map_err(|_| format!("bad account number: {id}"))
            .and_then(|id| db::open(&db_path).and_then(|mut c| sync::remove_account(&mut c, id)));
        match r {
            Ok(()) => println!("account {id} removed (token removed from the password store; QSO links stay — they come back when this account is added again)"),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(call) = arg_value(&args, "--lookup") {
        // contacted-station data via Wavelog (no cache — always from the network; the result is cached): JSON for the window
        let r = db::open(&db_path).and_then(|c| {
            let acc = lookup::lookup_account(&c)?.ok_or("no account has the lookup:read scope — a new token with that scope is needed")?;
            let call = call.trim().to_uppercase();
            // --cache-days N: cache first (like the window); without — always from the network
            if let Some(days) = arg_value(&args, "--cache-days").and_then(|d| d.parse::<i64>().ok()) {
                if let Some((d, at)) = lookup::cached(&c, &call, days)? {
                    println!("{}", serde_json::to_string_pretty(&lookup::for_ui(&d, &at, true, &acc.name)).unwrap_or_default());
                    return Ok(());
                }
            }
            let data = lookup::fetch(&acc, &call)?;
            if args.iter().any(|a| a == "--raw") {
                println!("{}", serde_json::to_string_pretty(&data).unwrap_or_default());
            }
            let at = lookup::store(&c, &call, &data)?;
            println!("{}", serde_json::to_string_pretty(&lookup::for_ui(&data, &at, false, &acc.name)).unwrap_or_default());
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(id) = arg_value(&args, "--account-stations") {
        // the account's station choice: --set 1,6 (explicit) | --set default (default rule); prints stations (JSON, one line each)
        let r = db::open(&db_path).and_then(|c| {
            let id: i64 = id.parse().map_err(|_| format!("bad account number: {id}"))?;
            if let Some(v) = arg_value(&args, "--set") {
                let list = if v == "default" {
                    None
                } else {
                    Some(v.split(',').map(|x| x.trim().parse::<i64>().map_err(|_| format!("bad station number: {x}"))).collect::<Result<Vec<_>, _>>()?)
                };
                sync::set_stations(&c, id, list.as_deref())?;
            }
            let acc = sync::list_accounts(&c)?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("no account {id}"))?;
            let token = acc.token()?;
            let r = wavelog::Client::new(&acc.base_url, &token).request("GET", "station", None)?;
            if !r.ok() {
                return Err(format!("station list: {}", r.error_text()));
            }
            for st in sync::station_choices(&c, &acc, r.body["data"].as_array().map(Vec::as_slice).unwrap_or(&[]))? {
                println!("{st}");
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--sync") {
        let dry = args.iter().any(|a| a == "--dry-run");
        let r = db::open(&db_path).and_then(|mut c| {
            let ids: Vec<i64> = match arg_value(&args, "--account") {
                Some(x) => vec![x.parse::<i64>().map_err(|_| format!("bad account number: {x}"))?],
                None => sync::list_accounts(&c)?.iter().map(|a| a.id).collect(),
            };
            if ids.is_empty() {
                return Err("no accounts — first --add-account".into());
            }
            let json = args.iter().any(|a| a == "--json");
            for id in ids {
                let rep = if args.iter().any(|a| a == "--push") { sync::push(&mut c, id, &|_, _, _| {})? } else { sync::sync(&mut c, id, dry, &|_, _, _| {})? };
                if let Some(path) = arg_value(&args, "--diffs") {
                    // differences when linking, one JSON line per QSO: {"qso", "source", "wavelog_id", "diffs": {field: [here, Wavelog]}}
                    let lines: Vec<String> = rep.link_diff_all.iter().map(|v| v.to_string()).collect();
                    std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| format!("writing {path}: {e}"))?;
                    eprintln!("differences when linking: {} QSOs → {path}", lines.len());
                }
                if json {
                    println!("{}", serde_json::json!({"account": id, "report": rep}));
                } else {
                    println!("=== account {id}");
                    rep.print(dry);
                }
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--backup") {
        match db::open(&db_path).and_then(|c| backups::make(&c, &db_path, backups::MANUAL)) {
            Ok(k) => {
                println!("backup: {} ({} B)", k.path, k.size);
                for n in backups::prune(&db_path) {
                    println!("removed old backup: {n}");
                }
            }
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(src) = arg_value(&args, "--unpack") {
        // restore: unpack a backup into a new file (does not overwrite an existing one)
        let out = args.iter().position(|a| a == "--unpack").and_then(|i| args.get(i + 2)).cloned().unwrap_or_default();
        match backups::unpack(std::path::Path::new(&src), std::path::Path::new(&out)) {
            Ok(()) => println!("unpacked: {out}"),
            Err(e) => {
                eprintln!("error: {e} (usage: --unpack <backup.sqlite.gz> <new file>)");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--backups") {
        println!("directory: {}", backups::dir(&db_path).display());
        for k in backups::list(&db_path) {
            println!("{}  {:>10} B  {}", k.created, k.size, k.name);
        }
        return;
    }
    if args.iter().any(|a| a == "--catalogs") {
        // reference catalogues without a window (tests, diagnostics): download all (--catalogs [--force]) into the database
        // directory; mock addresses: LOG4WAVE_CATALOG_PGA / _POTA / _WWFF / …; then state and names with --names PROG:REF,…
        let dir = db_path.parent().map(|d| d.to_path_buf()).unwrap_or_default();
        let days = if args.iter().any(|a| a == "--force") { 0 } else { catalogs::REFRESH_DAYS };
        for (p, r) in catalogs::refresh_if_old(&dir, days) {
            println!("{}", serde_json::json!({"prog": p, "n": r.as_ref().ok().cloned().flatten(), "error": r.err()}));
        }
        let info = catalogs::info(&dir);
        println!("{}", serde_json::json!({"info": info.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), serde_json::json!({"n": v["n"], "date": v["date"]}))).collect::<serde_json::Map<_, _>>())}));
        if let Some(list) = arg_value(&args, "--names") {
            let refs: Vec<(String, String)> = list.split(',').filter_map(|x| x.split_once(':').map(|(a, b)| (a.to_string(), b.to_string()))).collect();
            println!("{}", serde_json::json!({"names": catalogs::names(&dir, &refs)}));
        }
        return;
    }
    if let Some(list) = arg_value(&args, "--spots") {
        // spots from the programmes' services without a window (tests, diagnostics): --spots pota,wwff,llota [--seconds N];
        // JSON events; mock addresses: LOG4WAVE_SPOTS_POTA / _WWFF / _LLOTA
        let on = |k: &str| list.split(',').any(|x| x.trim().eq_ignore_ascii_case(k));
        let tx = spotsrc::start(Arc::new(|v| println!("{}", serde_json::json!({"event": "dxc", "data": v}))));
        let _ = tx.send(spotsrc::SrcCfg { pota: on("pota"), wwff: on("wwff"), llota: on("llota") });
        std::thread::sleep(std::time::Duration::from_secs(arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(5)));
        return;
    }
    if let Some(addr) = arg_value(&args, "--cat") {
        // CAT without a window (tests, diagnostics): --cat host:port [--sweep from,step,count,every_ms] [--tune-ms N] [--set-clock [--clock-mode local|utc]] [--set-power W] [--reconnect-ms N] [--seconds N]; JSON events.
        // --sweep imitates turning the knob: count frequency changes every every_ms (NEVER on a real radio without consent)
        let (host, port) = addr.rsplit_once(':').map(|(h, p)| (h.to_string(), p.parse().unwrap_or(4532))).unwrap_or((addr.clone(), 4532));
        let c = cat::start_with(Arc::new(|v| println!("{}", serde_json::json!({"event": "cat", "data": v}))));
        let tune_ms = arg_value(&args, "--tune-ms").and_then(|v| v.parse().ok()).unwrap_or(500);
        let set_clock = args.iter().any(|a| a == "--set-clock");
        let clock_mode = arg_value(&args, "--clock-mode").unwrap_or_else(|| "local".into());
        let ptt_max_s = arg_value(&args, "--ptt-max-s").and_then(|v| v.parse().ok()).unwrap_or(120);
        // --rig MODEL[:PORT[:BAUD]] — own rigctld ("usb" source), e.g. --rig 1 (Hamlib dummy), --rig 1042:/dev/ttyUSB0:38400
        let rig = arg_value(&args, "--rig");
        let (source, model, serial, baud) = match &rig {
            Some(r) => {
                let mut it = r.splitn(3, ':');
                let m = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                ("usb".to_string(), m, it.next().unwrap_or("").to_string(), it.next().and_then(|x| x.parse().ok()).unwrap_or(0))
            }
            None => ("rigctld".to_string(), 0, String::new(), 0),
        };
        let _ = c.tx.send(cat::Cmd::Config(cat::CatCfg { enabled: true, host, port, poll_ms: 500, tune_ms, set_clock, clock_mode, ptt_max_s, source, model, serial, baud }));
        std::thread::sleep(std::time::Duration::from_millis(800));
        // radio power: 0/1 (only a mock / a deliberate test)
        if let Some(on) = arg_value(&args, "--powerstat").and_then(|v| v.parse::<u8>().ok()) {
            let _ = c.tx.send(cat::Cmd::SetPowerstat(on != 0));
        }
        // transmit for N ms (0 — only switch on; the --ptt-max-s limit switches it off); only a mock / a deliberate test
        if let Some(ms) = arg_value(&args, "--ptt-ms").and_then(|v| v.parse::<u64>().ok()) {
            let _ = c.tx.send(cat::Cmd::SetPtt(true));
            if ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(ms));
                let _ = c.tx.send(cat::Cmd::SetPtt(false));
            }
        }
        if let Some(w) = arg_value(&args, "--set-power").and_then(|v| v.parse::<f64>().ok()) {
            let _ = c.tx.send(cat::Cmd::SetPower(w));
        }
        // "Reconnect to the radio" (radio bar menu) after N ms — the same settings, a new connection
        if let Some(ms) = arg_value(&args, "--reconnect-ms").and_then(|v| v.parse::<u64>().ok()) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            let _ = c.tx.send(cat::Cmd::Reconnect);
        }
        if let Some(sw) = arg_value(&args, "--sweep") {
            let v: Vec<u64> = sw.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if let [from, step, n, every] = v[..] {
                for i in 0..n {
                    let _ = c.tx.send(cat::Cmd::SetFreq(from + i * step));
                    std::thread::sleep(std::time::Duration::from_millis(every));
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(3)));
        rigctld::stop();
        return;
    }
    if let Some(addr) = arg_value(&args, "--dxc") {
        // DX Cluster without a window (tests, diagnostics): --dxc host:port --call CALL [--cmd "sh/dx 10"] [--seconds N]; JSON events
        let (host, port) = addr.rsplit_once(':').map(|(h, p)| (h.to_string(), p.parse().unwrap_or(7300))).unwrap_or((addr.clone(), 7300));
        let cmds: Vec<String> = arg_value(&args, "--cmd").map(|c| c.split(';').map(String::from).collect()).unwrap_or_default();
        let tx = dxcluster::start(Arc::new(|v| println!("{}", serde_json::json!({"event": "dxc", "data": v}))));
        let _ = tx.send(dxcluster::Msg::Config(dxcluster::DxcCfg { enabled: true, host, port, call: arg_value(&args, "--call").unwrap_or_default(), commands: cmds }));
        // --send "DX 14025.0 TE5TXX test" — a line after 3 s (spot sending tests; NEVER to a real cluster)
        if let Some(line) = arg_value(&args, "--send") {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = tx.send(dxcluster::Msg::Send(line));
        }
        std::thread::sleep(std::time::Duration::from_secs(arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(10)));
        return;
    }
    if let Some(uuids) = arg_value(&args, "--udp-send") {
        // send saved QSOs (tests): --udp-send <uuid,…> --to <host:port,…> [--udp-format adif|wsjtx] [--ascii]
        let r = db::open(&db_path).and_then(|c| {
            let fmt = arg_value(&args, "--udp-format").unwrap_or_else(|| "adif".into());
            let ascii = args.iter().any(|a| a == "--ascii");
            let ts: Vec<udp_out::Target> = arg_value(&args, "--to").unwrap_or_default().split(',').filter_map(|o| {
                let (h, p) = o.rsplit_once(':')?;
                Some(udp_out::Target { name: o.into(), host: h.into(), port: p.parse().ok()?, format: fmt.clone(), enabled: true, profiles: vec![], ascii, from_udp: false })
            }).collect();
            if ts.is_empty() {
                return Err("no target: --to host:port".into());
            }
            for u in uuids.split(',') {
                println!("{}", serde_json::json!({"uuid": u, "sent": udp_out::send(&c, u, &ts, false)?}));
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(specs) = arg_value(&args, "--udp-listen") {
        // WSJT-X listener without a window (tests, diagnostics): events as JSON lines on standard output
        let secs: u64 = arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(30);
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let emit: wsjtx::Emit = Arc::new(|kind: &str, v: serde_json::Value| {
            println!("{}", serde_json::json!({"event": kind, "data": v}));
        });
        // --udp-out host:port[,…] [--udp-format adif|wsjtx] [--udp-from-udp]: send targets (tests); without --udp-from-udp QSOs
        // from WSJT-X are NOT forwarded (like the default target in the window)
        if let Some(outs) = arg_value(&args, "--udp-out") {
            let fmt = arg_value(&args, "--udp-format").unwrap_or_else(|| "adif".into());
            let from_udp = args.iter().any(|a| a == "--udp-from-udp");
            udp_out::set_targets(outs.split(',').filter_map(|o| {
                let (h, p) = o.rsplit_once(':')?;
                Some(udp_out::Target { name: o.into(), host: h.into(), port: p.parse().ok()?, format: fmt.clone(), enabled: true, profiles: vec![], ascii: false, from_udp })
            }).collect());
        }
        let mut hs = Vec::new();
        for spec in specs.split(',') {
            let (e, p, s, g) = (emit.clone(), db_path.clone(), spec.to_string(), generation.clone());
            hs.push(std::thread::spawn(move || wsjtx::listen(e, p, s, g, 1)));
        }
        std::thread::sleep(std::time::Duration::from_secs(secs));
        generation.store(2, std::sync::atomic::Ordering::SeqCst);
        for h in hs {
            let _ = h.join();
        }
        return;
    }
    if args.iter().any(|a| a == "--pending") {
        match db::open(&db_path).and_then(|c| sync::list_pending(&c)) {
            Ok(v) => println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default()),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(action) = arg_value(&args, "--resolve") {
        let uuids: Vec<String> = args
            .iter()
            .position(|a| a == "--resolve")
            .and_then(|i| args.get(i + 2))
            .map(|x| x.split(',').map(String::from).collect())
            .unwrap_or_default();
        match db::open(&db_path).and_then(|mut c| sync::resolve(&mut c, &uuids, &action)) {
            Ok(n) => println!("decision \"{action}\": {n} QSOs"),
            Err(e) => {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--stats") {
        if let Err(e) = db::open(&db_path).and_then(|c| print_stats(&c)) {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
        return;
    }

    // the window waits up to 60 s for the database lock: sync holds it for the whole reconciliation (seconds with a large
    // log), and saving a QSO should then be delayed, not fail (save commands are async — the window does not freeze)
    // here only the connection; check, backup and schema change only once the window is open (setup → startup thread), so
    // the window does not freeze silently — the status bar shows the stage (`startup_status`)
    let conn = match db::connect(&db_path).and_then(|c| c.busy_timeout(std::time::Duration::from_secs(60)).map(|_| c).map_err(|e| e.to_string())) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    log_to_file(&db_path);
    // own rigctld (CAT source "usb"): PID file next to the database; one left over after a crash of the previous run is closed.
    // Only in window mode — command-line runs (tests, --cat) do not touch the running program's rigctld.
    if let Some(dir) = db_path.parent() {
        rigctld::init(dir.to_path_buf());
    }
    // also to the log file (in window mode stderr goes to the file only from here on)
    if let Ok(Some(m)) = &moved {
        eprintln!("{m}");
    }
    if let Some(m) = &renamed {
        eprintln!("{m}");
    }
    let bk_path = db_path.clone();
    let start = Arc::new(Mutex::new(serde_json::json!({ "stage": "connect" })));
    let start_bg = start.clone();
    let win_file = window::path(&db_path);
    let win_file_save = win_file.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            db: Mutex::new(conn),
            db_path: db_path.clone(),
            sync_running: Arc::new(AtomicBool::new(false)),
            push_again: Arc::new(AtomicBool::new(false)),
            start,
        })
        .setup(move |app| {
            use tauri::Manager;
            // window size and position from the previous run (window.rs) — before anything else
            if let Some(w) = app.get_webview_window("main") {
                window::restore(&w.as_ref().window(), &win_file);
            }
            // database startup in the background: the thread takes the window connection's lock BEFORE setup returns (channel) —
            // window commands wait for it and get a database already checked and in the new schema; stage to `startup_status`
            let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
            let (h, p, st) = (app.handle().clone(), bk_path.clone(), start_bg.clone());
            std::thread::spawn(move || {
                let state = h.state::<AppState>();
                let mut conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = ready_tx.send(());
                let t0 = std::time::Instant::now();
                let set = |v: serde_json::Value| *st.lock().unwrap_or_else(|e| e.into_inner()) = v;
                match db::prepare(&conn, &p, &|prep| {
                    eprintln!("database startup: {prep:?}");
                    set(serde_json::to_value(&prep).unwrap_or_default());
                }) {
                    Ok(()) => {
                        let ms = t0.elapsed().as_millis();
                        if ms > 1000 {
                            eprintln!("database startup: ready after {ms} ms");
                        }
                        set(serde_json::json!({ "stage": "ready" }));
                    }
                    Err(e) => {
                        // damaged or unavailable database: the window shows the error; the file connection is replaced by an
                        // empty in-memory one — no command will write to a database that was not checked
                        eprintln!("error: {e}");
                        if let Ok(m) = rusqlite::Connection::open_in_memory() {
                            *conn = m;
                        }
                        set(serde_json::json!({ "stage": "error", "error": e }));
                        return;
                    }
                }
                drop(conn);
                daily_backup(&h, &p);
            });
            let _ = ready_rx.recv();
            let c = cat::start(app.handle().clone());
            app.manage(CatState(Mutex::new(c.tx)));
            app.manage(KnobState(Mutex::new(knob::start(app.handle().clone()))));
            let h = app.handle().clone();
            app.manage(DxcState(Mutex::new(dxcluster::start(Arc::new(move |v| { let _ = h.emit("dxc", v); })))));
            let h = app.handle().clone();
            app.manage(SpotSrcState(Mutex::new(spotsrc::start(Arc::new(move |v| { let _ = h.emit("dxc", v); })))));
            // reference catalogues (PGA, POTA, WWFF) — once every 30 days in the background, a while after startup (window and database first)
            if let Some(dir) = bk_path.parent().map(|d| d.to_path_buf()) {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    catalogs_refresh(&h, &dir, catalogs::REFRESH_DAYS);
                });
            }
            app.manage(UdpState(Mutex::new(wsjtx::start(app.handle().clone(), bk_path.clone()))));
            Ok(())
        })
        .on_window_event(move |w, ev| {
            if let tauri::WindowEvent::CloseRequested { .. } = ev {
                window::save(w, &win_file_save);
            }
        })
        .invoke_handler(tauri::generate_handler![
            adif_fields,
            adif_export,
            adif_export_split,
            adif_import_pick,
            adif_import,
            update_check,
            add_location,
            startup_status,
            rename_account,
            replace_token,
            app_info,
            ref_catalogs,
            ref_names,
            ref_catalogs_refresh,
            spot_sources,
            open_data_dir,
            cat_models,
            cat_ports,
            udp_out_auto,
            map_tile,
            cached_grids,
            knob_config,
            delete_location,
            open_url,
            update_location,
            move_qsos,
            list_qsos, stats, js_log, add_qso, update_qso, delete_qsos, system_locale, list_locations, list_accounts, set_ui_zoom,
            list_fonts, sync_start, sync_running, list_pending, resolve, add_account, remove_account, backup_list, backup_now,
            set_ui_lang, cat_config, cat_set_freq, cat_set_mode, cat_set_power, cat_set_ptt, cat_set_powerstat,
            cat_reconnect, udp_config, set_account_operator, account_stations, set_account_stations, lookup_call, lookup_photo, udp_out_config, udp_resend, dxc_config, dxc_send, cty_table
        ])
        .build(tauri::generate_context!())
        .expect("error while running the application")
        .run(|_app, ev| {
            // the USB knob goes back to input-remapper (mouse wheel) when the logger is gone
            if let tauri::RunEvent::Exit = ev {
                // closing while transmitting — `T 0` (the CAT thread sends it with priority; a moment to send it)
                use tauri::Manager;
                if let Some(st) = _app.try_state::<CatState>() {
                    if let Ok(tx) = st.0.lock() {
                        let _ = tx.send(cat::Cmd::SetPtt(false));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
                knob::release();
                rigctld::stop();   // own rigctld (CAT source "usb") — COM port free for other programs
            }
        });
}

#[cfg(test)]
mod log_tests {
    #[test]
    fn log_rotates_above_limit() {
        let dir = std::env::temp_dir().join(format!("log4wave-log-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("log4wave.log");
        std::fs::write(&f, vec![b'x'; 1000]).unwrap();
        assert_eq!(super::rotate_log(&f), None, "small — stays");
        std::fs::write(&f, vec![b'y'; (super::LOG_MAX + 1) as usize]).unwrap();
        std::fs::write(dir.join("log4wave.1.log"), b"old copy").unwrap();
        assert_eq!(super::rotate_log(&f), Some(super::LOG_MAX + 1));
        assert!(!f.exists(), "current one moved");
        assert_eq!(std::fs::metadata(dir.join("log4wave.1.log")).unwrap().len(), super::LOG_MAX + 1, "previous copy replaced");
        std::fs::remove_file(dir.join("log4wave.1.log")).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
