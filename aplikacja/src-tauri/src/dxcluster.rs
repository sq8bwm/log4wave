//! DX Cluster (krok 7) — telnet do węzła DXSpider / CC Cluster / AR-Cluster: logowanie znakiem, polecenia po
//! zalogowaniu (domyślnie `sh/dx 30` — ostatnie spoty na start), odczyt spotów, ponowne łączenie po zerwaniu.
//!
//! Zdarzenia „dxc” do okna:
//!   {type: "spot", freq_khz, call, spotter, comment, time: "HHMM", date: "YYYY-MM-DD"|null, grid|null, live}
//!     live = true — bieżący („DX de …”), false — z historii (`sh/dx`)
//!   {type: "state", connected: true, server}   ·   {type: "lost", error}   ·   {type: "off"}
//!   {type: "line", text} — pozostałe wiersze serwera (komunikaty, ogłoszenia) — do podglądu w ustawieniach
//!   {type: "sent", text} / {type: "send_error", text, error} — polecenie z okna (np. spot „DX 14025.0 VK9DX CW”)
//!
//! Formaty spotów (sprawdzane na wierszach DXSpider / CC Cluster):
//!   DX de SP9XYZ:     14025.0  DL1ABC       CW 599 tnx                     2034Z JO90
//!   14074.0  DL1ABC      23-Nov-2026 2034Z  FT8 -10 dB              <SP9XYZ>      (odpowiedź na sh/dx)

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

#[derive(serde::Deserialize, Clone, Debug, PartialEq)]
pub struct DxcCfg {
    pub enabled: bool,
    pub host: String,
    pub port: u16,
    /// znak do logowania
    pub call: String,
    /// polecenia po zalogowaniu (np. „sh/dx 30”, „set/nobeep”)
    #[serde(default)]
    pub commands: Vec<String>,
}

pub type Emit = Arc<dyn Fn(Value) + Send + Sync>;

/// Wiadomości do wątku clustra: nowa konfiguracja albo wiersz do wysłania (polecenie, spot).
pub enum Msg {
    Config(DxcCfg),
    Send(String),
}

fn is_call(s: &str) -> bool {
    s.len() >= 3 && s.len() <= 15 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '/') && s.chars().any(|c| c.is_ascii_digit())
        && s.chars().any(|c| c.is_ascii_alphabetic())
}

fn is_grid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 4 && b[0].is_ascii_uppercase() && b[1].is_ascii_uppercase() && b[0] <= b'R' && b[1] <= b'R' && b[2].is_ascii_digit() && b[3].is_ascii_digit()
}

fn is_hhmmz(s: &str) -> bool {
    s.len() == 5 && s.ends_with('Z') && s[..4].chars().all(|c| c.is_ascii_digit())
}

/// Wiersz spotu → zdarzenie; None — to nie spot.
pub fn parse_spot(line: &str) -> Option<Value> {
    let l = line.trim_end_matches(['\r', '\n', '\u{7}']);
    if let Some(rest) = l.strip_prefix("DX de ").or_else(|| l.strip_prefix("DX DE ")) {
        let (spotter, after) = rest.split_once(':')?;
        let mut it = after.split_whitespace();
        let freq: f64 = it.next()?.parse().ok()?;
        let call = it.next()?.to_uppercase();
        if !is_call(&call) || freq <= 0.0 {
            return None;
        }
        let mut toks: Vec<&str> = it.collect();
        let mut grid = None;
        if toks.last().is_some_and(|t| is_grid(t)) && toks.len() >= 2 && is_hhmmz(toks[toks.len() - 2]) {
            grid = toks.pop().map(String::from);
        }
        let time = if toks.last().is_some_and(|t| is_hhmmz(t)) { toks.pop().map(|t| t[..4].to_string()) } else { None };
        return Some(json!({"type": "spot", "freq_khz": freq, "call": call, "spotter": spotter.trim().trim_end_matches("-#").to_uppercase(),
            "comment": toks.join(" "), "time": time, "date": null, "grid": grid, "live": true}));
    }
    // sh/dx: „14074.0  DL1ABC  23-Nov-2026 2034Z  komentarz  <SP9XYZ>”
    let t = l.trim();
    if !t.ends_with('>') {
        return None;
    }
    let open = t.rfind('<')?;
    let spotter = t[open + 1..t.len() - 1].trim().trim_end_matches("-#").to_uppercase();
    let mut it = t[..open].split_whitespace();
    let freq: f64 = it.next()?.parse().ok()?;
    let call = it.next()?.to_uppercase();
    let date_s = it.next()?;
    let time_s = it.next()?;
    if !is_call(&call) || !is_hhmmz(time_s) {
        return None;
    }
    let date = chrono::NaiveDate::parse_from_str(date_s, "%d-%b-%Y").ok().map(|d| d.format("%Y-%m-%d").to_string());
    Some(json!({"type": "spot", "freq_khz": freq, "call": call, "spotter": spotter, "comment": it.collect::<Vec<_>>().join(" "),
        "time": &time_s[..4], "date": date, "grid": null, "live": false}))
}

