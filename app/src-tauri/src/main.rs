//! Logger — prototyp, krok 1: baza SQLite, import z QLoga, interfejs z makiety.
//!
//! Tryb wiersza poleceń (bez okna — do importu i sprawdzania):
//!   logger --import-qlog <qlog.db> [--db <log.sqlite>]
//!   logger --stats [--db <log.sqlite>]
//!   logger --add-account <adres Waveloga> [--name <nazwa>] [--operator <znak>] [--db …]   (token wl2_… ze standardowego
//!     wejścia; --operator dla tokenu klubowego — znak osoby, która loguje; pierwszy token klubu wymaga też --club)
//!   logger --replace-token <id konta> [--db …]   (nowy token ze standardowego wejścia; ten sam użytkownik Waveloga)
//!   logger --accounts | --remove-account <id> | --rename-account <id> --name <nazwa>
//!   logger --sync [--account <id>] [--dry-run] [--json] [--diffs <plik.jsonl>] [--db …]
//!   logger --dxc <host:port> --call <znak> [--cmd "sh/dx 10;set/nobeep"] [--seconds N]   (DX Cluster bez okna, JSON)
//!   logger --lookup <znak> [--raw] [--cache-days N] [--db …]   (dane o korespondencie przez Wavelog; --raw — cała odpowiedź serwera)
//!   logger --account-stations <id> [--set <id,id…>|default]   (stacje Waveloga konta: wybrane, domyślne, lokalizacja)
//!   logger --sync --push [--account <id>] [--json]     (sama wysyłka czekających, jak po zapisie w oknie)
//!   logger --backup | --backups [--db …]                                (kopia bazy teraz / lista kopii)
//!   logger --unpack <kopia.sqlite.gz> <nowy plik>                         (rozpakowanie kopii — odtwarzanie)
//!   logger --udp-listen <adres:port>[,<adres:port>…] [--seconds N] [--db …]   (nasłuch WSJT-X bez okna; zdarzenia JSON)
//!   logger --pending [--db …]                                          (łączności do decyzji, JSON)
//!   logger --resolve <decyzja> <uuid>[,<uuid>…] [--db …]                (decyzje jak w oknie: sync::resolve)
//! Bez tych opcji: okno aplikacji.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adif;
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
    /// synchronizacja działa we własnym wątku z własnym połączeniem do tego samego pliku (WAL)
    db_path: PathBuf,
    sync_running: Arc<AtomicBool>,
    /// prośba o samą wysyłkę w trakcie innego przebiegu — wątek wykona ją po zakończeniu bieżącego
    push_again: Arc<AtomicBool>,
    /// etap startu bazy (`startup_status`)
    start: Arc<Mutex<serde_json::Value>>,
}

#[tauri::command]
async fn list_qsos(state: tauri::State<'_, AppState>, limit: Option<i64>) -> Result<Vec<serde_json::Value>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let r = db::list_qsos(&conn, limit.unwrap_or(5000));
    eprintln!("list_qsos(limit={limit:?}) -> {}", match &r { Ok(v) => format!("{} łączności", v.len()), Err(e) => format!("błąd: {e}") });
    r
}

/// Strona znaku w przeglądarce systemu (menu logu: QRZ.com, HamQTH — 24.11). Tylko https:// bez spacji i cudzysłowów.
/// Wersja do okna i dziennika: „0.1.0 · 5758a5e · 2026-12-01” (build.rs; „+” — budowane ze zmianami poza commitem).
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " · ", env!("LOG4WAVE_COMMIT"), " · ", env!("LOG4WAVE_BUILT"));

#[tauri::command]
fn app_info(state: tauri::State<'_, AppState>) -> serde_json::Value {
    let dir = state.db_path.parent().map(|d| d.display().to_string()).unwrap_or_default();
    serde_json::json!({"version": VERSION, "data_dir": dir, "log": state.db_path.with_file_name(db::LOG_FILE).display().to_string()})
}

/// Najnowsze wydanie na GitHubie (updates.rs) — okno pyta przy starcie i raz na dobę; tylko informacja w pasku stanu.
#[tauri::command]
async fn update_check() -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(updates::check).await.map_err(|e| e.to_string())?
}

/// Katalog danych (baza, kopie, dziennik log4wave.log) w menedżerze plików — do zgłaszania uwag (1.12, SP8X).
#[tauri::command]
fn open_data_dir(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let dir = state.db_path.parent().ok_or("brak katalogu danych")?.to_path_buf();
    #[cfg(windows)]
    let r = std::process::Command::new("explorer").arg(&dir).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&dir).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&dir).spawn();
    r.map(|_| ()).map_err(|e| format!("otwieranie {}: {e}", dir.display()))
}

#[tauri::command]
fn open_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c == '"' || c == '\'' || c.is_control()) {
        return Err(format!("nie otwieram adresu: {url}"));
    }
    // przeglądarka systemu: Windows — FileProtocolHandler (bez cmd i jego znaków specjalnych), macOS — open, reszta — xdg-open
    #[cfg(windows)]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(not(any(windows, target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&url).spawn();
    r.map_err(|e| format!("otwieranie strony: {e}"))?;
    Ok(())
}

/// Komunikaty ze strony (etapy ładowania, błędy JavaScriptu) do logu programu.
#[tauri::command]
fn js_log(msg: String) {
    eprintln!("[strona] {msg}");
}

