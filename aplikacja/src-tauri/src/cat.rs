//! CAT przez rigctld (krok 4, 21.11.2026) — protokół tekstowy Hamlib NET po TCP, bez linkowania Hamliba (konflikt
//! 4.5.5 / 4.7.3 w systemie Marka). Sprawdzane na IC-7300 przez wfweb (rigctld w sieci domowej).
//!
//! Wątek: łączy się, co `poll_ms` czyta częstotliwość (`f`), emisję (`m`) i moc (`l RFPOWER` → `\power2mW`), zmiany
//! wysyła do okna zdarzeniem „cat”. Strojenie z okna (`F <Hz>`) — kolejne zmiany łączone, najwyżej co 100 ms.
//! Brak połączenia / błąd — zdarzenie „lost” i ponowne łączenie co 3 s. Zdarzenia:
//!   {type: "state", connected: true, freq_hz, mode, passband, power_w|null, rig}
//!   {type: "lost", error}   ·   {type: "off"} (CAT wyłączony w ustawieniach)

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
    /// przerwa w kręceniu (ms), po której częstotliwość idzie do radia — tylko ostatnia (jak QLog: debounce 250 ms); przy
    /// ciągłym kręceniu najpóźniej co TUNE_MAX. rigctld w wfweb 0.9.5 wysyła do radia KAŻDE „F” po kolei i za zwykłymi
    /// odczytami (przeglądarka zastępuje oczekujące — addUnique), więc wiele „F” = radio idzie przez pośrednie (24.11)
    #[serde(default = "tune_ms_default")]
    pub tune_ms: u64,
    /// zegar radia według komputera (UTC) — przy połączeniu i raz na dobę, `\set_clock` w formacie Hamliba (24.11, Marek);
    /// domyślnie wyłączone: wfweb 0.9.6 źle obsługuje set_clock (uchar zamiast daty i czasu) — poprawka zlecona radio-rpi
    #[serde(default)]
    pub set_clock: bool,
    /// „local” — czas lokalny z przesunięciem UTC (radio zna wtedy i lokalny, i UTC), „utc” — UTC z przesunięciem 00:00
    /// (24.11, decyzja Marka; próba na IC-7300 z poprawionym wfweb: „utc” → radio 16:00 przy 17:00 w Polsce)
    #[serde(default = "clock_mode_default")]
    pub clock_mode: String,
    /// najdłuższe nadawanie (s) — potem `T 0` niezależnie od okna (zapomniane kliknięcie nie nadaje bez końca)
    #[serde(default = "ptt_max_default")]
    pub ptt_max_s: u64,
    /// skąd CAT (1.12): „rigctld” — działający rigctld pod host:port (wfweb, osobny rigctld); „usb” — Log4Wave uruchamia własny
    /// rigctld do radia na porcie szeregowym (rigctld.rs): model z Hamliba, port (COM5, /dev/ttyUSB0), prędkość (0 — domyślna modelu)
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

/// Własny rigctld (źródło „usb”), a radio nie odpowiada: rigctld przyjmuje połączenie i od razu je zamyka, nic nie wypisując
/// (Hamlib 4.7.2 na Windows, 1.12: FTDX-10 na nieistniejącym COM99 → „połączenie zamknięte przez zdalnego hosta”) — po ludzku,
/// z tym, co sprawdzić; oryginalny komunikat w nawiasie.
fn usb_hint(c: &CatCfg, e: String) -> String {
    if c.source != "usb" || e.contains("rigctld zakończył") || e.contains("nie wybrano modelu") || e.starts_with("radio nie odpowiada") {
        return e;
    }
    format!(
        "radio nie odpowiada (model {} na {}{}) — sprawdź port (Yaesu: „Enhanced COM Port”), prędkość jak CAT RATE w menu radia, \
         czy radio jest włączone i czy port nie jest zajęty przez inny program [{e}]",
        c.model,
        if c.serial.trim().is_empty() { "—" } else { c.serial.trim() },
        if c.baud > 0 { format!(", {} bd", c.baud) } else { String::new() }
    )
}

fn ptt_max_default() -> u64 {
    120
}

fn clock_mode_default() -> String {
    "local".into()
}