/// Usuwa sekwencje telnetu (IAC …) z bufora; odpowiedzi na negocjację nie wysyłamy (węzły clustra działają bez niej).
fn strip_telnet(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == 255 && i + 1 < b.len() {
            match b[i + 1] {
                255 => { out.push(255); i += 2; }
                251..=254 => i += 3,               // WILL / WONT / DO / DONT + opcja
                250 => {                           // SB … IAC SE
                    let mut j = i + 2;
                    while j + 1 < b.len() && !(b[j] == 255 && b[j + 1] == 240) { j += 1; }
                    i = j + 2;
                }
                _ => i += 2,
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// Jedna sesja: łączy, loguje, czyta do zerwania albo zmiany konfiguracji (wtedy zwraca nową).
fn session(cfg: &DxcCfg, rx: &mpsc::Receiver<Msg>, emit: &Emit) -> Result<Option<DxcCfg>, String> {
    let addr = (cfg.host.as_str(), cfg.port).to_socket_addrs().map_err(|e| format!("{}:{}: {e}", cfg.host, cfg.port))?
        .next().ok_or_else(|| format!("{}: brak adresu", cfg.host))?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(10)).map_err(|e| format!("{}:{}: {e}", cfg.host, cfg.port))?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok();
    let server = format!("{}:{}", cfg.host, cfg.port);
    emit(json!({"type": "state", "connected": true, "server": server}));
    let (mut buf, mut pending) = (vec![0u8; 8192], String::new());
    let (mut logged, mut cmds_sent) = (false, false);
    let t0 = Instant::now();
    let mut last_data = Instant::now();
    loop {
        match rx.try_recv() {
            Ok(Msg::Config(new)) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
                return Ok(Some(new));
            }
            Ok(Msg::Send(line)) => {
                let line = line.trim().replace(['\r', '\n'], " ");
                match s.write_all(format!("{line}\r\n").as_bytes()) {
                    Ok(()) => emit(json!({"type": "sent", "text": line})),
                    Err(e) => emit(json!({"type": "send_error", "text": line, "error": e.to_string()})),
                }
            }
            Err(_) => {}
        }
        match s.read(&mut buf) {
            Ok(0) => return Err("serwer zakończył połączenie".into()),
            Ok(n) => {
                last_data = Instant::now();
                pending.push_str(&String::from_utf8_lossy(&strip_telnet(&buf[..n])));
                while let Some(p) = pending.find('\n') {
                    let line: String = pending.drain(..=p).collect();
                    let line = line.trim_end_matches(['\r', '\n']).to_string();
                    match parse_spot(&line) {
                        Some(v) => emit(v),
                        None if !line.trim().is_empty() => emit(json!({"type": "line", "text": line})),
                        None => {}
                    }
                }
                // zachęta do logowania bez końca wiersza („login: ”, „Please enter your call: ”)
                let low = pending.to_lowercase();
                if !logged && (low.contains("login") || low.contains("call:") || low.contains("callsign")) {
                    s.write_all(format!("{}\r\n", cfg.call.trim().to_uppercase()).as_bytes()).map_err(|e| e.to_string())?;
                    logged = true;
                    pending.clear();
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.to_string()),
        }
        // serwer bez zachęty — po 4 s znak i tak
        if !logged && t0.elapsed() > Duration::from_secs(4) {
            s.write_all(format!("{}\r\n", cfg.call.trim().to_uppercase()).as_bytes()).map_err(|e| e.to_string())?;
            logged = true;
        }
        if logged && !cmds_sent && t0.elapsed() > Duration::from_millis(1500) {
            for c in cfg.commands.iter().filter(|c| !c.trim().is_empty()) {
                s.write_all(format!("{}\r\n", c.trim()).as_bytes()).map_err(|e| e.to_string())?;
                std::thread::sleep(Duration::from_millis(200));
            }
            cmds_sent = true;
        }
        // cisza ponad 15 min — połączenie pewnie martwe (NAT, uśpienie); pusty wiersz sprawdza, czy żyje
        if last_data.elapsed() > Duration::from_secs(900) {
            s.write_all(b"\r\n").map_err(|e| format!("cisza od 15 min: {e}"))?;
            last_data = Instant::now();
        }
    }
}

/// Wątek clustra: konfiguracja z okna kanałem; po zerwaniu — ponownie co 20 s.
pub fn start(emit: Emit) -> mpsc::Sender<Msg> {
    let (tx, rx) = mpsc::channel::<Msg>();
    std::thread::spawn(move || {
        let mut cfg: Option<DxcCfg> = None;
        loop {
            let c = match cfg.take() {
                Some(c) => c,
                None => match rx.recv() {
                    Ok(Msg::Config(c)) => c,
                    Ok(Msg::Send(line)) => {
                        emit(json!({"type": "send_error", "text": line, "error": "brak połączenia z clustrem"}));
                        continue;
                    }
                    Err(_) => return,
                },
            };
            if !c.enabled || c.host.trim().is_empty() || c.call.trim().is_empty() {
                emit(json!({"type": "off"}));
                continue;
            }
            match session(&c, &rx, &emit) {
                Ok(Some(new)) => cfg = Some(new),
                Ok(None) => {}
                Err(e) => {
                    emit(json!({"type": "lost", "error": e}));
                    // czekanie na ponowienie, przerywane nową konfiguracją
                    match rx.recv_timeout(Duration::from_secs(20)) {
                        Ok(Msg::Config(new)) => cfg = Some(new),
                        Ok(Msg::Send(line)) => {
                            emit(json!({"type": "send_error", "text": line, "error": "brak połączenia z clustrem"}));
                            cfg = Some(c);
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => cfg = Some(c),
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                }
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiersze_spotow() {
        let v = parse_spot("DX de SP9XYZ:     14025.0  DL1ABC       CW 599 tnx                     2034Z JO90\u{7}\r").unwrap();
        assert_eq!((v["freq_khz"].as_f64(), v["call"].as_str(), v["spotter"].as_str()), (Some(14025.0), Some("DL1ABC"), Some("SP9XYZ")));
        assert_eq!((v["comment"].as_str(), v["time"].as_str(), v["grid"].as_str(), v["live"].as_bool()), (Some("CW 599 tnx"), Some("2034"), Some("JO90"), Some(true)));
        let v = parse_spot("DX de OH8X-#:     7074.0  JA1XYZ       FT8 -12 dB from PM95           0601Z").unwrap();
        assert_eq!((v["spotter"].as_str(), v["comment"].as_str(), v["grid"].is_null()), (Some("OH8X"), Some("FT8 -12 dB from PM95"), true));
        let v = parse_spot("   14074.0  DL1ABC      23-Nov-2026 2034Z  FT8 -10 dB              <SP9XYZ>").unwrap();
        assert_eq!((v["date"].as_str(), v["time"].as_str(), v["live"].as_bool(), v["comment"].as_str()), (Some("2026-11-23"), Some("2034"), Some(false), Some("FT8 -10 dB")));
        assert!(parse_spot("SQ8BWM de SP9XYZ 23-Nov-2026 2035Z dxspider >").is_none());
        assert!(parse_spot("To ALL de SP5ABC: hello").is_none());
        assert_eq!(strip_telnet(&[255, 251, 1, b'o', b'k', 255, 255]), b"ok\xff".to_vec());
    }
}