// Zapisy z okna jako polecenia async: nie blokują głównego wątku (rysowania), gdy czekają na blokadę bazy
// trzymaną przez synchronizację (uzgadnianie w transakcji IMMEDIATE; busy_timeout).
#[tauri::command]
async fn add_qso(app: tauri::AppHandle, state: tauri::State<'_, AppState>, q: db::QsoIn) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let uuid = db::add_qso(&conn, &q)?;
    // nowa łączność → cele UDP (RadioDyplom Bridge, HamConnect…); błąd wysyłki nie cofa zapisu; wstrzymane przełącznikiem — nic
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

/// Przełącznik „UDP” w górnym pasku — wstrzymanie i wznowienie wysyłki nowych łączności.
#[tauri::command]
fn udp_out_auto(on: bool) {
    if udp_out::auto() != on {
        eprintln!("UDP: wysyłka nowych łączności {}", if on { "wznowiona" } else { "wstrzymana" });
    }
    udp_out::set_auto(on);
}

/// Cele wysyłki UDP (z ustawień okna).
#[tauri::command]
fn udp_out_config(targets: Vec<udp_out::Target>) {
    udp_out::set_targets(targets);
}

/// „Wyślij ponownie przez UDP” dla zaznaczonych łączności: liczba wysłanych i błędy.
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

/// Synchronizacja z Wavelogiem w tle: kont po kolei, zdarzenia „sync” do okna:
///   {type: "start", accounts, dry_run} · {type: "progress", account, stage, n, total}
///   {type: "report", account, name, report} · {type: "error", account, name, message} · {type: "done", dry_run}
#[tauri::command]
fn sync_start(app: tauri::AppHandle, state: tauri::State<AppState>, accounts: Option<Vec<i64>>, dry_run: bool, push_only: Option<bool>) -> Result<String, String> {
    let push_only = push_only.unwrap_or(false);
    if state.sync_running.swap(true, Ordering::SeqCst) {
        if push_only {
            // trwa inny przebieg: sama wysyłka zaraz po nim (zapis z okna w trakcie pełnej synchronizacji nie czeka do jutra)
            state.push_again.store(true, Ordering::SeqCst);
            return Ok("queued".into());
        }
        return Err("sync.busy".into());
    }
    let running = state.sync_running.clone();
    let push_again = state.push_again.clone();
    let path = state.db_path.clone();
    std::thread::spawn(move || {
        struct Reset(Arc<AtomicBool>); // także po panice — inaczej przycisk zostałby zablokowany na zawsze
        impl Drop for Reset {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _reset = Reset(running);
        let emit = |v: serde_json::Value| {
            let _ = app.emit("sync", v);
        };
        // awaria wątku (panic) też kończy się „error” + „done” — inaczej okno czekałoby bez końca (20.11: licznik
        // w oknie postępu kręcił się 450 s, a wątku już nie było)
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
            // postęp najwyżej co 150 ms (wysyłka tysięcy łączności nie zaleje okna zdarzeniami)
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
        // zapis w oknie w trakcie przebiegu poprosił o wysyłkę — jeszcze jeden przebieg (sama wysyłka)
        if push_again.swap(false, Ordering::SeqCst) && !dry_run {
            push_only = true;
            continue;
        }
        break;
        }
        });
        if let Err(p) = std::panic::catch_unwind(body) {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            eprintln!("synchronizacja przerwana — błąd programu: {msg}");
            emit(serde_json::json!({"type": "error", "account": null, "message": format!("błąd programu: {msg}"), "mode": cur_mode.get()}));
            emit(serde_json::json!({"type": "done", "dry_run": dry_run, "mode": cur_mode.get()}));
        }
    });
    Ok("started".into())
}

/// Dziennik bez końca rósłby latami (1.12.2026, przed SP8X — rigctld też pisze do dziennika): przy starcie, gdy większy niż
/// LOG_MAX, przechodzi do `log4wave.1.log` (poprzednia taka kopia zastąpiona) i zaczyna się nowy — zostaje najwyżej ~2 × LOG_MAX.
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

/// Tryb okna: komunikaty programu (stderr, także panic) dopisywane do `log4wave.log` obok bazy — program uruchomiony
/// z menu albo z zamkniętego terminala inaczej nie zostawia śladu (20.11: nie dało się ustalić, czemu synchronizacja
/// stanęła). `LOGGER_LOG=terminal` zostawia stderr w terminalu.
#[cfg(unix)]
fn log_to_file(db_path: &std::path::Path) {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    if std::env::var("LOGGER_LOG").as_deref() == Ok("terminal") {
        return;
    }
    let path = db_path.with_file_name(db::LOG_FILE);
    let rotated = rotate_log(&path);
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(f, "\n=== {} Log4Wave {} — baza {}", db::now_iso(), VERSION, db_path.display());
    if let Some(n) = rotated {
        let _ = writeln!(f, "(poprzedni dziennik, {} MB, przeniesiony do {})", n / 1_048_576, path.with_extension("1.log").display());
    }
    // SAFETY: dup2 na otwartym deskryptorze pliku; stderr (2) zostaje zastąpiony, plik żyje do końca procesu
    unsafe {
        libc::dup2(f.as_raw_fd(), 2);
    }
    std::mem::forget(f);
}
/// Windows: program okienkowy nie ma konsoli — stderr na plik `log4wave.log` przez SetStdHandle (std czyta uchwyt przy
/// każdym zapisie). Panic i eprintln! trafiają do pliku jak na Linuksie.
#[cfg(windows)]
fn log_to_file(db_path: &std::path::Path) {
    use std::io::Write;
    use std::os::windows::io::AsRawHandle;
    if std::env::var("LOGGER_LOG").as_deref() == Ok("terminal") {
        return;
    }
    let path = db_path.with_file_name(db::LOG_FILE);
    let rotated = rotate_log(&path);
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    let _ = writeln!(f, "\n=== {} Log4Wave {} — baza {}", db::now_iso(), VERSION, db_path.display());
    if let Some(n) = rotated {
        let _ = writeln!(f, "(poprzedni dziennik, {} MB, przeniesiony do {})", n / 1_048_576, path.with_extension("1.log").display());
    }
    // SAFETY: uchwyt otwartego pliku; plik żyje do końca procesu (forget)
    unsafe {
        windows_sys::Win32::System::Console::SetStdHandle(windows_sys::Win32::System::Console::STD_ERROR_HANDLE, f.as_raw_handle() as _);
    }
    std::mem::forget(f);
}
#[cfg(not(any(unix, windows)))]
fn log_to_file(_db_path: &std::path::Path) {}

/// CAT (rigctld) — kanał do wątku CAT (cat.rs); konfiguracja i strojenie z okna.
/// Kopia dzienna (wątek startu, po przygotowaniu bazy — okno nie czeka): gdy najnowsza starsza niż 20 h; potem porządki
/// według zasad (backups.rs); zdarzenie „backup” — pasek stanu pokaże nową datę.
fn daily_backup(h: &tauri::AppHandle, p: &std::path::Path) {
    match db::open(p).and_then(|c| backups::if_due(&c, p, 20)) {
        Ok(Some(k)) => {
            eprintln!("kopia dzienna: {} ({} B)", k.path, k.size);
            for n in backups::prune(p) {
                eprintln!("usunięta stara kopia: {n}");
            }
            let _ = h.emit("backup", &k);
        }
        Ok(None) => {}
        Err(e) => eprintln!("kopia dzienna NIE powiodła się: {e}"),
    }
}

/// Etap startu bazy dla okna: connect → check → backup → migrate → ready | error (z opisem).
#[tauri::command]
fn startup_status(state: tauri::State<'_, AppState>) -> serde_json::Value {
    state.start.lock().map(|v| v.clone()).unwrap_or_default()
}

struct CatState(Mutex<std::sync::mpsc::Sender<cat::Cmd>>);
struct KnobState(Mutex<std::sync::mpsc::Sender<knob::KnobCfg>>);

