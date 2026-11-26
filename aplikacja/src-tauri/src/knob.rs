//! Pokrętło USB do strojenia (25.11, Marek: „zróbmy pokrętło”). Urządzenie HID 413d:553a wysyła przy obrocie klawisze
//! głośności (KEY_VOLUMEUP / KEY_VOLUMEDOWN). Dotąd input-remapper zamieniał je na kółko myszy, więc stroiło tylko pod
//! kursorem. Teraz logger czyta urządzenie sam (evdev) i bierze je na wyłączność (EVIOCGRAB) — głośność się nie zmienia,
//! a strojenie działa niezależnie od myszy i aktywnego okna. Po zamknięciu loggera pokrętło wraca do systemu.
//!
//! Bez loggera pokrętło ma działać jak dotąd — kółko myszy z profilu input-remappera (decyzja Marka 25.11). Logger na czas
//! pracy zatrzymuje ten profil (`input-remapper-control --command stop`), a przy wyłączeniu pokrętła w ustawieniach i przy
//! zamknięciu programu wczytuje go z powrotem (`--command autoload` — profil z autoload input-remappera, bez nazwy na sztywno).
//! Po awarii loggera profil wraca przy jego następnym zamknięciu albo przy ponownym uruchomieniu komputera.
//!
//! Dostęp: reguła udev z `TAG+="uaccess"` (ACL dla zalogowanego użytkownika) — bez grupy `input`. Urządzenie odłączone
//! albo bez dostępu — ponowienie co 3 s (podłączenie w trakcie pracy działa).

use serde_json::json;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

pub const DEFAULT_PATH: &str = "/dev/input/by-id/usb-413d_553a-event-if01";
/// nazwa urządzenia w input-remapperze (klucz w ~/.config/input-remapper-2/config.json → autoload)
pub const DEFAULT_REMAPPER: &str = "HID 413d:553a";
/// urządzenie input-remappera zatrzymane przez logger — do przywrócenia przy zamknięciu
static STOPPED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
#[cfg(target_os = "linux")]
const EV_KEY: u16 = 1;
#[cfg(target_os = "linux")]
const KEY_VOLUMEDOWN: u16 = 114;
#[cfg(target_os = "linux")]
const KEY_VOLUMEUP: u16 = 115;
/// _IOW('E', 0x90, int)
#[cfg(target_os = "linux")]
const EVIOCGRAB: libc::c_ulong = 0x4004_4590;

#[derive(Clone, serde::Deserialize, PartialEq, Debug)]
pub struct KnobCfg {
    pub enabled: bool,
    #[serde(default = "default_path")]
    pub path: String,
    /// urządzenie w input-remapperze, którego profil logger zatrzymuje na czas pracy ("" — nie ruszać input-remappera)
    #[serde(default = "default_remapper")]
    pub remapper: String,
}

fn default_path() -> String {
    DEFAULT_PATH.into()
}
fn default_remapper() -> String {
    DEFAULT_REMAPPER.into()
}

