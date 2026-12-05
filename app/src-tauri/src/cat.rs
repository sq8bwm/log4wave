//! CAT via rigctld (step 4) — Hamlib NET text protocol over TCP, without linking Hamlib (4.5.5 / 4.7.3 conflict on the
//! development system). Tested on an IC-7300 through wfweb (rigctld on the home network).
//!
//! Thread: connects, every `poll_ms` reads frequency (`f`), mode (`m`) and power (`l RFPOWER` → `\power2mW`), sends
//! changes to the window as "cat" events. Tuning from the window (`F <Hz>`) — successive changes merged, at most every
//! 100 ms. No connection / error — a "lost" event and reconnecting every 3 s. Events:
//!   {type: "state", connected: true, freq_hz, mode, passband, power_w|null, rig}
//!   {type: "lost", error}   ·   {type: "off"} (CAT disabled in the settings)

use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use std::sync::Arc;
use tauri::Emitter;

#[derive(serde::Deserialize, Clone, Debug, PartialEq)]
pub struct CatCfg {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    pub poll_ms: u64,
    /// pause in turning (ms) after which the frequency goes to the radio — only the last one (like QLog: 250 ms debounce);
    /// with continuous turning at the latest every TUNE_MAX. rigctld in wfweb 0.9.5 sends EVERY "F" to the radio in order
    /// and behind ordinary reads (the browser replaces pending ones — addUnique), so many "F" = the radio steps through
    /// the intermediate frequencies
    #[serde(default = "tune_ms_default")]
    pub tune_ms: u64,
    /// radio clock set from the computer (UTC) — on connect and once a day, `\set_clock` in Hamlib's format; off by
    /// default: wfweb 0.9.6 handles set_clock wrongly (uchar instead of date and time) — a fix has been requested
    #[serde(default)]
    pub set_clock: bool,
    /// "local" — local time with the UTC offset (the radio then knows both local time and UTC), "utc" — UTC with offset
    /// 00:00 (tried on an IC-7300 with a fixed wfweb: "utc" → radio shows 16:00 at 17:00 in Poland)
    #[serde(default = "clock_mode_default")]
    pub clock_mode: String,
    /// longest transmission (s) — then `T 0` regardless of the window (a forgotten click does not transmit forever)
    #[serde(default = "ptt_max_default")]
    pub ptt_max_s: u64,
    /// CAT source: "rigctld" — a running rigctld at host:port (wfweb, a separate rigctld); "usb" — Log4Wave starts its own
    /// rigctld for a radio on a serial port (rigctld.rs): Hamlib model, port (COM5, /dev/ttyUSB0), speed (0 — model default)
    #[serde(default = "source_default")]
    pub source: String,
    #[serde(default)]
    pub model: u32,
    #[serde(default)]
    pub serial: String,
    #[serde(default)]
    pub baud: u32,
}

fn source_default() -> String {
    "rigctld".into()
}

/// Own rigctld ("usb" source) and the radio does not respond: rigctld accepts the connection and closes it at once without
/// printing anything (Hamlib 4.7.2 on Windows: FTDX-10 on a non-existent COM99 → "connection closed by the remote host") —
/// explained in plain words, with what to check; the original message in brackets.
fn usb_hint(c: &CatCfg, e: String) -> String {
    // both languages: rigctld.rs builds these messages with tr!
    if c.source != "usb"
        || e.contains("rigctld zakończył")
        || e.contains("rigctld exited")
        || e.contains("nie wybrano modelu")
        || e.contains("no radio model selected")
        || e.starts_with("radio nie odpowiada")
        || e.starts_with("the radio does not respond")
    {
        return e;
    }
    let serial = if c.serial.trim().is_empty() { "—" } else { c.serial.trim() };
    let baud = if c.baud > 0 { format!(", {} bd", c.baud) } else { String::new() };
    tr!(
        "the radio does not respond (model {} on {serial}{baud}) — check the port (Yaesu: \"Enhanced COM Port\"), the speed \
         as CAT RATE in the radio menu, whether the radio is on and whether another program holds the port [{e}]",
        "radio nie odpowiada (model {} na {serial}{baud}) — sprawdź port (Yaesu: „Enhanced COM Port”), prędkość jak CAT RATE w menu radia, \
         czy radio jest włączone i czy port nie jest zajęty przez inny program [{e}]",
        c.model
    )
}

fn ptt_max_default() -> u64 {
    120
}

fn clock_mode_default() -> String {
    "local".into()
}