/// Pokrętło USB (25.11): włączone / ścieżka urządzenia / urządzenie w input-remapperze.
#[tauri::command]
fn knob_config(state: tauri::State<KnobState>, cfg: knob::KnobCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cfg).map_err(|e| e.to_string())
}
struct DxcState(Mutex<std::sync::mpsc::Sender<dxcluster::Msg>>);
/// Spoty z serwisów programów (POTA, WWFF, LLOTA) — spotsrc.rs.
struct SpotSrcState(Mutex<std::sync::mpsc::Sender<spotsrc::SrcCfg>>);

/// Katalogi referencji PGA / POTA / WWFF (catalogs.rs): stan (ile, z kiedy), lista gmin PGA, prefiksy POTA.
#[tauri::command]
async fn ref_catalogs(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    Ok(catalogs::info(state.db_path.parent().ok_or("brak katalogu danych")?))
}

/// Nazwy referencji z katalogów: [[program, referencja]] → {"PROG REF": [nazwa, aktywna, dodatek] | null}.
#[tauri::command]
async fn ref_names(state: tauri::State<'_, AppState>, refs: Vec<(String, String)>) -> Result<serde_json::Value, String> {
    Ok(catalogs::names(state.db_path.parent().ok_or("brak katalogu danych")?, &refs))
}

/// „Odśwież teraz” w ustawieniach: wszystkie katalogi w tle, wynik zdarzeniem „katalogi”.
#[tauri::command]
fn ref_catalogs_refresh(app: tauri::AppHandle, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let dir = state.db_path.parent().ok_or("brak katalogu danych")?.to_path_buf();
    std::thread::spawn(move || katalogi_refresh(&app, &dir, 0));
    Ok(())
}

fn katalogi_refresh(app: &tauri::AppHandle, dir: &std::path::Path, days: u64) {
    let res: Vec<serde_json::Value> = catalogs::refresh_if_old(dir, days)
        .into_iter()
        .map(|(p, r)| {
            match &r {
                Ok(Some(n)) => eprintln!("katalog {p}: pobrany, {n} pozycji"),
                Err(e) => eprintln!("katalog {e}"),
                Ok(None) => {}
            }
            serde_json::json!({"prog": p, "n": r.as_ref().ok().cloned().flatten(), "error": r.err()})
        })
        .collect();
    let _ = app.emit("katalogi", serde_json::json!({"results": res, "info": catalogs::info(dir)}));
}

/// Spoty z serwisów programów (POTA, WWFF, LLOTA): które włączone (ustawienia DX Cluster, menu listy spotów).
#[tauri::command]
fn spot_sources(state: tauri::State<SpotSrcState>, cfg: spotsrc::SrcCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cfg).map_err(|e| e.to_string())
}

/// DX Cluster: serwer, znak, polecenia po zalogowaniu (z ustawień okna); zdarzenia „dxc”.
#[tauri::command]
fn dxc_config(state: tauri::State<DxcState>, cfg: dxcluster::DxcCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(dxcluster::Msg::Config(cfg)).map_err(|e| e.to_string())
}

/// Tabela krajów DXCC (cty.csv) do oznaczania spotów; nowsza z sieci, gdy ma ponad 14 dni (pobrana — w następnym odczycie).
#[tauri::command]
async fn cty_table(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    let p = state.db_path.clone();
    std::thread::spawn(move || match cty::refresh_if_old(&p, 14) {
        Ok(true) => eprintln!("cty.csv: pobrana nowsza tabela krajów"),
        Ok(false) => {}
        Err(e) => eprintln!("cty.csv: {e}"),
    });
    cty::table(&state.db_path)
}

/// Wiersz do clustra (spot „DX <kHz> <znak> <komentarz>”, polecenie); wynik zdarzeniem „dxc” (sent / send_error).
#[tauri::command]
fn dxc_send(state: tauri::State<DxcState>, line: String) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(dxcluster::Msg::Send(line)).map_err(|e| e.to_string())
}

#[tauri::command]
fn cat_config(state: tauri::State<CatState>, cfg: cat::CatCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::Config(cfg)).map_err(|e| e.to_string())
}

/// Modele radiów z Hamliba (`rigctld -l`) — lista w ustawieniach przy źródle „radio przez USB”.
#[tauri::command]
async fn cat_models() -> Result<Vec<serde_json::Value>, String> {
    rigctld::models()
}

/// Porty szeregowe z nazwami urządzeń (Windows: COMn, Linux: /dev/serial/by-id, ttyUSB, ttyACM).
#[tauri::command]
async fn cat_ports() -> Vec<serde_json::Value> {
    rigctld::ports()
}

#[tauri::command]
fn cat_set_freq(state: tauri::State<CatState>, hz: u64) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetFreq(hz)).map_err(|e| e.to_string())
}

/// Moc w watach do radia (CAT).
/// Zasilanie radia (25.11): `\set_powerstat 1/0` przez wątek CAT.
#[tauri::command]
fn cat_set_powerstat(state: tauri::State<CatState>, on: bool) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetPowerstat(on)).map_err(|e| e.to_string())
}

/// Nadawanie (25.11): `T 1` / `T 0` przez wątek CAT.
#[tauri::command]
fn cat_set_ptt(state: tauri::State<CatState>, on: bool) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetPtt(on)).map_err(|e| e.to_string())
}

#[tauri::command]
fn cat_set_power(state: tauri::State<CatState>, watts: f64) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetPower(watts)).map_err(|e| e.to_string())
}

#[tauri::command]
fn cat_set_mode(state: tauri::State<CatState>, mode: String) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cat::Cmd::SetMode(mode)).map_err(|e| e.to_string())
}

/// UDP z WSJT-X — kanał do wątku nasłuchu (wsjtx.rs).
struct UdpState(Mutex<std::sync::mpsc::Sender<wsjtx::UdpCfg>>);

#[tauri::command]
fn udp_config(state: tauri::State<UdpState>, cfg: wsjtx::UdpCfg) -> Result<(), String> {
    state.0.lock().map_err(|e| e.to_string())?.send(cfg).map_err(|e| e.to_string())
}

/// Kopie bazy do okna ustawień: katalog i lista (od najnowszej).
#[tauri::command]
async fn backup_list(state: tauri::State<'_, AppState>) -> Result<serde_json::Value, String> {
    // ścieżka bazy z „~” zamiast katalogu domowego — do paska stanu
    let db = state.db_path.display().to_string();
    let db = match dirs::home_dir().map(|h| h.display().to_string()) {
        Some(h) if db.starts_with(&h) => format!("~{}", &db[h.len()..]),
        _ => db,
    };
    Ok(serde_json::json!({"dir": backups::dir(&state.db_path).display().to_string(), "db": db, "items": backups::list(&state.db_path)}))
}