/// Argument `\set_clock` w formacie Hamliba: czas lokalny z przesunięciem (`+01`, przy niepełnych godzinach `+05:30`) albo UTC `+00`.
/// Ułamek 0..1 do `L RFPOWER` tak, żeby radio (poziom 0–255) dostało poziom zaokrąglony W GÓRĘ, niezależnie od tego, czy
/// rigctld obcina (wfweb: `static_cast<ushort>(x * 255)`), czy zaokrągla. 24.11, Marek: zamiast 5 W radio 4, zamiast 10 — 9
/// (0,05 × 255 = 12,75 → obcięte 12 = 4,7 %, a IC-7300 pokazuje procent obcięty). Zapas 0,3 kroku.
pub fn level_ratio(r: f64) -> f64 {
    let level = (r * 255.0 - 1e-9).ceil().clamp(0.0, 255.0);
    ((level + 0.3) / 255.0).min(1.0)
}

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

/// przy ciągłym kręceniu częstotliwość idzie do radia najpóźniej co tyle
const TUNE_MAX: Duration = Duration::from_millis(1500);
/// po wysłaniu: okno pokazuje cel, odczyt inny niż cel nie trafia do okna (wfweb nadpisuje pamięć starą wartością radia)
const SENT_HOLD: Duration = Duration::from_millis(3000);

/// odczyt stanu zasilania radia co tyle (wfweb: z pamięci — tanio)
const POWER_POLL: Duration = Duration::from_secs(2);

/// czas do dziennika strojenia (UTC, z milisekundami)
fn ts() -> String {
    chrono::Utc::now().format("%H:%M:%S%.3f").to_string()
}

pub enum Cmd {
    Config(CatCfg),
    SetFreq(u64),
    SetMode(String),
    /// moc w watach (24.11, Marek: „100 W” z paska radia) — `\mW2power` przelicza na 0..1, potem `L RFPOWER`
    SetPower(f64),
    /// nadawanie (25.11, Marek: wciśnięcie pokrętła / klik w gałkę) — `T 1` / `T 0`, z pierwszeństwem przed strojeniem
    SetPtt(bool),
    /// zasilanie radia (25.11, Marek: „radio da się włączać przez wfweb”) — `\set_powerstat 1/0`
    SetPowerstat(bool),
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
            .map_err(|e| format!("adres {}:{}: {e}", cfg.host, cfg.port))?
            .next()
            .ok_or_else(|| format!("adres {}:{} — nie znaleziono", cfg.host, cfg.port))?;
        let s = TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| format!("połączenie z {addr}: {e}"))?;
        s.set_read_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
        s.set_write_timeout(Some(Duration::from_secs(2))).map_err(|e| e.to_string())?;
        let _ = s.set_nodelay(true);
        let wr = s.try_clone().map_err(|e| e.to_string())?;
        Ok(Conn { rd: BufReader::new(s), wr })
    }

    fn line(&mut self) -> Result<String, String> {
        let mut l = String::new();
        let n = self.rd.read_line(&mut l).map_err(|e| format!("odczyt z rigctld: {e}"))?;
        if n == 0 {
            return Err("rigctld zamknął połączenie".into());
        }
        Ok(l.trim_end_matches(['\r', '\n']).to_string())
    }

    /// Resztki poprzednich odpowiedzi do kosza — rigctld w wfview (wfweb na malince) po niektórych poleceniach dokłada
    /// „RPRT 0” (np. po `\power2mW`), czego Hamlib nie robi; bez tego kolejne odpowiedzi się rozjeżdżały (21.11).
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

    /// Polecenie i `lines` wierszy odpowiedzi; „RPRT -n” zamiast wartości = błąd.
    fn ask(&mut self, cmd: &str, lines: usize) -> Result<Vec<String>, String> {
        self.drain();
        self.wr.write_all(format!("{cmd}\n").as_bytes()).map_err(|e| format!("zapis do rigctld: {e}"))?;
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

    /// Nazwa radia z `\dump_caps` (producent + model), odpowiedź kończy „RPRT 0”.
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
            // Hamlib: „Model name:”, wfview: „Model Name:”
            let low = l.to_ascii_lowercase();
            if low.starts_with("model name:") {
                model = l[11..].trim().to_string();
            } else if low.starts_with("mfg name:") {
                mfg = l[9..].trim().to_string();
            }
        }
        format!("{mfg} {model}").trim().to_string()
    }

    /// Zakresy nadawania radia z `\dump_state` (27.11, Marek: „pasma też mogłoby brać z radia”): po wersji protokołu, modelu
    /// i regionie — zakresy odbioru do „0 0 0 0 0 0 0”, potem zakresy nadawania do takiego samego wiersza. Zakresy szersze niż
    /// 10 MHz pominięte (wfweb dla IC-7300 podaje obok pasm ogólny 0,03–74,8 MHz). wfweb nie kończy odpowiedzi („done” jest
    /// dopiero w Hamlibie 4) — czytanie do krótkiej przerwy, potem reszta do kosza.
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
        // reszta odpowiedzi (kroki strojenia, filtry, …) — do krótkiej przerwy, żeby nie trafiła do następnego pytania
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
    /// ustawienie mocy 0..1 z `l RFPOWER`
    power_ratio: Option<f64>,
    /// radio nadaje (`t`) — także gdy nadawanie włączył mikrofon, WSJT-X albo wfweb, nie logger (29.11, Marek)
    ptt: Option<bool>,
}