/// Ratio 0..1 for `L RFPOWER` such that the radio (level 0–255) gets the level rounded UP, whether rigctld truncates
/// (wfweb: `static_cast<ushort>(x * 255)`) or rounds. Without this the radio set 4 W instead of 5 and 9 instead of 10
/// (0.05 × 255 = 12.75 → truncated 12 = 4.7 %, and the IC-7300 shows a truncated percentage). Margin of 0.3 step.
pub fn level_ratio(r: f64) -> f64 {
    let level = (r * 255.0 - 1e-9).ceil().clamp(0.0, 255.0);
    ((level + 0.3) / 255.0).min(1.0)
}

/// `\set_clock` argument in Hamlib's format: local time with offset (`+01`, `+05:30` for non-whole hours) or UTC `+00`.
pub fn clock_arg(mode: &str) -> String {
    if mode == "utc" {
        return chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3f+00").to_string();
    }
    let now = chrono::Local::now();
    let off = now.offset().local_minus_utc();
    let (sign, a) = if off < 0 { ('-', -off) } else { ('+', off) };
    let z = if a % 3600 == 0 { format!("{sign}{:02}", a / 3600) } else { format!("{sign}{:02}:{:02}", a / 3600, a % 3600 / 60) };
    format!("{}{z}", now.format("%Y-%m-%dT%H:%M:%S%.3f"))
}

fn tune_ms_default() -> u64 {
    250
}

/// with continuous turning the frequency goes to the radio at the latest this often
const TUNE_MAX: Duration = Duration::from_millis(1500);
/// after sending: the window shows the target, a read other than the target does not reach the window (wfweb overwrites its
/// memory with the radio's old value)
const SENT_HOLD: Duration = Duration::from_millis(3000);

/// radio power state read this often (wfweb: from memory — cheap)
const POWER_POLL: Duration = Duration::from_secs(2);

/// time for the tuning log (UTC, with milliseconds)
fn ts() -> String {
    chrono::Utc::now().format("%H:%M:%S%.3f").to_string()
}

pub enum Cmd {
    Config(CatCfg),
    SetFreq(u64),
    SetMode(String),
    /// power in watts ("100 W" from the radio bar) — `\mW2power` converts it to 0..1, then `L RFPOWER`
    SetPower(f64),
    /// transmit (knob press / click on the dial) — `T 1` / `T 0`, with priority over tuning
    SetPtt(bool),
    /// radio power (the radio can be switched on through wfweb) — `\set_powerstat 1/0`
    SetPowerstat(bool),
    /// connect again with the same settings (radio bar menu): drops the connection, our own rigctld is restarted
    Reconnect,
}

pub struct Cat {
    pub tx: mpsc::Sender<Cmd>,
}

struct Conn {
    rd: BufReader<TcpStream>,
    wr: TcpStream,
}