/// Kopia teraz (przycisk) — własne połączenie, okno nie czeka na blokadę.
#[tauri::command]
async fn backup_now(state: tauri::State<'_, AppState>) -> Result<backups::Kopia, String> {
    let path = state.db_path.clone();
    let conn = db::open(&path)?;
    let k = backups::make(&conn, &path, "reczna")?;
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

/// Nowe konto z okna: token sprawdzany w Wavelogu (GET /token), trafia tylko do sejfu haseł.
#[tauri::command]
async fn add_account(
    state: tauri::State<'_, AppState>, url: String, name: Option<String>, token: String, operator: Option<String>, club: Option<bool>,
) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let name = name.filter(|n| !n.trim().is_empty());
    let (a, missing, replaced) = sync::add_account(&conn, &url, name.as_deref(), &token, operator.as_deref(), club.unwrap_or(false))?;
    Ok(serde_json::json!({"account": a, "missing": missing, "replaced": replaced}))
}

/// Stacje Waveloga konta do okna wyboru (pyta Waveloga o listę stacji; baza zablokowana tylko na czas porównania).
#[tauri::command]
async fn account_stations(state: tauri::State<'_, AppState>, id: i64) -> Result<Vec<serde_json::Value>, String> {
    let acc = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        sync::list_accounts(&conn)?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("nie ma konta {id}"))?
    };
    let token = acc.token()?;
    let r = wavelog::Client::new(&acc.base_url, &token).request("GET", "station", None)?;
    if !r.ok() {
        return Err(format!("lista stacji: {}", r.error_text()));
    }
    let all: Vec<serde_json::Value> = r.body["data"].as_array().cloned().unwrap_or_default();
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::station_choices(&conn, &acc, &all)
}

/// Dane o korespondencie z Waveloga (pamięć wyników: `cache_days`, 0 — zawsze z sieci). Bez konta z `lookup:read` —
/// {"noaccount": true} (okno pokazuje wskazówkę zamiast błędu).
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

/// Zdjęcie korespondenta (`data:` URL) — pobierane przez program i trzymane w katalogu `zdjecia/` obok bazy.
#[tauri::command]
async fn lookup_photo(state: tauri::State<'_, AppState>, url: String) -> Result<String, String> {
    lookup::photo(&state.db_path, &url)
}

/// Wybór stacji konta (None — reguła domyślna).
#[tauri::command]
async fn set_account_stations(state: tauri::State<'_, AppState>, id: i64, stations: Option<Vec<i64>>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::set_stations(&conn, id, stations.as_deref())
}

/// Nazwa konta — zmiana z okna ustawień.
#[tauri::command]
async fn rename_account(state: tauri::State<'_, AppState>, id: i64, name: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::rename_account(&conn, id, &name)
}

/// Wymiana tokenu konta (karta w ustawieniach) — sync::replace_token.
#[tauri::command]
async fn replace_token(state: tauri::State<'_, AppState>, id: i64, token: String) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let (a, missing) = sync::replace_token(&conn, id, &token)?;
    Ok(serde_json::json!({"account": a, "missing": missing}))
}

/// Operator konta (token klubowy) — zmiana z okna ustawień.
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

