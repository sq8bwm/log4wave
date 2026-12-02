//! Our own rigctld for a radio on USB / a serial port (requested by users connecting the radio directly — Windows,
//! FTDX10, FTX-1, FT-991A). Yaesu radios have no network CAT for ordinary programs (FTDX10 — only the closed SCU-LAN10,
//! FTX-1 — USB only), so Log4Wave itself starts Hamlib's rigctld (Windows: shipped with the installer, `hamlib` directory
//! next to the program; Linux: from the system) on a free 127.0.0.1 port and connects to it like to any rigctld (cat.rs).
//! The "rigctld" CAT source (wfweb, a separate rigctld) is unchanged.
//!
//! Process: one at a time, closed on a settings change, when CAT is disabled and on program exit. PID in the `rigctld.pid`
//! file next to the database — after a program crash rigctld would stay with the COM port open and the next start would get
//! "port busy"; at startup a leftover process is closed, but only when it is surely rigctld (process name under that PID).
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Process parameters — a change of any of them = a new process.
#[derive(Clone, PartialEq, Debug)]
pub struct Params {
    pub model: u32,
    pub serial: String,
    pub baud: u32,
}

struct Running {
    params: Params,
    port: u16,
    child: Child,
    /// last stderr lines of rigctld — the reason when the process exits (port busy, wrong model…)
    tail: Arc<Mutex<VecDeque<String>>>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
static PID_FILE: OnceLock<PathBuf> = OnceLock::new();

/// PID file next to the database (main.rs at startup) — and cleanup after the previous run right away.
pub fn init(data_dir: PathBuf) {
    let f = data_dir.join("rigctld.pid");
    if let Some(pid) = std::fs::read_to_string(&f).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
        if is_rigctld(pid) {
            eprintln!("rigctld: left over from the previous run (PID {pid}) — closing it");
            kill_pid(pid);
        }
        let _ = std::fs::remove_file(&f);
    }
    let _ = PID_FILE.set(f);
}

/// rigctld to start: LOG4WAVE_RIGCTLD; `hamlib/rigctld(.exe)` next to the program (Windows installer); from PATH;
/// on macOS also from the Homebrew and MacPorts directories — a program started from Finder / the Dock gets only
/// PATH=/usr/bin:/bin:/usr/sbin:/sbin from launchd, so `brew install hamlib` (/opt/homebrew/bin, /usr/local/bin) would
/// not be visible.
pub fn binary() -> PathBuf {
    if let Some(p) = std::env::var_os("LOG4WAVE_RIGCTLD") {
        return p.into();
    }
    let name = if cfg!(windows) { "rigctld.exe" } else { "rigctld" };
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_path_buf())) {
        let p = dir.join("hamlib").join(name);
        if p.exists() {
            return p;
        }
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    find_in(std::env::split_paths(&path).chain(EXTRA_DIRS.iter().map(PathBuf::from)), name).unwrap_or_else(|| name.into())
}

#[cfg(target_os = "macos")]
const EXTRA_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin"];
#[cfg(not(target_os = "macos"))]
const EXTRA_DIRS: &[&str] = &[];

/// First directory with the file `name`.
fn find_in(dirs: impl Iterator<Item = PathBuf>, name: &str) -> Option<PathBuf> {
    dirs.map(|d| d.join(name)).find(|p| p.is_file())
}

fn command(bin: &PathBuf) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(bin);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW — no black console window
    }
    c
}