impl Conn {
    fn open(cfg: &CatCfg) -> Result<Conn, String> {
        let addr = (cfg.host.as_str(), cfg.port)
            .to_socket_addrs()
            .map_err(|e| tr!("address {}:{}: {e}", "adres {}:{}: {e}", cfg.host, cfg.port))?
            .next()
            .ok_or_else(|| tr!("address {}:{} — not found", "adres {}:{} — nie znaleziono", cfg.host, cfg.port))?;
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| tr!("connection to {addr}: {e}", "połączenie z {addr}: {e}"))?;
        s.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
        s.set_write_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
        let _ = s.set_nodelay(true);
        let wr = s.try_clone().map_err(|e| e.to_string())?;
        Ok(Conn { rd: BufReader::new(s), wr })
    }

    fn line(&mut self) -> Result<String, String> {
        let mut l = String::new();
        let n = self.rd.read_line(&mut l).map_err(|e| tr!("reading from rigctld: {e}", "odczyt z rigctld: {e}"))?;
        if n == 0 {
            return Err(tr!("rigctld closed the connection", "rigctld zamknął połączenie"));
        }
        Ok(l.trim_end_matches(['\r', '\n']).to_string())
    }

    /// Discards leftovers of previous replies — rigctld in wfview (wfweb) adds "RPRT 0" after some commands (e.g. after
    /// `\power2mW`), which Hamlib does not do; without this the following replies got out of step.
    fn drain(&mut self) {
        let n = self.rd.buffer().len();
        if n > 0 {
            self.rd.consume(n);
        }
        if self.wr.set_nonblocking(true).is_ok() {
            let mut buf = [0u8; 4096];
            while let Ok(k) = self.rd.get_mut().read(&mut buf) {
                if k == 0 {
                    break;
                }
            }
            let _ = self.wr.set_nonblocking(false);
        }
    }

    /// Command and `lines` lines of reply; "RPRT -n" instead of a value = error.
    fn ask(&mut self, cmd: &str, lines: usize) -> Result<Vec<String>, String> {
        self.drain();
        self.wr.write_all(format!("{cmd}\n").as_bytes()).map_err(|e| tr!("writing to rigctld: {e}", "zapis do rigctld: {e}"))?;
        let first = self.line()?;
        if let Some(code) = first.strip_prefix("RPRT ") {
            if code.trim() != "0" || lines > 0 {
                return Err(format!("rigctld: {cmd} → RPRT {code}"));
            }
            return Ok(vec![]);
        }
        let mut out = vec![first];
        for _ in 1..lines {
            out.push(self.line()?);
        }
        Ok(out)
    }

    fn set(&mut self, cmd: &str) -> Result<(), String> {
        self.ask(cmd, 0).map(|_| ())
    }

    /// Radio name from `\dump_caps` (manufacturer + model); the reply ends with "RPRT 0".
    fn rig_name(&mut self) -> String {
        self.drain();
        if self.wr.write_all(b"\\dump_caps\n").is_err() {
            return String::new();
        }
        let (mut mfg, mut model) = (String::new(), String::new());
        for _ in 0..2000 {
            let Ok(l) = self.line() else { break };
            if l.starts_with("RPRT") {
                break;
            }
            // Hamlib: "Model name:", wfview: "Model Name:"
            let low = l.to_ascii_lowercase();
            if low.starts_with("model name:") {
                model = l[11..].trim().to_string();
            } else if low.starts_with("mfg name:") {
                mfg = l[9..].trim().to_string();
            }
        }
        format!("{mfg} {model}").trim().to_string()
    }

    /// Transmit ranges of the radio from `\dump_state` (so the bands can come from the radio): after the protocol version,
    /// model and region — receive ranges up to "0 0 0 0 0 0 0", then transmit ranges up to the same kind of line. Ranges
    /// wider than 10 MHz are skipped (wfweb for the IC-7300 lists a general 0.03–74.8 MHz next to the bands). wfweb does not
    /// terminate the reply ("done" only exists in Hamlib 4) — read until a short pause, then discard the rest.
    fn tx_ranges(&mut self) -> Vec<(f64, f64)> {
        self.drain();
        if self.wr.write_all(b"\\dump_state\n").is_err() {
            return Vec::new();
        }
        let (mut out, mut zeros, mut n) = (Vec::new(), 0, 0);
        let _ = self.wr.set_read_timeout(Some(Duration::from_millis(400)));
        while let Ok(l) = self.line() {
            n += 1;
            if l.starts_with("RPRT") || l.trim() == "done" || n > 500 {
                break;
            }
            if n <= 3 {
                continue;
            }
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() >= 7 && f.iter().all(|x| *x == "0") {
                zeros += 1;
                if zeros == 2 {
                    break;
                }
                continue;
            }
            if zeros == 1 && f.len() >= 7 {
                if let (Ok(a), Ok(b)) = (f[0].parse::<f64>(), f[1].parse::<f64>()) {
                    if b > a && b - a <= 10e6 {
                        out.push((a, b));
                    }
                }
            }
        }
        // rest of the reply (tuning steps, filters, …) — until a short pause, so it does not end up in the next query
        while let Ok(l) = self.line() {
            n += 1;
            if l.starts_with("RPRT") || l.trim() == "done" || n > 500 {
                break;
            }
        }
        let _ = self.wr.set_read_timeout(Some(Duration::from_secs(2)));
        self.drain();
        out
    }
}

#[derive(PartialEq, Clone)]
struct State {
    freq_hz: u64,
    mode: String,
    passband: i64,
    power_w: Option<f64>,
    /// power setting 0..1 from `l RFPOWER`
    power_ratio: Option<f64>,
    /// the radio is transmitting (`t`) — also when the microphone, WSJT-X or wfweb started it, not the logger
    ptt: Option<bool>,
}