fn read_state(c: &mut Conn) -> Result<State, String> {
    let f = c.ask("f", 1)?;
    let freq_hz = f[0].trim().parse::<f64>().map_err(|_| format!("rigctld: zła częstotliwość „{}”", f[0]))? as u64;
    let m = c.ask("m", 2)?;
    let mode = m[0].trim().to_string();
    let passband = m[1].trim().parse().unwrap_or(0);
    // moc: nie każde radio / rigctld ją podaje — brak to nie błąd połączenia
    let power_ratio = c.ask("l RFPOWER", 1).ok().and_then(|v| v[0].trim().parse::<f64>().ok());
    let power_w = power_ratio
        .and_then(|p| c.ask(&format!("\\power2mW {p} {freq_hz} {mode}"), 1).ok())
        .and_then(|v| v[0].trim().parse::<f64>().ok())
        .map(|mw| (mw / 1000.0 * 10.0).round() / 10.0);
    // stan nadawania — nie każde radio / rigctld go podaje; brak to nie błąd połączenia
    let ptt = c.ask("t", 1).ok().and_then(|v| v[0].trim().parse::<i32>().ok()).map(|x| x != 0);
    Ok(State { freq_hz, mode, passband, power_w, power_ratio, ptt })
}

/// Wątek CAT; konfiguracja przychodzi z okna (`cat_config`) — do tego czasu nic nie robi.
pub fn start(app: tauri::AppHandle) -> Cat {
    start_with(Arc::new(move |v| {
        let _ = app.emit("cat", v);
    }))
}

