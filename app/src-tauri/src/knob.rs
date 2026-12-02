//! USB tuning knob. The HID 413d:553a device sends volume keys when turned (KEY_VOLUMEUP / KEY_VOLUMEDOWN). Previously
//! input-remapper turned them into the mouse wheel, so tuning only worked under the cursor. Now the logger reads the
//! device itself (evdev) and grabs it exclusively (EVIOCGRAB) — the volume does not change, and tuning works regardless
//! of the mouse and the active window. When the logger closes, the knob goes back to the system.
//!
//! Without the logger the knob must work as before — mouse wheel from the input-remapper profile. While running, the
//! logger stops that profile (`input-remapper-control --command stop`), and when the knob is disabled in the settings or
//! the program closes it loads it back (`--command autoload` — the profile from input-remapper's autoload, no hard-coded
//! name). After a logger crash the profile comes back at its next close or after a reboot.
//!
//! Access: a udev rule with `TAG+="uaccess"` (ACL for the logged-in user) — no `input` group. Device disconnected or not
//! accessible — retry every 3 s (plugging it in while running works).

use serde_json::json;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;

pub const DEFAULT_PATH: &str = "/dev/input/by-id/usb-413d_553a-event-if01";
/// device name in input-remapper (key in ~/.config/input-remapper-2/config.json → autoload)
pub const DEFAULT_REMAPPER: &str = "HID 413d:553a";
/// input-remapper device stopped by the logger — to be restored on close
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
    /// input-remapper device whose profile the logger stops while running ("" — leave input-remapper alone)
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

/// input-remapper profile of the knob — stopped while the logger runs (once; further calls do nothing).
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
            eprintln!("knob: input-remapper profile \"{device}\" stopped while the logger runs");
            *st = Some(device.to_string());
            std::thread::sleep(Duration::from_millis(400)); // input-remapper releases the device
        }
        Err(e) => eprintln!("knob: {e}"),
    }
}

/// Restores the input-remapper profile (knob as mouse wheel again) — on disabling in the settings and on program close.
pub fn release() {
    let mut st = STOPPED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(device) = st.take() {
        match remapper("autoload", &device) {
            Ok(()) => eprintln!("knob: input-remapper profile \"{device}\" restored"),
            Err(e) => eprintln!("knob: {e}"),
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

/// Knob thread; events: `{"type":"status","ok":…,"error":…,"path":…}`, `{"type":"turn","n":±1}`,
/// `{"type":"key","code":N}` (other keys of the device — e.g. a press, to be assigned later).
pub fn start_with(emit: Emit) -> mpsc::Sender<KnobCfg> {
    let (tx, rx) = mpsc::channel::<KnobCfg>();
    std::thread::spawn(move || {
        let mut cfg: Option<KnobCfg> = None;
        let mut last_err = String::new();
        loop {
            // latest configuration (no waiting when there already is one)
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
            // window tests on a database copy: knob disabled regardless of the settings — the test does not take the
            // device from a running Log4Wave and does not touch input-remapper
            if std::env::var("LOG4WAVE_KNOB").as_deref() == Ok("off") {
                c.enabled = false;
            }
            if !c.enabled {
                release(); // knob back to the system (input-remapper)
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
                Ok(None) => return, // channel closed
                Err(e) => {
                    if e != last_err {
                        eprintln!("knob {}: {e}", c.path);
                        emit(json!({"type": "status", "ok": false, "error": e, "path": c.path}));
                        last_err = e;
                    }
                    // retry after 3 s, or at once on a new configuration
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

/// Outside Linux the knob (evdev) does not work yet — a message in the settings instead of a compile error.
#[cfg(not(target_os = "linux"))]
fn read_device(_c: &KnobCfg, _rx: &mpsc::Receiver<KnobCfg>, _emit: &Emit) -> Result<Option<KnobCfg>, String> {
    let _ = hold_remapper;
    Err(tr!("the USB knob works only on Linux for now", "pokrętło USB działa na razie tylko na Linuksie"))
}

/// Reads the device until an error (disconnect) or a new configuration (`Ok(Some)`); channel closed — `Ok(None)`.
#[cfg(target_os = "linux")]
fn read_device(c: &KnobCfg, rx: &mpsc::Receiver<KnobCfg>, emit: &Emit) -> Result<Option<KnobCfg>, String> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::time::Instant;
    if std::path::Path::new(&c.path).exists() {
        hold_remapper(&c.remapper);
    }
    let mut f = std::fs::File::open(&c.path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => {
            tr!("no access (a udev rule with uaccess is needed)", "brak dostępu (potrzebna reguła udev z uaccess)")
        }
        std::io::ErrorKind::NotFound => tr!("the device is not connected", "urządzenie nie jest podłączone"),
        _ => e.to_string(),
    })?;
    let fd = f.as_raw_fd();
    // exclusive: the system (volume) and input-remapper get no events while the logger runs
    if unsafe { libc::ioctl(fd, EVIOCGRAB, 1 as libc::c_int) } != 0 {
        return Err(tr!(
            "cannot grab the device exclusively ({}) — input-remapper may be holding it",
            "nie mogę przejąć urządzenia na wyłączność ({}) — może trzyma je input-remapper",
            std::io::Error::last_os_error()
        ));
    }
    eprintln!("knob {}: connected", c.path);
    emit(json!({"type": "status", "ok": true, "path": c.path}));
    let mut buf = [0u8; 24 * 16];
    let started = Instant::now();
    loop {
        match rx.try_recv() {
            Ok(n) => {
                if n != *c {
                    return Ok(Some(n)); // the file is closed on return — the grab goes away by itself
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
            return Err(tr!("device disconnected", "urządzenie odłączone"));
        }
        let n = f.read(&mut buf).map_err(|e| tr!("read: {e} (disconnected?)", "odczyt: {e} (odłączone?)"))?;
        for ev in buf[..n - n % 24].chunks_exact(24) {
            // struct input_event on 64 bits: timeval (16 B), type u16, code u16, value i32
            let typ = u16::from_ne_bytes([ev[16], ev[17]]);
            let code = u16::from_ne_bytes([ev[18], ev[19]]);
            let value = i32::from_ne_bytes([ev[20], ev[21], ev[22], ev[23]]);
            if typ != EV_KEY || value == 0 {
                continue; // key release and sync events — irrelevant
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