/// rigctld port for these parameters — starts the process if needed and waits until it accepts connections (up to 6 s).
pub fn ensure(p: &Params) -> Result<u16, String> {
    let mut g = RUNNING.lock().map_err(|e| e.to_string())?;
    if let Some(r) = g.as_mut() {
        let exited = r.child.try_wait().ok().flatten();
        if r.params == *p && exited.is_none() {
            return Ok(r.port);
        }
        if let Some(st) = exited {
            let why = last_lines(&r.tail);
            let r = g.take().unwrap();
            drop(r);
            clear_pid();
            return Err(exited_msg(st, &why));
        }
    }
    stop_locked(&mut g);
    if p.model == 0 {
        return Err(tr!("no radio model selected (Settings → Radio)", "nie wybrano modelu radia (Ustawienia → Radio)"));
    }
    // port 4532 (rigctld default) when free — WSJT-X and other programs reach the radio through Log4Wave ("Hamlib NET
    // rigctl", 127.0.0.1:4532), because only one program can have the COM port open; busy (e.g. another rigctld, wfweb) —
    // any free port
    let port = TcpListener::bind("127.0.0.1:4532")
        .or_else(|_| TcpListener::bind("127.0.0.1:0"))
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .map_err(|e| tr!("free port: {e}", "wolny port: {e}"))?;
    let bin = binary();
    let mut cmd = command(&bin);
    cmd.arg("-m").arg(p.model.to_string()).arg("-T").arg("127.0.0.1").arg("-t").arg(port.to_string());
    if !p.serial.trim().is_empty() {
        cmd.arg("-r").arg(p.serial.trim());
    }
    if p.baud > 0 {
        cmd.arg("-s").arg(p.baud.to_string());
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| tr!("starting {}: {e}", "uruchomienie {}: {e}", bin.display()))?;
    eprintln!("rigctld: started {} -m {} -r {} -s {} → 127.0.0.1:{port} (PID {})", bin.display(), p.model, p.serial, p.baud, child.id());
    if let Some(f) = PID_FILE.get() {
        let _ = std::fs::write(f, child.id().to_string());
    }
    let tail = Arc::new(Mutex::new(VecDeque::new()));
    if let Some(err) = child.stderr.take() {
        let t = tail.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                let l = l.trim().to_string();
                if l.is_empty() {
                    continue;
                }
                eprintln!("rigctld: {l}");
                if let Ok(mut q) = t.lock() {
                    q.push_back(l);
                    if q.len() > 8 {
                        q.pop_front();
                    }
                }
            }
        });
    }
    let t0 = Instant::now();
    loop {
        if let Ok(Some(st)) = child.try_wait() {
            std::thread::sleep(Duration::from_millis(100)); // last stderr lines
            clear_pid();
            let why = last_lines(&tail);
            return Err(exited_msg(st, &why));
        }
        if TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).is_ok() {
            break;
        }
        if t0.elapsed() > Duration::from_secs(6) {
            let _ = child.kill();
            let _ = child.wait();
            clear_pid();
            let w = last_lines(&tail);
            let w = if w.is_empty() { String::new() } else { format!(": {w}") };
            return Err(tr!("rigctld does not respond on port {port} after 6 s{w}", "rigctld nie odpowiada na porcie {port} po 6 s{w}"));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    *g = Some(Running { params: p.clone(), port, child, tail });
    Ok(port)
}

fn exited_msg(st: std::process::ExitStatus, why: &str) -> String {
    let why = if why.is_empty() { String::new() } else { format!(": {why}") };
    tr!("rigctld exited ({st}){why}", "rigctld zakończył się ({st}){why}")
}

fn last_lines(t: &Arc<Mutex<VecDeque<String>>>) -> String {
    t.lock().map(|q| q.iter().rev().take(3).rev().cloned().collect::<Vec<_>>().join(" · ")).unwrap_or_default()
}

fn clear_pid() {
    if let Some(f) = PID_FILE.get() {
        let _ = std::fs::remove_file(f);
    }
}

fn stop_locked(g: &mut Option<Running>) {
    if let Some(mut r) = g.take() {
        let _ = r.child.kill();
        let _ = r.child.wait();
        eprintln!("rigctld: closed (PID {})", r.child.id());
        clear_pid();
    }
}

/// Closes our own rigctld (CAT source change, disabling, program exit).
pub fn stop() {
    if let Ok(mut g) = RUNNING.lock() {
        stop_locked(&mut g);
    }
}

#[cfg(unix)]
fn is_rigctld(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/comm")).map(|s| s.trim() == "rigctld").unwrap_or(false)
}
#[cfg(windows)]
fn is_rigctld(pid: u32) -> bool {
    command(&"tasklist".into())
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains("\"rigctld.exe\""))
        .unwrap_or(false)
}
#[cfg(not(any(unix, windows)))]
fn is_rigctld(_pid: u32) -> bool {
    false
}

fn kill_pid(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as i32, libc::SIGTERM);
    }
    #[cfg(windows)]
    {
        let _ = command(&"taskkill".into()).args(["/PID", &pid.to_string(), "/F"]).output();
    }
}