fn read_state(c: &mut Conn) -> Result<State, String> {
    let f = c.ask("f", 1)?;
    let freq_hz = f[0].trim().parse::<f64>().map_err(|_| tr!("rigctld: bad frequency \"{}\"", "rigctld: zła częstotliwość „{}”", f[0]))? as u64;
    let m = c.ask("m", 2)?;
    let mode = m[0].trim().to_string();
    let passband = m[1].trim().parse().unwrap_or(0);
    // power: not every radio / rigctld reports it — missing is not a connection error
    let power_ratio = c.ask("l RFPOWER", 1).ok().and_then(|v| v[0].trim().parse::<f64>().ok());
    let power_w = power_ratio
        .and_then(|p| c.ask(&format!("\\power2mW {p} {freq_hz} {mode}"), 1).ok())
        .and_then(|v| v[0].trim().parse::<f64>().ok())
        .map(|mw| (mw / 1000.0 * 10.0).round() / 10.0);
    // transmit state — not every radio / rigctld reports it; missing is not a connection error
    let ptt = c.ask("t", 1).ok().and_then(|v| v[0].trim().parse::<i32>().ok()).map(|x| x != 0);
    Ok(State { freq_hz, mode, passband, power_w, power_ratio, ptt })
}

/// CAT thread; the configuration comes from the window (`cat_config`) — until then it does nothing.
pub fn start(app: tauri::AppHandle) -> Cat {
    start_with(Arc::new(move |v| {
        let _ = app.emit("cat", v);
    }))
}