/// To samo z dowolnym odbiorcą zdarzeń (wiersz poleceń: `logger --cat …`, testy).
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
        // kręcenie: ostatnie żądanie i początek serii (do debounce i TUNE_MAX)
        let mut last_req = Instant::now();
        let mut first_req: Option<Instant> = None;
        // jedno „F” w locie: następne dopiero po potwierdzeniu — DWA zgodne odczyty „f” w odstępie ≥ 300 ms (pierwszy bywa
        // tylko echem pamięci wfweb) — albo po SENT_HOLD; (cel, wysłane, pierwszy zgodny odczyt)
        let mut awaiting: Option<(u64, Instant, Option<Instant>)> = None;
        // ostatnio wysłana: przez SENT_HOLD odczyt inny niż ona NIE trafia do okna — inaczej okno wracało do starej, a następny
        // ruch kółka liczył się od niej i odsyłał radio wstecz (24.11, Marek: „skacze czasem do poprzedniej częstotliwości”)
        let mut sent: Option<(u64, Instant)> = None;
        // kiedy ustawić zegar radia (po połączeniu, potem co dobę)
        let mut clock_due: Option<Instant> = None;
        let mut last_emit = Instant::now();
        // ostatni odczyt mocy: (ułamek 0..1, waty) — zapas do przeliczenia, gdy rigctld nie ma \mW2power
        let mut last_power: Option<(f64, f64)> = None;
        // nadawanie: od kiedy (logger włączył `T 1`) i polecenie do wysłania; przy utracie połączenia zostaje — po powrocie
        // najpierw `T 0`
        let mut ptt_on: Option<Instant> = None;
        let mut pending_ptt: Option<bool> = None;
        // zasilanie radia: wfweb odpowiada na `\get_powerstat`, gdy radio wyłączone, a `f` dalej podaje pamięć — bez tego
        // wyłączonego radia nie widać (25.11). Odczyt co POWER_POLL; rigctld bez tego polecenia — nie pytamy więcej.
        let mut powerstat: Option<bool> = None;
        let mut powerstat_ok = true;
        let mut powerstat_at = Instant::now() - POWER_POLL;
        let mut pending_powerstat: Option<bool> = None;
        // port własnego rigctld (źródło „usb”) — do okna: podpowiedź dla WSJT-X („Hamlib NET rigctl”, 127.0.0.1:port)
        let mut own_port: u16 = 0;
        loop {
            let wait = Duration::from_millis(cfg.as_ref().map_or(1000, |c| c.poll_ms.clamp(100, 10_000)));
            // polecenia z okna; strojenie — tylko najnowsza wartość
            // kręcenie — szybko (debounce); czekanie na potwierdzenie — odczyt co 150 ms; inaczej co poll_ms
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
                match c {
                    Cmd::Config(n) => {
                        if cfg.as_ref() != Some(&n) {
                            // zmiana ustawień w czasie nadawania — najpierw koniec nadawania na starym połączeniu
                            if ptt_on.is_some() {
                                let ok = conn.as_mut().map(|k| k.set("T 0").is_ok()).unwrap_or(false);
                                eprintln!("{} CAT: nadawanie przerwane zmianą ustawień ({})", ts(), if ok { "T 0" } else { "T 0 NIE poszło" });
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
                crate::rigctld::stop();   // własny rigctld tylko przy źródle „usb”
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
                    // własny rigctld (uruchamiany, gdy trzeba — także po jego zakończeniu, np. odłączone radio)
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
                        // przy ponawianiu po błędzie (radio nie odpowiada) bez wpisu co 3 s; błąd kasuje dopiero udany odczyt
                        if last_err.is_empty() {
                            eprintln!("CAT: połączono z {}:{} ({rig}; zakresy nadawania: {})", c.host, c.port, tx_ranges.len());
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
            // limit czasu nadawania — po stronie programu, niezależnie od okna
            if let Some(t0) = ptt_on {
                if t0.elapsed() >= Duration::from_secs(c.ptt_max_s.clamp(5, 3600)) && pending_ptt != Some(false) {
                    eprintln!("{} CAT: nadawanie przerwane po {} s (limit)", ts(), c.ptt_max_s);
                    emit(json!({"type": "ptt", "on": false, "reason": "timeout", "ok": true}));
                    pending_ptt = Some(false);
                }
            }
            let r: Result<(), String> = (|| {
                if let Some(on) = pending_ptt {
                    k.set(if on { "T 1" } else { "T 0" })?;
                    pending_ptt = None;
                    ptt_on = if on { Some(Instant::now()) } else { None };
                    eprintln!("{} CAT: {}", ts(), if on { "NADAWANIE — T 1" } else { "odbiór — T 0" });
                    emit(json!({"type": "ptt", "on": on, "ok": true}));
                }
                if let Some(on) = pending_powerstat.take() {
                    if !on && ptt_on.is_some() {
                        emit(json!({"type": "power", "on": powerstat, "error": "w czasie nadawania radia nie wyłączam"}));
                    } else {
                        match k.set(&format!("\\set_powerstat {}", on as u8)) {
                            Ok(()) => {
                                eprintln!("{} CAT: radio {}", ts(), if on { "włączane — \\set_powerstat 1" } else { "wyłączane — \\set_powerstat 0" });
                                emit(json!({"type": "power", "on": powerstat, "pending": on}));
                            }
                            Err(e) => emit(json!({"type": "power", "on": powerstat, "error": e})),
                        }
                        powerstat_at = Instant::now() - POWER_POLL + Duration::from_millis(800); // sprawdzić niedługo
                    }
                }
                if powerstat_ok && powerstat_at.elapsed() >= POWER_POLL {
                    powerstat_at = Instant::now();
                    match k.ask("\\get_powerstat", 1) {
                        Ok(v) => {
                            let on = v[0].trim() != "0";
                            if powerstat != Some(on) {
                                eprintln!("{} CAT: radio {}", ts(), if on { "włączone" } else { "wyłączone" });
                                powerstat = Some(on);
                                emit(json!({"type": "power", "on": on}));
                            }
                        }
                        // rigctld bez \get_powerstat (RPRT …) — nie pytamy więcej; zerwanie połączenia — jak przy każdym odczycie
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
                    // dziennik strojenia (log4wave.log): czy i po ilu ms radio potwierdziło — diagnoza kolejki w wfweb (24.11)
                    if now.abs_diff(hz) <= 10 {
                        match first_ok {
                            Some(f1) if f1.elapsed() >= Duration::from_millis(300) => {
                                eprintln!("{} CAT: F {hz} potwierdzone (2 zgodne odczyty) po {} ms", ts(), t.elapsed().as_millis());
                                awaiting = None;
                            }
                            Some(_) => return Ok(()),
                            None => {
                                awaiting = Some((hz, t, Some(Instant::now())));
                                return Ok(());
                            }
                        }
                    } else if t.elapsed() > SENT_HOLD {
                        eprintln!("{} CAT: F {hz} NIEpotwierdzone po {} ms — radio podaje {now}", ts(), t.elapsed().as_millis());
                        awaiting = None;
                    } else {
                        if first_ok.is_some() {
                            eprintln!("{} CAT: F {hz} — odczyt znów stary ({now}) po {} ms", ts(), t.elapsed().as_millis());
                        }
                        awaiting = Some((hz, t, None));
                        return Ok(()); // radio jeszcze nie przestawione — nowe żądania czekają (zostaje tylko najnowsze)
                    }
                }
                // radio już na tej częstotliwości — nic do wysłania (inaczej „potwierdzenie” przychodziłoby od razu)
                if pending_freq.is_some() && last.as_ref().map(|s| s.freq_hz) == pending_freq {
                    pending_freq = None;
                }
                if let Some(hz) = pending_freq {
                    // po przerwie w kręceniu (tune_ms), a przy ciągłym kręceniu najpóźniej co TUNE_MAX
                    let pause = last_req.elapsed() >= Duration::from_millis(c.tune_ms.clamp(50, 5000));
                    if pause || first_req.is_some_and(|f| f.elapsed() >= TUNE_MAX) {
                        let t0 = Instant::now();
                        k.set(&format!("F {hz}"))?;
                        eprintln!("{} CAT: F {hz} wysłane (odpowiedź rigctld po {} ms)", ts(), t0.elapsed().as_millis());
                        pending_freq = None;
                        first_req = None;
                        awaiting = Some((hz, t0, None));
                        sent = Some((hz, t0));
                    }
                }
                if c.set_clock && clock_due.is_some_and(|t| Instant::now() >= t) && pending_freq.is_none() && awaiting.is_none() {
                    use chrono::Timelike;
                    let now = chrono::Utc::now();
                    // radio trzyma tylko HH:MM (bez sekund) — wysyłka w pierwszej sekundzie minuty, inaczej do 59 s spóźnienia
                    // (sesja QLog, poprawka set_clock w wfweb, 24.11); LOGGER_CLOCK_NOW=1 — od razu (testy)
                    let late_ms = now.second() as u64 * 1000 + now.timestamp_subsec_millis() as u64;
                    if late_ms > 800 && std::env::var("LOGGER_CLOCK_NOW").is_err() {
                        clock_due = Some(Instant::now() + Duration::from_millis(60_000 - late_ms));
                    } else {
                        let arg = clock_arg(&c.clock_mode);
                        let res = k.set(&format!("\\set_clock {arg}"));
                        clock_due = Some(Instant::now() + Duration::from_secs(24 * 3600));
                        // sprawdzenie: \get_clock (wfweb za pierwszym razem może dać RPRT -5 — wartość dopiero zamówiona)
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
                        // zgodność HH:MM z UTC komputera (±1 min)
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
                            Ok(()) => eprintln!("{} CAT: zegar radia ustawiony: {arg}; odczyt: {}", ts(), check.as_deref().unwrap_or("—")),
                            Err(e) => eprintln!("{} CAT: zegar radia NIE ustawiony ({arg}): {e}", ts()),
                        }
                        emit(json!({"type": "clock", "ok": res.is_ok(), "error": res.err(), "at": now.to_rfc3339(), "read": check, "verified": verified}));
                    }
                }
                if let Some(w) = pending_power {
                    if pending_freq.is_none() && awaiting.is_none() {
                        pending_power = None;
                        let (f, m) = last.as_ref().map(|s| (s.freq_hz, s.mode.clone())).unwrap_or((0, "USB".into()));
                        // 0..1 z watów: \mW2power (Hamlib i wfweb); bez niego — z ostatniego odczytu (ułamek / waty)
                        let mw = (w * 1000.0).round() as i64;
                        let ratio = k.ask(&format!("\\mW2power {mw} {f} {m}"), 1).ok()
                            .and_then(|v| v[0].trim().parse::<f64>().ok())
                            .or_else(|| last_power.and_then(|(p, pw)| (pw > 0.0).then(|| w * p / pw)))
                            .ok_or_else(|| format!("nie umiem przeliczyć {w} W na ustawienie radia (brak \\mW2power i odczytu mocy)"))?
                            .clamp(0.0, 1.0);
                        let ratio = level_ratio(ratio);
                        k.set(&format!("L RFPOWER {ratio:.4}"))?;
                        eprintln!("{} CAT: moc {w} W → L RFPOWER {ratio:.4}", ts());
                    }
                }
                if let Some(m) = pending_mode.take() {
                    k.set(&format!("M {m} 0"))?;
                    eprintln!("{} CAT: M {m} wysłane", ts());
                }
                if pending_freq.is_some() || awaiting.is_some() {
                    return Ok(()); // w trakcie kręcenia pokrętłem — odczyt po ostatniej zmianie
                }
                let mut s = read_state(k)?;
                if !last_err.is_empty() {
                    eprintln!("CAT: radio odpowiada ({rig})");
                    last_err.clear();
                }
                if let (Some(p), Some(w)) = (s.power_ratio, s.power_w) {
                    last_power = Some((p, w));
                }
                if let Some((hz, t)) = sent {
                    if s.freq_hz.abs_diff(hz) > 10 {
                        if t.elapsed() < SENT_HOLD {
                            eprintln!("{} CAT: odczyt {} ≠ wysłane {hz} ({} ms po wysłaniu) — w oknie zostaje {hz}", ts(), s.freq_hz, t.elapsed().as_millis());
                            s.freq_hz = hz;
                        } else {
                            eprintln!("{} CAT: odczyt {} ≠ wysłane {hz} po {} ms — przyjęty (radio przestrojone inaczej?)", ts(), s.freq_hz, t.elapsed().as_millis());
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
            if let Err(e) = r {
                let e = usb_hint(&c, e);
                if e != last_err {
                    eprintln!("CAT: {e}");   // radio nie odpowiada co 3 s — do dziennika raz, nie w kółko
                }
                emit(json!({"type": "lost", "error": e}));
                // nadawanie przy zerwanym połączeniu: radio może nadawać dalej — po powrocie połączenia najpierw `T 0`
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
    fn poziom_mocy() {
        // jak IC-7300: procent = poziom / 255 × 100 obcięty; rigctld wfweb obcina, Hamlib zaokrągla — oba mają dać tyle W, ile wybrano
        for w in [5.0, 10.0, 20.0, 25.0, 30.0, 50.0, 75.0, 100.0, 1.0, 12.5] {
            let q: f64 = format!("{:.4}", level_ratio(w / 100.0)).parse().unwrap();   // jak w poleceniu
            for level in [(q * 255.0).trunc(), (q * 255.0).round()] {
                let shown = (level / 255.0 * 100.0 + 1e-9).floor();
                assert_eq!(shown, w.floor(), "{w} W: ułamek {q}, poziom {level}");
            }
        }
        assert_eq!(level_ratio(1.0), 1.0);
        assert_eq!(level_ratio(0.0), 0.3 / 255.0);
    }

    #[test]
    fn argument_zegara() {
        let u = clock_arg("utc");
        assert!(u.ends_with("+00") && u.len() == "2026-11-24T14:40:05.123+00".len(), "{u}");
        let l = clock_arg("local");
        let z = &l[23..];
        assert!(l.as_bytes()[10] == b'T' && (z.starts_with('+') || z.starts_with('-')) && (z.len() == 3 || z.len() == 6), "{l}");
    }
}