/// Radio models from Hamlib (`rigctld -l`): [{id, mfg, model, status}] — for the list in the settings.
pub fn models() -> Result<Vec<serde_json::Value>, String> {
    let bin = binary();
    let out = command(&bin).arg("-l").output().map_err(|e| format!("{}: {e}", bin.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v: Vec<serde_json::Value> = text.lines().filter_map(parse_model_line).collect();
    if v.is_empty() {
        return Err(tr!("{} -l: empty model list", "{} -l: pusta lista modeli", bin.display()));
    }
    Ok(v)
}

/// `rigctld -l` line: "  1042  Yaesu                  FTDX-10                 20241118.9      Stable      RIG_MODEL_FTDX10"
/// — columns separated by at least two spaces (model names contain single ones).
fn parse_model_line(l: &str) -> Option<serde_json::Value> {
    let cols: Vec<&str> = l.trim().split("  ").map(str::trim).filter(|s| !s.is_empty()).collect();
    let id: u32 = cols.first()?.parse().ok()?;
    if cols.len() < 5 {
        return None;
    }
    Some(serde_json::json!({"id": id, "mfg": cols[1], "model": cols[2], "status": cols[4]}))
}

/// Serial ports: [{port, name}] — Windows: COMn with the device name (on Yaesu "Enhanced COM Port" / "Standard COM Port"
/// — CAT is on Enhanced); Linux: /dev/serial/by-id (device name in the path) and /dev/ttyUSB*, /dev/ttyACM*; macOS: /dev/cu.*.
pub fn ports() -> Vec<serde_json::Value> {
    let mut out = Vec::new();
    #[cfg(windows)]
    {
        // names from PnP (e.g. "Silicon Labs Dual CP2105 USB to UART Bridge: Enhanced COM Port (COM5)")
        let ps = "Get-CimInstance Win32_PnPEntity | Where-Object { $_.Name -match '\\((COM\\d+)\\)' } | ForEach-Object { $_.Name }";
        if let Ok(o) = command(&"powershell".into()).args(["-NoProfile", "-NonInteractive", "-Command", ps]).output() {
            for l in String::from_utf8_lossy(&o.stdout).lines() {
                if let (Some(a), Some(b)) = (l.rfind("(COM"), l.rfind(')')) {
                    if b > a {
                        out.push(serde_json::json!({"port": &l[a + 1..b], "name": l[..a].trim()}));
                    }
                }
            }
        }
        if out.is_empty() {
            // fallback: the registry (port names only)
            if let Ok(o) = command(&"reg".into()).args(["query", r"HKLM\HARDWARE\DEVICEMAP\SERIALCOMM"]).output() {
                for l in String::from_utf8_lossy(&o.stdout).lines() {
                    if let Some(p) = l.split_whitespace().last().filter(|p| p.starts_with("COM")) {
                        out.push(serde_json::json!({"port": p, "name": ""}));
                    }
                }
            }
        }
        out.sort_by_key(|v| v["port"].as_str().and_then(|p| p[3..].parse::<u32>().ok()).unwrap_or(0));
    }
    #[cfg(unix)]
    {
        if let Ok(rd) = std::fs::read_dir("/dev/serial/by-id") {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            v.sort();
            for p in v {
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                out.push(serde_json::json!({"port": p.to_string_lossy(), "name": name}));
            }
        }
        if let Ok(rd) = std::fs::read_dir("/dev") {
            let mut v: Vec<String> = rd
                .flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                // Linux: ttyUSB / ttyACM; macOS: cu.* (without Bluetooth and built-in ones)
                .filter(|n| n.starts_with("ttyUSB") || n.starts_with("ttyACM") || (n.starts_with("cu.") && !n.contains("Bluetooth") && !n.contains("debug-console")))
                .collect();
            v.sort();
            for n in v {
                out.push(serde_json::json!({"port": format!("/dev/{n}"), "name": ""}));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn rigctld_from_directories() {
        let a = std::env::temp_dir().join(format!("rigctld-a-{}", std::process::id()));
        let b = std::env::temp_dir().join(format!("rigctld-b-{}", std::process::id()));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(b.join("rigctld")).unwrap(); // a directory with this name is not the program
        assert_eq!(super::find_in([b.clone(), a.clone()].into_iter(), "rigctld"), None);
        std::fs::write(a.join("rigctld"), "").unwrap();
        assert_eq!(super::find_in([b.clone(), a.clone()].into_iter(), "rigctld"), Some(a.join("rigctld")));
        let _ = std::fs::remove_file(a.join("rigctld"));
        let _ = std::fs::remove_dir(&a);
        let _ = std::fs::remove_dir(b.join("rigctld"));
        let _ = std::fs::remove_dir(&b);
    }

    use super::*;

    #[test]
    fn model_list_line() {
        let v = parse_model_line("  1042  Yaesu                  FTDX-10                 20241118.9      Stable      RIG_MODEL_FTDX10").unwrap();
        assert_eq!((v["id"].as_u64(), v["mfg"].as_str(), v["model"].as_str(), v["status"].as_str()), (Some(1042), Some("Yaesu"), Some("FTDX-10"), Some("Stable")));
        let v = parse_model_line("  1051  Yaesu                  FTX-1                   20251224.0      Beta        RIG_MODEL_FTX1").unwrap();
        assert_eq!(v["model"].as_str(), Some("FTX-1"));
        let v = parse_model_line("     6  Hamlib                 Dummy No VFO            20240409.0      Stable      RIG_MODEL_DUMMY_NOVFO").unwrap();
        assert_eq!(v["model"].as_str(), Some("Dummy No VFO"), "name with spaces");
        assert!(parse_model_line(" Rig #  Mfg                    Model                   Version         Status      Macro").is_none());
    }
}