/// The same with any event receiver (command line: `logger --cat …`, tests).
pub fn start_with(emit_fn: Arc<dyn Fn(serde_json::Value) + Send + Sync>) -> Cat {
    let (tx, rx) = mpsc::channel::<Cmd>();
    std::thread::spawn(move || {
        let emit = |v: serde_json::Value| emit_fn(v);
        let mut cfg: Option<CatCfg> = None;
        let mut conn: Option<Conn> = None;
        let mut rig = String::new();
        let mut tx_ranges: Vec<(f64, f64)> = Vec::new();
        let mut last: Option<State> = None;
        let mut last_err = String::new();
        let mut next_try = Instant::now();
        let mut pending_freq: Option<u64> = None;
        let mut pending_mode: Option<String> = None;
        let mut pending_power: Option<f64> = None;
        // turning: last request and start of the series (for debounce and TUNE_MAX)
        let mut last_req = Instant::now();
        let mut first_req: Option<Instant> = None;
        // one "F" in flight: the next only after confirmation — TWO matching "f" reads ≥ 300 ms apart (the first is often
        // just an echo of wfweb's memory) — or after SENT_HOLD; (target, sent at, first matching read)
        let mut awaiting: Option<(u64, Instant, Option<Instant>)> = None;
        // last sent: for SENT_HOLD a read other than it does NOT reach the window — otherwise the window went back to the old
        // one, the next wheel step counted from it and sent the radio back (it sometimes jumped to the previous frequency)
        let mut sent: Option<(u64, Instant)> = None;
        // when to set the radio clock (after connecting, then daily)
        let mut clock_due: Option<Instant> = None;
        let mut last_emit = Instant::now();
        // last power read: (ratio 0..1, watts) — fallback for conversion when rigctld has no \mW2power
        let mut last_power: Option<(f64, f64)> = None;
        // transmit: since when (the logger sent `T 1`) and the command to send; kept when the connection is lost — after it
        // comes back, `T 0` first
        let mut ptt_on: Option<Instant> = None;
        let mut pending_ptt: Option<bool> = None;
        // radio power: wfweb answers `\get_powerstat` when the radio is off, while `f` still returns its memory — without
        // this a switched-off radio is not visible. Read every POWER_POLL; rigctld without this command — we stop asking.
        let mut powerstat: Option<bool> = None;
        let mut powerstat_ok = true;
        let mut powerstat_at = Instant::now() - POWER_POLL;
        let mut pending_powerstat: Option<bool> = None;
        // port of our own rigctld ("usb" source) — to the window: a hint for WSJT-X ("Hamlib NET rigctl", 127.0.0.1:port)
        let mut own_port: u16 = 0;
        loop {
            let wait = Duration::from_millis(cfg.as_ref().map_or(1000, |c| c.poll_ms.clamp(100, 10_000)));
            // commands from the window; tuning — only the newest value
            // turning — fast (debounce); waiting for confirmation — read every 150 ms; otherwise every poll_ms
            let first = if pending_freq.is_some() {
                rx.recv_timeout(Duration::from_millis(30))
            } else if awaiting.is_some() {
                rx.recv_timeout(Duration::from_millis(150))
            } else {
                rx.recv_timeout(wait)
            };
            let mut cmds: Vec<Cmd> = Vec::new();
            match first {
                Ok(c) => cmds.push(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(c) = rx.try_recv() {
                cmds.push(c);
            }
            for c in cmds {
                // new settings, or the same ones again on request (Reconnect) — the connection starts from scratch
                let restart = match &c {
                    Cmd::Config(n) => cfg.as_ref() != Some(n),
                    Cmd::Reconnect => cfg.is_some(),
                    _ => false,
                };
                if restart {
                    // while transmitting — first end the transmission on the old connection
                    if ptt_on.is_some() {
                        let ok = conn.as_mut().map(|k| k.set("T 0").is_ok()).unwrap_or(false);
                        eprintln!("{} CAT: transmission stopped by a settings change or reconnect ({})", ts(), if ok { "T 0" } else { "T 0 FAILED" });
                        emit(json!({"type": "ptt", "on": false, "reason": "config", "ok": ok}));
                        ptt_on = None;
                        pending_ptt = None;
                    }
                    conn = None;
                    last = None;
                    awaiting = None;
                    sent = None;
                    powerstat = None;
                    powerstat_ok = true;
                    last_err.clear();
                    next_try = Instant::now();
                }
                match c {
                    Cmd::Reconnect => {
                        if restart {
                            eprintln!("{} CAT: reconnecting (radio bar menu)", ts());
                            crate::rigctld::stop();   // our own rigctld ("usb" source) is started again below
                            own_port = 0;
                        }
                    }
                    Cmd::Config(n) => {
                        if restart {
                            if !n.enabled {
                                emit(json!({"type": "off"}));
                            }
                            cfg = Some(n);
                        }
                    }
                    Cmd::SetFreq(hz) => {
                        pending_freq = Some(hz);
                        last_req = Instant::now();
                        first_req.get_or_insert(last_req);
                    }
                    Cmd::SetMode(m) => pending_mode = Some(m),
                    Cmd::SetPower(w) => pending_power = Some(w),
                    Cmd::SetPtt(on) => pending_ptt = Some(on),
                    Cmd::SetPowerstat(on) => pending_powerstat = Some(on),
                }
            }
            let Some(mut c) = cfg.clone() else { continue };
            if !c.enabled || c.source != "usb" {
                crate::rigctld::stop();   // own rigctld only with the "usb" source
                own_port = 0;
            }
            if !c.enabled {
                conn = None;
                pending_freq = None;
                pending_mode = None;
                continue;
            }
            if conn.is_none() {
                if Instant::now() < next_try {
                    continue;
                }
                if c.source == "usb" {
                    // own rigctld (started when needed — also after it exited, e.g. radio disconnected)
                    let p = crate::rigctld::Params { model: c.model, serial: c.serial.clone(), baud: c.baud };
                    match crate::rigctld::ensure(&p) {
                        Ok(port) => {
                            c.host = "127.0.0.1".into();
                            c.port = port;
                            own_port = port;
                        }
                        Err(e) => {
                            if e != last_err {
                                eprintln!("CAT: {e}");
                                emit(json!({"type": "lost", "error": e}));
                                last_err = e;
                            }
                            next_try = Instant::now() + Duration::from_secs(5);
                            continue;
                        }
                    }
                }
                match Conn::open(&c) {
                    Ok(mut k) => {
                        rig = k.rig_name();
                        tx_ranges = k.tx_ranges();
                        // when retrying after an error (radio not responding) no log entry every 3 s; only a successful read
                        // clears the error
                        if last_err.is_empty() {
                            eprintln!("CAT: connected to {}:{} ({rig}; transmit ranges: {})", c.host, c.port, tx_ranges.len());
                        }
                        clock_due = c.set_clock.then(Instant::now);
                        conn = Some(k);
                    }
                    Err(e) => {
                        if e != last_err {
                            eprintln!("CAT: {e}");
                            emit(json!({"type": "lost", "error": e}));
                            last_err = e;
                        }
                        next_try = Instant::now() + Duration::from_secs(3);
                        continue;
                    }
                }
            }
            let k = conn.as_mut().unwrap();
            // transmit time limit — on the program side, regardless of the window
            if let Some(t0) = ptt_on {
                if t0.elapsed() >= Duration::from_secs(c.ptt_max_s.clamp(5, 3600)) && pending_ptt != Some(false) {
                    eprintln!("{} CAT: transmission stopped after {} s (limit)", ts(), c.ptt_max_s);
                    emit(json!({"type": "ptt", "on": false, "reason": "timeout", "ok": true}));
                    pending_ptt = Some(false);
                }
            }
            let r: Result<(), String> = (|| {
                if let Some(on) = pending_ptt {
                    k.set(if on { "T 1" } else { "T 0" })?;
                    pending_ptt = None;
                    ptt_on = if on { Some(Instant::now()) } else { None };
                    eprintln!("{} CAT: {}", ts(), if on { "TRANSMIT — T 1" } else { "receive — T 0" });
                    emit(json!({"type": "ptt", "on": on, "ok": true}));
                }
                if let Some(on) = pending_powerstat.take() {
                    if !on && ptt_on.is_some() {
                        let e = tr!("not switching the radio off while transmitting", "w czasie nadawania radia nie wyłączam");
                        emit(json!({"type": "power", "on": powerstat, "error": e}));
                    } else {
                        match k.set(&format!("\\set_powerstat {}", on as u8)) {
                            Ok(()) => {
                                eprintln!("{} CAT: radio {}", ts(), if on { "switching on — \\set_powerstat 1" } else { "switching off — \\set_powerstat 0" });
                                emit(json!({"type": "power", "on": powerstat, "pending": on}));
                            }
                            Err(e) => emit(json!({"type": "power", "on": powerstat, "error": e})),
                        }
                        powerstat_at = Instant::now() - POWER_POLL + Duration::from_millis(800); // check soon
                    }
                }
                if powerstat_ok && powerstat_at.elapsed() >= POWER_POLL {
                    powerstat_at = Instant::now();
                    match k.ask("\\get_powerstat", 1) {
                        Ok(v) => {
                            let on = v[0].trim() != "0";
                            if powerstat != Some(on) {
                                eprintln!("{} CAT: radio {}", ts(), if on { "on" } else { "off" });
                                powerstat = Some(on);
                                emit(json!({"type": "power", "on": on}));
                            }
                        }
                        // rigctld without \get_powerstat (RPRT …) — stop asking; a dropped connection — as for any read
                        Err(e) if e.contains("RPRT") => {
                            powerstat_ok = false;
                            emit(json!({"type": "power", "on": null, "unsupported": true}));
                        }
                        Err(e) => return Err(e),
                    }
                }
                if let Some((hz, t, first_ok)) = awaiting {
                    let f = k.ask("f", 1)?;
                    let now = f[0].trim().parse::<f64>().map(|x| x as u64).unwrap_or(0);
                    // tuning log (log4wave.log): whether and after how many ms the radio confirmed — diagnosing wfweb's queue
                    if now.abs_diff(hz) <= 10 {
                        match first_ok {
                            Some(f1) if f1.elapsed() >= Duration::from_millis(300) => {
                                eprintln!("{} CAT: F {hz} confirmed (2 matching reads) after {} ms", ts(), t.elapsed().as_millis());
                                awaiting = None;
                            }
                            Some(_) => return Ok(()),
                            None => {
                                awaiting = Some((hz, t, Some(Instant::now())));
                                return Ok(());
                            }
                        }
                    } else if t.elapsed() > SENT_HOLD {
                        eprintln!("{} CAT: F {hz} NOT confirmed after {} ms — the radio reports {now}", ts(), t.elapsed().as_millis());
                        awaiting = None;
                    } else {
                        if first_ok.is_some() {
                            eprintln!("{} CAT: F {hz} — read is old again ({now}) after {} ms", ts(), t.elapsed().as_millis());
                        }
                        awaiting = Some((hz, t, None));
                        return Ok(()); // radio not retuned yet — new requests wait (only the newest is kept)
                    }
                }
                // radio already on this frequency — nothing to send (otherwise the "confirmation" would come at once)
                if pending_freq.is_some() && last.as_ref().map(|s| s.freq_hz) == pending_freq {
                    pending_freq = None;
                }
                if let Some(hz) = pending_freq {
                    // after a pause in turning (tune_ms), and with continuous turning at the latest every TUNE_MAX
                    let pause = last_req.elapsed() >= Duration::from_millis(c.tune_ms.clamp(50, 5000));
                    if pause || first_req.is_some_and(|f| f.elapsed() >= TUNE_MAX) {
                        let t0 = Instant::now();
                        k.set(&format!("F {hz}"))?;
                        eprintln!("{} CAT: F {hz} sent (rigctld replied after {} ms)", ts(), t0.elapsed().as_millis());
                        pending_freq = None;
                        first_req = None;
                        awaiting = Some((hz, t0, None));
                        sent = Some((hz, t0));
                    }
                }
                if c.set_clock && clock_due.is_some_and(|t| Instant::now() >= t) && pending_freq.is_none() && awaiting.is_none() {
                    use chrono::Timelike;
                    let now = chrono::Utc::now();
                    // the radio keeps only HH:MM (no seconds) — send in the first second of the minute, otherwise up to 59 s
                    // late; LOG4WAVE_CLOCK_NOW=1 — at once (tests)
                    let late_ms = now.second() as u64 * 1000 + now.timestamp_subsec_millis() as u64;
                    if late_ms > 800 && std::env::var("LOG4WAVE_CLOCK_NOW").is_err() {
                        clock_due = Some(Instant::now() + Duration::from_millis(60_000 - late_ms));
                    } else {
                        let arg = clock_arg(&c.clock_mode);
                        let res = k.set(&format!("\\set_clock {arg}"));
                        clock_due = Some(Instant::now() + Duration::from_secs(24 * 3600));
                        // check: \get_clock (wfweb may return RPRT -5 the first time — the value has only been requested)
                        let mut check: Option<String> = None;
                        if res.is_ok() {
                            for _ in 0..3 {
                                std::thread::sleep(Duration::from_millis(400));
                                if let Ok(v) = k.ask("\\get_clock", 1) {
                                    check = v.into_iter().next();
                                    break;
                                }
                            }
                        }
                        // HH:MM matches the computer's UTC (±1 min)
                        let verified = check.as_deref().and_then(|c| {
                            let i = c.find('T')?;
                            let (h, m): (u32, u32) = (c.get(i + 1..i + 3)?.parse().ok()?, c.get(i + 4..i + 6)?.parse().ok()?);
                            let off: i64 = c.get(c.rfind(['+', '-']).filter(|&j| j > i)?..).and_then(|z| z.get(..3)).and_then(|z| z.parse().ok()).unwrap_or(0);
                            let radio = (h as i64 * 60 + m as i64 - off * 60).rem_euclid(1440);
                            let pc = chrono::Utc::now();
                            let pcm = pc.hour() as i64 * 60 + pc.minute() as i64;
                            Some((radio - pcm).rem_euclid(1440).min((pcm - radio).rem_euclid(1440)) <= 1)
                        });
                        match &res {
                            Ok(()) => eprintln!("{} CAT: radio clock set: {arg}; read back: {}", ts(), check.as_deref().unwrap_or("—")),
                            Err(e) => eprintln!("{} CAT: radio clock NOT set ({arg}): {e}", ts()),
                        }
                        emit(json!({"type": "clock", "ok": res.is_ok(), "error": res.err(), "at": now.to_rfc3339(), "read": check, "verified": verified}));
                    }
                }
                if let Some(w) = pending_power {
                    if pending_freq.is_none() && awaiting.is_none() {
                        pending_power = None;
                        let (f, m) = last.as_ref().map(|s| (s.freq_hz, s.mode.clone())).unwrap_or((0, "USB".into()));
                        // 0..1 from watts: \mW2power (Hamlib and wfweb); without it — from the last read (ratio / watts)
                        let mw = (w * 1000.0).round() as i64;
                        let ratio = k.ask(&format!("\\mW2power {mw} {f} {m}"), 1).ok()
                            .and_then(|v| v[0].trim().parse::<f64>().ok())
                            .or_else(|| last_power.and_then(|(p, pw)| (pw > 0.0).then(|| w * p / pw)))
                            .ok_or_else(|| {
                                tr!(
                                    "cannot convert {w} W to a radio setting (no \\mW2power and no power read)",
                                    "nie umiem przeliczyć {w} W na ustawienie radia (brak \\mW2power i odczytu mocy)"
                                )
                            })?
                            .clamp(0.0, 1.0);
                        let ratio = level_ratio(ratio);
                        k.set(&format!("L RFPOWER {ratio:.4}"))?;
                        eprintln!("{} CAT: power {w} W → L RFPOWER {ratio:.4}", ts());
                    }
                }
                if let Some(m) = pending_mode.take() {
                    k.set(&format!("M {m} 0"))?;
                    eprintln!("{} CAT: M {m} sent", ts());
                }
                if pending_freq.is_some() || awaiting.is_some() {
                    return Ok(()); // while the knob is turning — read after the last change
                }
                let mut s = read_state(k)?;
                if !last_err.is_empty() {
                    eprintln!("CAT: radio responds ({rig})");
                    last_err.clear();
                }
                if let (Some(p), Some(w)) = (s.power_ratio, s.power_w) {
                    last_power = Some((p, w));
                }
                if let Some((hz, t)) = sent {
                    if s.freq_hz.abs_diff(hz) > 10 {
                        if t.elapsed() < SENT_HOLD {
                            eprintln!("{} CAT: read {} ≠ sent {hz} ({} ms after sending) — the window keeps {hz}", ts(), s.freq_hz, t.elapsed().as_millis());
                            s.freq_hz = hz;
                        } else {
                            eprintln!("{} CAT: read {} ≠ sent {hz} after {} ms — accepted (radio retuned otherwise?)", ts(), s.freq_hz, t.elapsed().as_millis());
                            sent = None;
                        }
                    } else if t.elapsed() >= SENT_HOLD {
                        sent = None;
                    }
                }
                if last.as_ref() != Some(&s) || last_emit.elapsed() > Duration::from_secs(5) {
                    emit(json!({"type": "state", "connected": true, "freq_hz": s.freq_hz, "mode": s.mode, "passband": s.passband,
                                "power_w": s.power_w, "rig": rig, "tx_ranges": tx_ranges, "ptt_rig": s.ptt, "rig_port": own_port}));
                    last = Some(s);
                    last_emit = Instant::now();
                }
                Ok(())
            })();
            // RPRT -20 = Hamlib RIG_EPOWER ("Rig not powered on"): wfweb with the fix from 5.12 refuses changes while the radio
            // is off (before, it accepted them and the radio carried them out after switching on). The connection is fine —
            // the change is dropped and the window learns that the radio is off (no tuning, no transmitting there).
            let r = match r {
                Err(e) if e.ends_with("RPRT -20") => {
                    eprintln!("{} CAT: radio not powered on — change dropped ({e})", ts());
                    pending_freq = None;
                    first_req = None;
                    pending_mode = None;
                    pending_power = None;
                    awaiting = None;
                    sent = None;
                    // a radio that is off does not transmit — also forget our transmit state (otherwise the time limit would
                    // keep sending "T 0", refused again)
                    let was_tx = ptt_on.take().is_some() | (pending_ptt.take() == Some(true));
                    if was_tx {
                        emit(json!({"type": "ptt", "on": false, "reason": "rig_off", "ok": false}));
                    }
                    if powerstat != Some(false) {
                        eprintln!("{} CAT: radio off", ts());
                        powerstat = Some(false);
                    }
                    emit(json!({"type": "power", "on": false, "refused": true}));
                    powerstat_at = Instant::now();
                    Ok(())
                }
                other => other,
            };
            if let Err(e) = r {
                let e = usb_hint(&c, e);
                if e != last_err {
                    eprintln!("CAT: {e}");   // radio not responding every 3 s — log it once, not over and over
                }
                emit(json!({"type": "lost", "error": e}));
                // transmitting when the connection drops: the radio may keep transmitting — `T 0` first once it is back
                if ptt_on.is_some() || pending_ptt == Some(true) {
                    pending_ptt = Some(false);
                    emit(json!({"type": "ptt", "on": false, "reason": "lost", "ok": false}));
                }
                last_err = e;
                conn = None;
                last = None;
                awaiting = None;
                next_try = Instant::now() + Duration::from_secs(3);
            }
        }
    });
    Cat { tx }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_level() {
        // like the IC-7300: percent = level / 255 × 100 truncated; wfweb's rigctld truncates, Hamlib rounds — both must give
        // the chosen watts
        for w in [5.0, 10.0, 20.0, 25.0, 30.0, 50.0, 75.0, 100.0, 1.0, 12.5] {
            let q: f64 = format!("{:.4}", level_ratio(w / 100.0)).parse().unwrap();   // as in the command
            for level in [(q * 255.0).trunc(), (q * 255.0).round()] {
                let shown = (level / 255.0 * 100.0 + 1e-9).floor();
                assert_eq!(shown, w.floor(), "{w} W: ratio {q}, level {level}");
            }
        }
        assert_eq!(level_ratio(1.0), 1.0);
        assert_eq!(level_ratio(0.0), 0.3 / 255.0);
    }

    #[test]
    fn clock_argument() {
        let u = clock_arg("utc");
        assert!(u.ends_with("+00") && u.len() == "2026-11-24T14:40:05.123+00".len(), "{u}");
        let l = clock_arg("local");
        let z = &l[23..];
        assert!(l.as_bytes()[10] == b'T' && (z.starts_with('+') || z.starts_with('-')) && (z.len() == 3 || z.len() == 6), "{l}");
    }
}