fn remapper(cmd: &str, device: &str) -> Result<(), String> {
    let out = std::process::Command::new("input-remapper-control")
        .args(["--command", cmd, "--device", device])
        .output()
        .map_err(|e| format!("input-remapper-control: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("input-remapper-control --command {cmd}: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// Profil input-remappera dla pokrętła — zatrzymany na czas pracy loggera (raz; kolejne wywołania nic nie robią).
fn hold_remapper(device: &str) {
    if device.is_empty() {
        return;
    }
    let mut st = STOPPED.lock().unwrap_or_else(|e| e.into_inner());
    if st.as_deref() == Some(device) {
        return;
    }
    match remapper("stop", device) {
        Ok(()) => {
            eprintln!("pokrętło: profil input-remappera „{device}” zatrzymany na czas pracy loggera");
            *st = Some(device.to_string());
            std::thread::sleep(Duration::from_millis(400)); // input-remapper puszcza urządzenie
        }
        Err(e) => eprintln!("pokrętło: {e}"),
    }
}

/// Przywraca profil input-remappera (pokrętło znowu jako kółko myszy) — wyłączenie w ustawieniach i zamknięcie programu.
pub fn release() {
    let mut st = STOPPED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(device) = st.take() {
        match remapper("autoload", &device) {
            Ok(()) => eprintln!("pokrętło: profil input-remappera „{device}” przywrócony"),
            Err(e) => eprintln!("pokrętło: {e}"),
        }
    }
}

type Emit = Arc<dyn Fn(serde_json::Value) + Send + Sync>;

pub fn start(app: tauri::AppHandle) -> mpsc::Sender<KnobCfg> {
    use tauri::Emitter;
    start_with(Arc::new(move |v| {
        let _ = app.emit("knob", v);
    }))
}

/// Wątek pokrętła; zdarzenia: `{"type":"status","ok":…,"error":…,"path":…}`, `{"type":"turn","n":±1}`,
/// `{"type":"key","code":N}` (inne klawisze urządzenia — np. wciśnięcie, do późniejszego przypisania).
pub fn start_with(emit: Emit) -> mpsc::Sender<KnobCfg> {
    let (tx, rx) = mpsc::channel::<KnobCfg>();
    std::thread::spawn(move || {
        let mut cfg: Option<KnobCfg> = None;
        let mut last_err = String::new();
        loop {
            // najnowsza konfiguracja (bez czekania, gdy jakaś już jest)
            let next = match &cfg {
                Some(_) => rx.try_recv().ok(),
                None => match rx.recv() {
                    Ok(c) => Some(c),
                    Err(_) => return,
                },
            };
            if let Some(c) = next {
                cfg = Some(c);
                last_err.clear();
            }
            let mut c = cfg.clone().unwrap();
            // testy okna na kopii bazy: pokrętło wyłączone niezależnie od ustawień — test nie zabiera urządzenia
            // działającemu Log4Wave i nie rusza input-remappera
            if std::env::var("LOGGER_KNOB").as_deref() == Ok("off") {
                c.enabled = false;
            }
            if !c.enabled {
                release(); // pokrętło znowu dla systemu (input-remapper)
                emit(json!({"type": "status", "ok": false, "off": true, "path": c.path}));
                match rx.recv() {
                    Ok(n) => {
                        cfg = Some(n);
                        last_err.clear();
                        continue;
                    }
                    Err(_) => return,
                }
            }
            match read_device(&c, &rx, &emit) {
                Ok(Some(n)) => {
                    cfg = Some(n);
                    last_err.clear();
                }
                Ok(None) => return, // kanał zamknięty
                Err(e) => {
                    if e != last_err {
                        eprintln!("pokrętło {}: {e}", c.path);
                        emit(json!({"type": "status", "ok": false, "error": e, "path": c.path}));
                        last_err = e;
                    }
                    // ponowienie po 3 s albo od razu po nowej konfiguracji
                    match rx.recv_timeout(Duration::from_secs(3)) {
                        Ok(n) => {
                            cfg = Some(n);
                            last_err.clear();
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        }
    });
    tx
}

/// Poza Linuksem pokrętło (evdev) na razie nie działa — komunikat w ustawieniach zamiast błędu kompilacji (25.11).
#[cfg(not(target_os = "linux"))]
fn read_device(_c: &KnobCfg, _rx: &mpsc::Receiver<KnobCfg>, _emit: &Emit) -> Result<Option<KnobCfg>, String> {
    let _ = hold_remapper;
    Err("pokrętło USB działa na razie tylko na Linuksie".into())
}

/// Czyta urządzenie do błędu (odłączenie) albo nowej konfiguracji (`Ok(Some)`); kanał zamknięty — `Ok(None)`.
#[cfg(target_os = "linux")]
fn read_device(c: &KnobCfg, rx: &mpsc::Receiver<KnobCfg>, emit: &Emit) -> Result<Option<KnobCfg>, String> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::time::Instant;
    if std::path::Path::new(&c.path).exists() {
        hold_remapper(&c.remapper);
    }
    let mut f = std::fs::File::open(&c.path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => "brak dostępu (potrzebna reguła udev z uaccess)".to_string(),
        std::io::ErrorKind::NotFound => "urządzenie nie jest podłączone".to_string(),
        _ => e.to_string(),
    })?;
    let fd = f.as_raw_fd();
    // na wyłączność: system (głośność) i input-remapper nie dostają zdarzeń, dopóki logger działa
    if unsafe { libc::ioctl(fd, EVIOCGRAB, 1 as libc::c_int) } != 0 {
        return Err(format!("nie mogę przejąć urządzenia na wyłączność ({}) — może trzyma je input-remapper", std::io::Error::last_os_error()));
    }
    eprintln!("pokrętło {}: podłączone", c.path);
    emit(json!({"type": "status", "ok": true, "path": c.path}));
    let mut buf = [0u8; 24 * 16];
    let started = Instant::now();
    loop {
        match rx.try_recv() {
            Ok(n) => {
                if n != *c {
                    return Ok(Some(n)); // plik zamknięty przy wyjściu — przejęcie znika samo
                }
            }
            Err(mpsc::TryRecvError::Disconnected) => return Ok(None),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
        let r = unsafe { libc::poll(&mut pfd, 1, 300) };
        if r < 0 {
            return Err(format!("poll: {}", std::io::Error::last_os_error()));
        }
        if r == 0 {
            continue;
        }
        if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
            return Err("urządzenie odłączone".into());
        }
        let n = f.read(&mut buf).map_err(|e| format!("odczyt: {e} (odłączone?)"))?;
        for ev in buf[..n - n % 24].chunks_exact(24) {
            // struct input_event na 64 bitach: timeval (16 B), type u16, code u16, value i32
            let typ = u16::from_ne_bytes([ev[16], ev[17]]);
            let code = u16::from_ne_bytes([ev[18], ev[19]]);
            let value = i32::from_ne_bytes([ev[20], ev[21], ev[22], ev[23]]);
            if typ != EV_KEY || value == 0 {
                continue; // puszczenie klawisza i zdarzenia synchronizacji — bez znaczenia
            }
            let ms = started.elapsed().as_millis() as u64;
            match code {
                KEY_VOLUMEUP => emit(json!({"type": "turn", "n": 1, "t": ms})),
                KEY_VOLUMEDOWN => emit(json!({"type": "turn", "n": -1, "t": ms})),
                _ if value == 1 => emit(json!({"type": "key", "code": code, "t": ms})),
                _ => {}
            }
        }
    }
}