/// Nowa lokalizacja z okna; zwraca numer i czy czeka na stację w Wavelogu (okno uruchamia wtedy wysyłkę).
#[tauri::command]
async fn add_location(state: tauri::State<'_, AppState>, loc: db::LocationIn) -> Result<serde_json::Value, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let id = db::add_location(&conn, &loc)?;
    let pending: bool = conn.query_row("SELECT wavelog_pending FROM location WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())? != 0;
    eprintln!("nowa lokalizacja {id}: {} {} „{}”{}", loc.callsign, loc.grid, loc.name, if pending { " — do założenia w Wavelogu" } else { "" });
    Ok(serde_json::json!({"id": id, "pending": pending}))
}

/// Zmiana lokalizacji z okna: nazwa, QTH, ★. Zwraca, czy zmiana czeka na wysłanie do stacji Waveloga.
#[tauri::command]
async fn update_location(state: tauri::State<'_, AppState>, id: i64, name: String, qth: String, active: bool) -> Result<bool, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let r = db::update_location(&conn, id, &name, &qth, active)?;
    eprintln!("lokalizacja {id}: „{name}”, QTH „{qth}”{}{}", if active { ", domyślna" } else { "" }, if r { " — do wysłania do Waveloga" } else { "" });
    Ok(r)
}

/// Przeniesienie łączności do innej lokalizacji (próba — klasyfikacja z odczytem Waveloga; naprawdę — zmiany). Własne
/// połączenie z bazą: odczyty i usunięcia w Wavelogu trwają, a okno w tym czasie zapisuje dalej.
#[tauri::command]
async fn move_qsos(state: tauri::State<'_, AppState>, uuids: Vec<String>, location_id: i64, dry_run: bool) -> Result<sync::MoveReport, String> {
    let path = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut c = db::open(&path)?;
        let r = sync::move_qsos(&mut c, &uuids, location_id, dry_run)?;
        if !dry_run {
            eprintln!("przeniesienie {} łączności do lokalizacji {location_id}: zrobione {}, nieruszone {}", uuids.len(), r.done, r.blocked.len());
        }
        Ok(r)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Lokatory znaków z pamięci wyszukiwań (mapa, 25.11) — bez sieci.
#[tauri::command]
async fn cached_grids(state: tauri::State<'_, AppState>, calls: Vec<String>) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    lookup::cached_grids(&conn, &calls)
}

/// Kafelek OpenStreetMap (25.11) — data: URL; pamięć na dysku obok bazy, najwyżej 2 pobrania naraz.
#[tauri::command]
async fn map_tile(state: tauri::State<'_, AppState>, z: u32, x: u32, y: u32) -> Result<String, String> {
    let p = state.db_path.clone();
    tauri::async_runtime::spawn_blocking(move || tiles::tile(&p, z, x, y)).await.map_err(|e| e.to_string())?
}

/// Usunięcie lokalizacji bez łączności (24.11).
#[tauri::command]
async fn delete_location(state: tauri::State<'_, AppState>, id: i64) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::delete_location(&conn, id)?;
    eprintln!("lokalizacja {id} usunięta");
    Ok(())
}

#[tauri::command]
async fn list_locations(state: tauri::State<'_, AppState>) -> Result<Vec<db::Location>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    db::list_locations(&conn)
}

/// Konta Waveloga do okna ustawień (bez tokenów — te są tylko w sejfie haseł).
#[tauri::command]
async fn list_accounts(state: tauri::State<'_, AppState>) -> Result<Vec<sync::Account>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    sync::list_accounts(&conn)
}

/// Rozmiar interfejsu: powiększenie całego widoku (jak Ctrl + w przeglądarce) i minimalne okno w tej samej proporcji —
/// w jednostkach strony okno ma zawsze co najmniej 1200 × 600, więc układ się nie nakłada.
#[tauri::command]
fn set_ui_zoom(window: tauri::WebviewWindow, zoom: f64) -> Result<(), String> {
    let z = zoom.clamp(0.5, 2.0);
    window.set_zoom(z).map_err(|e| format!("powiększenie: {e}"))?;
    let min = tauri::LogicalSize::new(1200.0 * z, 600.0 * z);
    window.set_min_size(Some(min)).map_err(|e| format!("minimalny rozmiar: {e}"))?;
    // okno mniejsze niż nowe minimum — powiększyć (menedżer okien egzekwuje minimum dopiero przy zmianie rozmiaru)
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let cur = window.inner_size().map_err(|e| e.to_string())?.to_logical::<f64>(scale);
    if cur.width < min.width || cur.height < min.height {
        window
            .set_size(tauri::LogicalSize::new(cur.width.max(min.width), cur.height.max(min.height)))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Czcionki z systemu (Linux: fontconfig): wszystkie rodziny i rodziny o stałej szerokości. Gdzie indziej — puste listy
/// (w ustawieniach nazwę można wpisać ręcznie).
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
    println!("łączności: {}", s.total);
    println!("od {} do {}", s.first.unwrap_or_default(), s.last.unwrap_or_default());
    for (st, n) in s.by_station {
        println!("  {st:<12} {n}");
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // wersja bez okna i bez dotykania danych (pakiety, zgłoszenia błędów — 2.12, pakiet AUR)
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("Log4Wave {VERSION}");
        return;
    }
    // nazwa programu zmieniona 26.11 (logger → Log4Wave): stary katalog danych przenoszony — tylko przy domyślnej bazie
    let moved = if arg_value(&args, "--db").is_none() { db::migrate_data_dir() } else { Ok(None) };
    let db_path = arg_value(&args, "--db").map(PathBuf::from).unwrap_or_else(db::default_path);
    match &moved {
        Ok(Some(m)) => eprintln!("{m}"),
        Ok(None) => {}
        Err(e) => eprintln!("błąd: {e}"),
    }

    if let Some(src) = arg_value(&args, "--import-qlog") {
        let result = db::open(&db_path).and_then(|mut conn| {
            let r = import_qlog::import(&PathBuf::from(&src), &mut conn)?;
            println!("baza: {}", db_path.display());
            println!(
                "przeczytane: {}, dodane: {}, już były: {}, bez poprawnego czasu: {}, znaki oczyszczone z białych znaków: {}",
                r.read, r.inserted, r.already, r.bad_time, r.trimmed_calls
            );
            let n = db::seed_locations(&conn)?;
            println!("nowe lokalizacje z logu: {n}");
            print_stats(&conn)
        });
        if let Err(e) = result {
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
        return;
    }
    // test sejfu haseł: zapis, odczyt, usunięcie wpisu próbnego (nic poza nim nie rusza)
    if args.iter().any(|a| a == "--test-secrets") {
        let user = "test:usun-mnie";
        let r = secrets::set(user, "wartosc-probna-123")
            .and_then(|_| secrets::get(user))
            .and_then(|v| { println!("odczyt: {}", if v.as_deref() == Some("wartosc-probna-123") { "zgodny" } else { "NIEZGODNY" }); secrets::delete(user) })
            .and_then(|_| secrets::get(user))
            .map(|v| println!("po usunięciu: {}", if v.is_none() { "brak wpisu" } else { "wpis nadal jest!" }));
        if let Err(e) = r { eprintln!("błąd: {e}"); std::process::exit(1); }
        return;
    }
    if let Some(id) = arg_value(&args, "--replace-token") {
        // wymiana tokenu konta <id>; token ze standardowego wejścia (jak --add-account)
        let mut token = String::new();
        let _ = std::io::stdin().read_line(&mut token);
        let id: i64 = id.parse().unwrap_or(0);
        match db::open(&db_path).and_then(|c| sync::replace_token(&c, id, &token)) {
            Ok((a, missing)) => {
                println!("token konta {} „{}” wymieniony (właściciel {}), zakresy: {}", a.id, a.name, a.owner, a.scopes);
                if !missing.is_empty() {
                    println!("UWAGA: brak zakresów {}", missing.join(", "));
                }
            }
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(url) = arg_value(&args, "--add-account") {
        // token tylko ze standardowego wejścia — w argumentach byłby widoczny w `ps` i w historii powłoki
        let mut token = String::new();
        if let Err(e) = std::io::stdin().read_line(&mut token) {
            eprintln!("błąd: odczyt tokenu: {e}");
            std::process::exit(1);
        }
        let name = arg_value(&args, "--name");
        let operator = arg_value(&args, "--operator");
        let club = args.iter().any(|a| a == "--club");   // potwierdzenie: token stacji klubowej (pierwszy token tego właściciela)
        match db::open(&db_path).and_then(|c| sync::add_account(&c, &url, name.as_deref(), &token, operator.as_deref(), club)) {
            Err(e) if e.starts_with("acc.err.club_confirm|") => {
                let p: Vec<&str> = e.split('|').collect();
                eprintln!("błąd: właścicielem tokenu jest {} — jeśli to token stacji klubowej z operatorem {}, dodaj --club; jeśli osobisty, bez --operator",
                    p.get(1).unwrap_or(&""), p.get(2).unwrap_or(&""));
                std::process::exit(1);
            }
            Ok((a, missing, replaced)) => {
                if replaced {
                    println!("konto już było na liście — wymieniony sam token (nazwa i operator bez zmian)");
                }
                println!("konto {}: „{}”, właściciel {} (user_id {:?}), operator {}, {}", a.id, a.name, a.owner, a.user_id,
                    a.operator.as_deref().unwrap_or("—"), a.base_url);
                println!("zakresy: {}", a.scopes);
                if !missing.is_empty() {
                    println!("UWAGA: brak zakresów {} — synchronizacja nie będzie pełna", missing.join(", "));
                }
            }
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--accounts") {
        match db::open(&db_path).and_then(|c| sync::list_accounts(&c)) {
            Ok(v) => {
                for a in v {
                    println!("{}  „{}”  {}  właściciel {}  ostatnio {}", a.id, a.name, a.base_url, a.owner, a.last_sync.unwrap_or("—".into()));
                }
            }
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(t) = arg_value(&args, "--tile") {
        // kafelek z/x/y (testy pamięci podręcznej): wypisuje długość data: URL albo błąd
        let v: Vec<u32> = t.split('/').filter_map(|x| x.parse().ok()).collect();
        let r = match v[..] { [z, x, y] => tiles::tile(&db_path, z, x, y), _ => Err("--tile z/x/y".into()) };
        match r {
            Ok(u) => println!("ok {}", u.len()),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(path) = arg_value(&args, "--knob") {
        // pokrętło bez okna (testy, rozpoznanie klawiszy): zdarzenia JSON przez --seconds N; --remapper "" — bez input-remappera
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
        let r = id.parse::<i64>().map_err(|_| format!("zły numer: {id}")).and_then(|id| db::open(&db_path).and_then(|c| db::delete_location(&c, id)));
        match r {
            Ok(()) => println!("usunięta"),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(js) = arg_value(&args, "--update-location") {
        // {"id", "name", "qth", "active"} — jak z okna; zmianę stacji w Wavelogu wysyła potem `--sync --push`
        let r = serde_json::from_str::<serde_json::Value>(&js).map_err(|e| format!("zły JSON: {e}")).and_then(|v| {
            let c = db::open(&db_path)?;
            db::update_location(&c, v["id"].as_i64().ok_or("brak id")?, v["name"].as_str().unwrap_or(""), v["qth"].as_str().unwrap_or(""), v["active"].as_bool().unwrap_or(false))
        });
        match r {
            Ok(p) => println!("{}", if p { "do wysłania" } else { "zapisane" }),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(list) = arg_value(&args, "--move-qsos") {
        // uuid,uuid… --location N [--dry-run] — JSON raportu (MoveReport)
        let uuids: Vec<String> = list.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let r = arg_value(&args, "--location").and_then(|x| x.parse::<i64>().ok()).ok_or_else(|| "brak --location N".to_string())
            .and_then(|lid| db::open(&db_path).and_then(|mut c| sync::move_qsos(&mut c, &uuids, lid, args.iter().any(|a| a == "--dry-run"))));
        match r {
            Ok(rep) => println!("{}", serde_json::to_string(&rep).unwrap_or_default()),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(js) = arg_value(&args, "--add-location") {
        // nowa lokalizacja (JSON jak z okna: callsign, name, grid, pota…, account_id, dxcc, cq, itu); stację w Wavelogu
        // zakłada potem `--sync --push`
        let r = serde_json::from_str::<db::LocationIn>(&js).map_err(|e| format!("zły JSON lokalizacji: {e}"))
            .and_then(|l| db::open(&db_path).and_then(|c| db::add_location(&c, &l)));
        match r {
            Ok(id) => println!("{id}"),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(id) = arg_value(&args, "--rename-account") {
        let name = arg_value(&args, "--name").unwrap_or_default();
        let r = id.parse::<i64>().map_err(|_| format!("zły numer konta: {id}"))
            .and_then(|id| db::open(&db_path).and_then(|c| sync::rename_account(&c, id, &name)));
        match r {
            Ok(()) => println!("konto {id}: nazwa „{}”", name.trim()),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(id) = arg_value(&args, "--remove-account") {
        let r = id.parse::<i64>().map_err(|_| format!("zły numer konta: {id}"))
            .and_then(|id| db::open(&db_path).and_then(|mut c| sync::remove_account(&mut c, id)));
        match r {
            Ok(()) => println!("konto {id} usunięte (token z sejfu haseł; powiązania łączności zostają — wrócą po ponownym dodaniu tego konta)"),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(call) = arg_value(&args, "--lookup") {
        // dane o korespondencie przez Wavelog (bez pamięci — zawsze z sieci; wynik zapisany w pamięci): JSON dla okna
        let r = db::open(&db_path).and_then(|c| {
            let acc = lookup::lookup_account(&c)?.ok_or("żadne konto nie ma zakresu lookup:read — potrzebny nowy token z tym zakresem")?;
            let call = call.trim().to_uppercase();
            // --cache-days N: najpierw pamięć (jak okno); bez — zawsze z sieci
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
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(id) = arg_value(&args, "--account-stations") {
        // wybór stacji konta: --set 1,6 (jawnie) | --set default (reguła domyślna); wypisuje stacje (JSON, wiersz na stację)
        let r = db::open(&db_path).and_then(|c| {
            let id: i64 = id.parse().map_err(|_| format!("zły numer konta: {id}"))?;
            if let Some(v) = arg_value(&args, "--set") {
                let list = if v == "default" {
                    None
                } else {
                    Some(v.split(',').map(|x| x.trim().parse::<i64>().map_err(|_| format!("zły numer stacji: {x}"))).collect::<Result<Vec<_>, _>>()?)
                };
                sync::set_stations(&c, id, list.as_deref())?;
            }
            let acc = sync::list_accounts(&c)?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("nie ma konta {id}"))?;
            let token = acc.token()?;
            let r = wavelog::Client::new(&acc.base_url, &token).request("GET", "station", None)?;
            if !r.ok() {
                return Err(format!("lista stacji: {}", r.error_text()));
            }
            for st in sync::station_choices(&c, &acc, r.body["data"].as_array().map(Vec::as_slice).unwrap_or(&[]))? {
                println!("{st}");
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--sync") {
        let dry = args.iter().any(|a| a == "--dry-run");
        let r = db::open(&db_path).and_then(|mut c| {
            let ids: Vec<i64> = match arg_value(&args, "--account") {
                Some(x) => vec![x.parse::<i64>().map_err(|_| format!("zły numer konta: {x}"))?],
                None => sync::list_accounts(&c)?.iter().map(|a| a.id).collect(),
            };
            if ids.is_empty() {
                return Err("brak kont — najpierw --add-account".into());
            }
            let json = args.iter().any(|a| a == "--json");
            for id in ids {
                let rep = if args.iter().any(|a| a == "--push") { sync::push(&mut c, id, &|_, _, _| {})? } else { sync::sync(&mut c, id, dry, &|_, _, _| {})? };
                if let Some(path) = arg_value(&args, "--diffs") {
                    // różnice przy powiązaniu, wiersz JSON na łączność: {"qso", "source", "wavelog_id", "diffs": {pole: [tu, Wavelog]}}
                    let lines: Vec<String> = rep.link_diff_all.iter().map(|v| v.to_string()).collect();
                    std::fs::write(&path, lines.join("\n") + "\n").map_err(|e| format!("zapis {path}: {e}"))?;
                    eprintln!("różnice przy powiązaniu: {} łączności → {path}", lines.len());
                }
                if json {
                    println!("{}", serde_json::json!({"account": id, "report": rep}));
                } else {
                    println!("=== konto {id}");
                    rep.print(dry);
                }
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.iter().any(|a| a == "--backup") {
        match db::open(&db_path).and_then(|c| backups::make(&c, &db_path, "reczna")) {
            Ok(k) => {
                println!("kopia: {} ({} B)", k.path, k.size);
                for n in backups::prune(&db_path) {
                    println!("usunięta stara kopia: {n}");
                }
            }
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some(src) = arg_value(&args, "--unpack") {
        // odtwarzanie: rozpakowanie kopii do nowego pliku (nie nadpisuje istniejącego)
        let out = args.iter().position(|a| a == "--unpack").and_then(|i| args.get(i + 2)).cloned().unwrap_or_default();
        match backups::unpack(std::path::Path::new(&src), std::path::Path::new(&out)) {
            Ok(()) => println!("rozpakowane: {out}"),
            Err(e) => {
                eprintln!("błąd: {e} (użycie: --unpack <kopia.sqlite.gz> <nowy plik>)");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--backups") {
        println!("katalog: {}", backups::dir(&db_path).display());
        for k in backups::list(&db_path) {
            println!("{}  {:>10} B  {}", k.created, k.size, k.name);
        }
        return;
    }
    if args.iter().any(|a| a == "--katalogi") {
        // katalogi referencji bez okna (testy, diagnostyka): pobranie wszystkich (--katalogi [--force]) do katalogu bazy;
        // adresy do atrap: LOGGER_KATALOG_PGA / _POTA / _WWFF; potem stan i nazwy z --names PROG:REF,…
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
        // spoty z serwisów programów bez okna (testy, diagnostyka): --spots pota,wwff,llota [--seconds N]; zdarzenia JSON;
        // adresy do atrap: LOGGER_SPOTS_POTA / _WWFF / _LLOTA
        let on = |k: &str| list.split(',').any(|x| x.trim().eq_ignore_ascii_case(k));
        let tx = spotsrc::start(Arc::new(|v| println!("{}", serde_json::json!({"event": "dxc", "data": v}))));
        let _ = tx.send(spotsrc::SrcCfg { pota: on("pota"), wwff: on("wwff"), llota: on("llota") });
        std::thread::sleep(std::time::Duration::from_secs(arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(5)));
        return;
    }
    if let Some(addr) = arg_value(&args, "--cat") {
        // CAT bez okna (testy, diagnostyka): --cat host:port [--sweep od,krok,ile,co_ms] [--tune-ms N] [--set-clock [--clock-mode local|utc]] [--set-power W] [--seconds N]; zdarzenia JSON.
        // --sweep naśladuje kręcenie gałką: ile zmian częstotliwości co co_ms (NIGDY na prawdziwe radio bez zgody)
        let (host, port) = addr.rsplit_once(':').map(|(h, p)| (h.to_string(), p.parse().unwrap_or(4532))).unwrap_or((addr.clone(), 4532));
        let c = cat::start_with(Arc::new(|v| println!("{}", serde_json::json!({"event": "cat", "data": v}))));
        let tune_ms = arg_value(&args, "--tune-ms").and_then(|v| v.parse().ok()).unwrap_or(500);
        let set_clock = args.iter().any(|a| a == "--set-clock");
        let clock_mode = arg_value(&args, "--clock-mode").unwrap_or_else(|| "local".into());
        let ptt_max_s = arg_value(&args, "--ptt-max-s").and_then(|v| v.parse().ok()).unwrap_or(120);
        // --rig MODEL[:PORT[:PRĘDKOŚĆ]] — własny rigctld (źródło „usb”), np. --rig 1 (atrapa Hamliba), --rig 1042:/dev/ttyUSB0:38400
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
        // zasilanie radia: 0/1 (tylko atrapa / świadoma próba)
        if let Some(on) = arg_value(&args, "--powerstat").and_then(|v| v.parse::<u8>().ok()) {
            let _ = c.tx.send(cat::Cmd::SetPowerstat(on != 0));
        }
        // nadawanie przez N ms (0 — tylko włączenie; wyłączy limit --ptt-max-s); tylko atrapa / świadoma próba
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
        // DX Cluster bez okna (testy, diagnostyka): --dxc host:port --call ZNAK [--cmd "sh/dx 10"] [--seconds N]; zdarzenia JSON
        let (host, port) = addr.rsplit_once(':').map(|(h, p)| (h.to_string(), p.parse().unwrap_or(7300))).unwrap_or((addr.clone(), 7300));
        let cmds: Vec<String> = arg_value(&args, "--cmd").map(|c| c.split(';').map(String::from).collect()).unwrap_or_default();
        let tx = dxcluster::start(Arc::new(|v| println!("{}", serde_json::json!({"event": "dxc", "data": v}))));
        let _ = tx.send(dxcluster::Msg::Config(dxcluster::DxcCfg { enabled: true, host, port, call: arg_value(&args, "--call").unwrap_or_default(), commands: cmds }));
        // --send "DX 14025.0 TE5TXX test" — wiersz po 3 s (testy wysyłania spota; NIGDY na prawdziwy cluster)
        if let Some(line) = arg_value(&args, "--send") {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = tx.send(dxcluster::Msg::Send(line));
        }
        std::thread::sleep(std::time::Duration::from_secs(arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(10)));
        return;
    }
    if let Some(uuids) = arg_value(&args, "--udp-send") {
        // wysyłka zapisanych łączności (testy): --udp-send <uuid,…> --to <host:port,…> [--udp-format adif|wsjtx] [--ascii]
        let r = db::open(&db_path).and_then(|c| {
            let fmt = arg_value(&args, "--udp-format").unwrap_or_else(|| "adif".into());
            let ascii = args.iter().any(|a| a == "--ascii");
            let ts: Vec<udp_out::Target> = arg_value(&args, "--to").unwrap_or_default().split(',').filter_map(|o| {
                let (h, p) = o.rsplit_once(':')?;
                Some(udp_out::Target { name: o.into(), host: h.into(), port: p.parse().ok()?, format: fmt.clone(), enabled: true, profiles: vec![], ascii, from_udp: false })
            }).collect();
            if ts.is_empty() {
                return Err("brak celu: --to host:port".into());
            }
            for u in uuids.split(',') {
                println!("{}", serde_json::json!({"uuid": u, "sent": udp_out::send(&c, u, &ts, false)?}));
            }
            Ok(())
        });
        if let Err(e) = r {
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(specs) = arg_value(&args, "--udp-listen") {
        // nasłuch WSJT-X bez okna (testy, diagnostyka): zdarzenia jako wiersze JSON na standardowym wyjściu
        let secs: u64 = arg_value(&args, "--seconds").and_then(|s| s.parse().ok()).unwrap_or(30);
        let generation = Arc::new(std::sync::atomic::AtomicU64::new(1));
        let emit: wsjtx::Emit = Arc::new(|kind: &str, v: serde_json::Value| {
            println!("{}", serde_json::json!({"event": kind, "data": v}));
        });
        // --udp-out host:port[,…] [--udp-format adif|wsjtx] [--udp-from-udp]: cele wysyłki (testy); bez --udp-from-udp łączności
        // z WSJT-X NIE idą dalej (jak domyślny cel w oknie)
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
                eprintln!("błąd: {e}");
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
            Ok(n) => println!("decyzja „{action}”: {n} łączności"),
            Err(e) => {
                eprintln!("błąd: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--stats") {
        if let Err(e) = db::open(&db_path).and_then(|c| print_stats(&c)) {
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
        return;
    }

    // okno czeka na blokadę bazy do 60 s: synchronizacja trzyma ją przez całe uzgadnianie (sekundy przy dużym logu),
    // a zapis łączności ma się wtedy opóźnić, nie nie udać (polecenia zapisu są async — okno nie zamarza)
    // tu samo połączenie; sprawdzenie, kopia i zmiana schematu dopiero przy otwartym oknie (setup → wątek startu), żeby okno
    // nie zastygało bez słowa (26.11, Marek) — pasek stanu pokazuje etap (`startup_status`)
    let conn = match db::connect(&db_path).and_then(|c| c.busy_timeout(std::time::Duration::from_secs(60)).map(|_| c).map_err(|e| e.to_string())) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("błąd: {e}");
            std::process::exit(1);
        }
    };
    log_to_file(&db_path);
    // własny rigctld (źródło CAT „usb”): plik PID obok bazy; zostawiony po awarii poprzedniego uruchomienia — zamykany.
    // Tylko w trybie okna — polecenia z wiersza (testy, --cat) nie ruszają rigctld działającego programu.
    if let Some(dir) = db_path.parent() {
        rigctld::init(dir.to_path_buf());
    }
    if let Ok(Some(m)) = &moved {
        eprintln!("{m}");   // także do dziennika (w trybie okna stderr idzie do pliku dopiero od tego miejsca)
    }
    let bk_path = db_path.clone();
    let start = Arc::new(Mutex::new(serde_json::json!({ "stage": "connect" })));
    let start_bg = start.clone();
    let win_file = window::path(&db_path);
    let win_file_save = win_file.clone();
    tauri::Builder::default()
        .manage(AppState {
            db: Mutex::new(conn),
            db_path: db_path.clone(),
            sync_running: Arc::new(AtomicBool::new(false)),
            push_again: Arc::new(AtomicBool::new(false)),
            start,
        })
        .setup(move |app| {
            use tauri::Manager;
            // wielkość i położenie okna z poprzedniego uruchomienia (window.rs) — zanim cokolwiek innego
            if let Some(w) = app.get_webview_window("main") {
                window::restore(&w.as_ref().window(), &win_file);
            }
            // start bazy w tle: wątek bierze blokadę połączenia okna, ZANIM setup odda sterowanie (kanał) — polecenia okna
            // czekają na nią i dostają bazę już sprawdzoną i w nowym schemacie; etap do `startup_status`
            let (ready_tx, ready_rx) = std::sync::mpsc::channel::<()>();
            let (h, p, st) = (app.handle().clone(), bk_path.clone(), start_bg.clone());
            std::thread::spawn(move || {
                let state = h.state::<AppState>();
                let mut conn = state.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = ready_tx.send(());
                let t0 = std::time::Instant::now();
                let set = |v: serde_json::Value| *st.lock().unwrap_or_else(|e| e.into_inner()) = v;
                match db::prepare(&conn, &p, &|prep| {
                    eprintln!("start bazy: {prep:?}");
                    set(serde_json::to_value(&prep).unwrap_or_default());
                }) {
                    Ok(()) => {
                        let ms = t0.elapsed().as_millis();
                        if ms > 1000 {
                            eprintln!("start bazy: gotowa po {ms} ms");
                        }
                        set(serde_json::json!({ "stage": "ready" }));
                    }
                    Err(e) => {
                        // uszkodzona albo niedostępna baza: okno pokazuje błąd; połączenie z plikiem zamienione na puste
                        // w pamięci — żadne polecenie nie zapisze do bazy, której nie sprawdzono
                        eprintln!("błąd: {e}");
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
            // katalogi referencji (PGA, POTA, WWFF) — raz na 30 dni w tle, po chwili od startu (okno i baza pierwsze)
            if let Some(dir) = bk_path.parent().map(|d| d.to_path_buf()) {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    katalogi_refresh(&h, &dir, catalogs::REFRESH_DAYS);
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
            cat_config, cat_set_freq, cat_set_mode, cat_set_power, cat_set_ptt, cat_set_powerstat, udp_config, set_account_operator, account_stations, set_account_stations, lookup_call, lookup_photo, udp_out_config, udp_resend, dxc_config, dxc_send, cty_table
        ])
        .build(tauri::generate_context!())
        .expect("błąd uruchamiania aplikacji")
        .run(|_app, ev| {
            // pokrętło USB wraca do input-remappera (kółko myszy), gdy loggera nie ma
            if let tauri::RunEvent::Exit = ev {
                // zamknięcie w czasie nadawania — `T 0` (wątek CAT wysyła je z pierwszeństwem; chwila na wysłanie)
                use tauri::Manager;
                if let Some(st) = _app.try_state::<CatState>() {
                    if let Ok(tx) = st.0.lock() {
                        let _ = tx.send(cat::Cmd::SetPtt(false));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                }
                knob::release();
                rigctld::stop();   // własny rigctld (źródło CAT „usb”) — port COM wolny dla innych programów
            }
        });
}

#[cfg(test)]
mod log_tests {
    #[test]
    fn dziennik_przechodzi_do_kopii_powyzej_limitu() {
        let dir = std::env::temp_dir().join(format!("log4wave-dziennik-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("log4wave.log");
        std::fs::write(&f, vec![b'x'; 1000]).unwrap();
        assert_eq!(super::rotate_log(&f), None, "mały — zostaje");
        std::fs::write(&f, vec![b'y'; (super::LOG_MAX + 1) as usize]).unwrap();
        std::fs::write(dir.join("log4wave.1.log"), b"stara kopia").unwrap();
        assert_eq!(super::rotate_log(&f), Some(super::LOG_MAX + 1));
        assert!(!f.exists(), "bieżący przeniesiony");
        assert_eq!(std::fs::metadata(dir.join("log4wave.1.log")).unwrap().len(), super::LOG_MAX + 1, "poprzednia kopia zastąpiona");
        std::fs::remove_file(dir.join("log4wave.1.log")).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
