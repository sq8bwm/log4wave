//! Krok 5 (23.11.2026): łączności z WSJT-X (i zgodnych: JTDX, MSHV) przez UDP — format NetworkMessage (QDataStream Qt,
//! big-endian, magia 0xadbccbda). Nasłuch na kilku adresach naraz; u Marka: WSJT-X SQ8BWM → multicast 224.0.0.222:2239
//! (słucha też GridTracker — multicast z SO_REUSEADDR, nikt nikomu nie zabiera), WSJT-X SQ8BWA → 127.0.0.1:2238.
//!
//! Komunikaty: 0 Heartbeat, 1 Status (częstotliwość, emisja, znak), 5 QSO Logged, 12 Logged ADIF (pełny rekord ADIF).
//! Zapis łączności: z „Logged ADIF”; „QSO Logged” czeka 1,5 s i jest użyty tylko wtedy, gdy ADIF nie przyszedł (inne
//! programy). Profil = znak stacji z rekordu (STATION_CALLSIGN / OPERATOR / znak z Status), lokalizacja — po lokatorze.
//! Duplikat (ten sam znak stacji, korespondent, pasmo, początek ±90 s) — pomijany. Zdarzenia:
//!   „qso”   {type: "added", qso}                       — nowa łączność w formacie list_qsos
//!   „wsjtx” {type: "listen", listener, ok, error}      — stan nasłuchu
//!           {type: "seen", id, listener, de, mode, dial_hz, transmitting}  — Heartbeat / Status (zmiana albo co 10 s)
//!           {type: "logged", call, st, uuid|null, duplicate, error|null, grid: null|{program, location, name}}
//!           (grid — lokator z programu niezgodny z aktywną lokalizacją: łączność zapisana w lokalizacji, ostrzeżenie w oknie)

use crate::adif::adif_pair;
use crate::db;
use serde_json::{json, Map, Value};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tauri::Emitter;

const MAGIC: u32 = 0xadbc_cbda;

#[derive(serde::Deserialize, Clone, Debug, PartialEq)]
pub struct UdpCfg {
    pub enabled: bool,
    /// „adres:port”, np. „224.0.0.222:2239”, „127.0.0.1:2238”
    pub listeners: Vec<String>,
}

// ---------------------------------------------------------------- QDataStream

struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.p..self.p + n)?;
        self.p += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    fn bool(&mut self) -> Option<bool> {
        self.u8().map(|v| v != 0)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|s| u32::from_be_bytes(s.try_into().unwrap()))
    }
    fn i32(&mut self) -> Option<i32> {
        self.u32().map(|v| v as i32)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take(8).map(|s| u64::from_be_bytes(s.try_into().unwrap()))
    }
    /// QByteArray z tekstem UTF-8 (długość 0xffffffff = brak)
    fn utf8(&mut self) -> Option<String> {
        let n = self.u32()?;
        if n == 0xffff_ffff {
            return Some(String::new());
        }
        self.take(n as usize).map(|s| String::from_utf8_lossy(s).into_owned())
    }
    /// QDateTime: dzień juliański (qint64), ms od północy (quint32), timespec (u8) [+ przesunięcie / strefa]
    fn datetime(&mut self) -> Option<chrono::NaiveDateTime> {
        let jd = self.u64()? as i64;
        let ms = self.u32()?;
        let spec = self.u8()?;
        let mut off = 0i64;
        if spec == 2 {
            off = self.i32()? as i64;
        } else if spec == 3 {
            let _tz = self.utf8()?;
        }
        let date = chrono::NaiveDate::from_ymd_opt(1970, 1, 1)? + chrono::Duration::days(jd - 2_440_588);
        let t = date.and_hms_opt(0, 0, 0)? + chrono::Duration::milliseconds(ms as i64) - chrono::Duration::seconds(off);
        Some(t)
    }
}

pub enum Msg {
    Heartbeat { id: String },
    Status { id: String, dial_hz: u64, mode: String, de: String, transmitting: bool },
    Logged { id: String, f: HashMap<String, String> },
    Adif { id: String, adif: String },
    Other,
}

pub fn parse(b: &[u8]) -> Option<Msg> {
    let mut r = Rd { b, p: 0 };
    if r.u32()? != MAGIC {
        return None;
    }
    let _schema = r.u32()?;
    let kind = r.u32()?;
    let id = r.utf8()?;
    Some(match kind {
        0 => Msg::Heartbeat { id },
        1 => {
            let dial_hz = r.u64()?;
            let mode = r.utf8()?;
            let _dx = r.utf8()?;
            let _report = r.utf8()?;
            let _tx_mode = r.utf8()?;
            let _tx_enabled = r.bool()?;
            let transmitting = r.bool()?;
            let _decoding = r.bool()?;
            let _rx_df = r.u32()?;
            let _tx_df = r.u32()?;
            let de = r.utf8()?;
            Msg::Status { id, dial_hz, mode, de, transmitting }
        }
        5 => {
            let off = r.datetime()?;
            let call = r.utf8()?;
            let grid = r.utf8()?;
            let freq = r.u64()?;
            let mode = r.utf8()?;
            let rs = r.utf8()?;
            let rr = r.utf8()?;
            let pwr = r.utf8()?;
            let comment = r.utf8()?;
            let name = r.utf8()?;
            let on = r.datetime()?;
            let op = r.utf8().unwrap_or_default();
            let my = r.utf8().unwrap_or_default();
            let my_grid = r.utf8().unwrap_or_default();
            let mut f = HashMap::new();
            let put = |f: &mut HashMap<String, String>, k: &str, v: String| {
                if !v.trim().is_empty() {
                    f.insert(k.to_string(), v.trim().to_string());
                }
            };
            put(&mut f, "call", call);
            put(&mut f, "gridsquare", grid);
            put(&mut f, "freq", format!("{:.6}", freq as f64 / 1e6));
            put(&mut f, "mode", mode);
            put(&mut f, "rst_sent", rs);
            put(&mut f, "rst_rcvd", rr);
            put(&mut f, "tx_pwr", pwr);
            put(&mut f, "comment", comment);
            put(&mut f, "name", name);
            put(&mut f, "operator", op);
            put(&mut f, "station_callsign", my);
            put(&mut f, "my_gridsquare", my_grid);
            put(&mut f, "qso_date", on.format("%Y%m%d").to_string());
            put(&mut f, "time_on", on.format("%H%M%S").to_string());
            put(&mut f, "qso_date_off", off.format("%Y%m%d").to_string());
            put(&mut f, "time_off", off.format("%H%M%S").to_string());
            Msg::Logged { id, f }
        }
        12 => Msg::Adif { id, adif: r.utf8()? },
        _ => Msg::Other,
    })
}

/// Rekordy ADIF (nazwy pól małymi literami); nagłówek do <EOH> pomijany; długość pola w znakach.
pub fn parse_adif(s: &str) -> Vec<HashMap<String, String>> {
    let body = match s.to_ascii_lowercase().find("<eoh>") {
        Some(i) => &s[i + 5..],
        None => s,
    };
    let chars: Vec<char> = body.chars().collect();
    let (mut out, mut cur) = (Vec::new(), HashMap::new());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '<' {
            i += 1;
            continue;
        }
        let Some(end) = chars[i..].iter().position(|c| *c == '>').map(|e| i + e) else { break };
        let tag: String = chars[i + 1..end].iter().collect();
        let parts: Vec<&str> = tag.split(':').collect();
        let name = parts[0].trim().to_ascii_lowercase();
        if name == "eor" {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            i = end + 1;
            continue;
        }
        let len: usize = parts.get(1).and_then(|l| l.trim().parse().ok()).unwrap_or(0);
        let val: String = chars.get(end + 1..(end + 1 + len).min(chars.len())).map(|v| v.iter().collect()).unwrap_or_default();
        if len > 0 && !name.is_empty() {
            cur.insert(name, val);
        }
        i = end + 1 + len;
    }
    if !cur.is_empty() && cur.contains_key("call") {
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------- zapis łączności

fn iso(date: &str, time: &str) -> Option<String> {
    let t = if time.len() == 4 { format!("{time}00") } else { time.to_string() };
    let dt = chrono::NaiveDateTime::parse_from_str(&format!("{date}{}", t.get(..6)?), "%Y%m%d%H%M%S").ok()?;
    Some(dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
}

/// Łączność z pól ADIF do bazy (źródło „wsjtx”). Zwraca uuid, None przy duplikacie.
/// Lokator z programu niezgodny z lokalizacją? Porównanie wspólnego początku (do 6 znaków); pusty — bez sprawdzania.
pub fn grid_mismatch(program: &str, location: &str) -> bool {
    let (a, b) = (program.trim().to_uppercase(), location.trim().to_uppercase());
    let n = a.len().min(b.len()).min(6);
    n > 0 && a.get(..n) != b.get(..n)
}

/// Zapisana łączność: uuid i — gdy lokator z programu nie zgadza się z lokalizacją — (lokator programu, lokator i nazwa lokalizacji).
pub struct Stored {
    pub uuid: String,
    pub grid: Option<(String, String, String)>,
}

pub fn store(conn: &rusqlite::Connection, f: &HashMap<String, String>, fallback_station: &str) -> Result<Option<Stored>, String> {
    let g = |k: &str| f.get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let call = g("call").ok_or("brak znaku korespondenta (CALL)")?.to_uppercase();
    let start = iso(&g("qso_date").ok_or("brak QSO_DATE")?, &g("time_on").ok_or("brak TIME_ON")?).ok_or("zły czas łączności")?;
    let end = match (g("qso_date_off").or_else(|| g("qso_date")), g("time_off")) {
        (Some(d), Some(t)) => iso(&d, &t),
        _ => None,
    };
    let st = g("station_callsign").or_else(|| g("operator")).unwrap_or_else(|| fallback_station.to_string()).to_uppercase();
    if st.is_empty() {
        return Err("nie wiadomo, na jaki znak (brak STATION_CALLSIGN)".into());
    }
    let freq: Option<f64> = g("freq").and_then(|v| v.parse().ok());
    let band = g("band").map(|b| b.to_lowercase()).or_else(|| freq.map(db::band_of).filter(|b| !b.is_empty()));
    let (mode, submode) = adif_pair(&g("mode").unwrap_or_default(), &g("submode").unwrap_or_default());
    // duplikat: ten sam znak stacji, korespondent, pasmo, początek ±90 s (np. ta sama łączność z dwóch komunikatów)
    let dup: i64 = conn
        .query_row(
            "SELECT count(*) FROM qso WHERE deleted_at IS NULL AND station_callsign = ?1 AND call = ?2 AND coalesce(band,'') = coalesce(?3,'')
               AND abs(julianday(start_utc) - julianday(?4)) * 86400 <= 90",
            rusqlite::params![st, call, band, start],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if dup > 0 {
        return Ok(None);
    }
    // lokalizacja: AKTYWNA lokalizacja tego znaku (wybrana w loggerze — tylko ona zna referencje POTA/WWFF/LLOTA…, a lokator
    // w programie bywa zapomniany: 23.11 MSHV miał KO01 po gościnnych łącznościach SQ8AZT i dopasowanie po lokatorze
    // wysłałoby łączności z domu jako aktywację POTA KO01XH). Bez aktywnej — zgodna z MY_GRIDSQUARE, inaczej pierwsza.
    let my_grid = g("my_gridsquare").unwrap_or_default().to_uppercase();
    let loc: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT id, grid, name FROM location WHERE callsign = ?1
             ORDER BY active DESC, (?2 <> '' AND substr(upper(grid),1,min(6,length(?2))) = substr(?2,1,min(6,length(?2)))) DESC, id LIMIT 1",
            rusqlite::params![st, my_grid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let grid_note = loc.as_ref().filter(|(_, lg, _)| grid_mismatch(&my_grid, lg)).map(|(_, lg, n)| (my_grid.clone(), lg.clone(), n.clone()));
    let loc = loc.map(|l| l.0);
    let q = db::QsoIn {
        start_time: start,
        end_time: end,
        callsign: call,
        band,
        mode: Some(mode),
        submode: Some(submode),
        freq,
        tx_pwr: g("tx_pwr").and_then(|v| v.trim_end_matches(['w', 'W']).trim().parse().ok()),
        rs: g("rst_sent"),
        rr: g("rst_rcvd"),
        st,
        name: g("name"),
        qth: g("qth"),
        grid: g("gridsquare"),
        pota: g("pota_ref"),
        wwff: g("wwff_ref"),
        sota: g("sota_ref"),
        iota: g("iota"),
        sig: g("sig"),
        sig_info: g("sig_info"),
        comment: g("comment"),
        group_uuid: None,
        location_id: loc,
        wavelog: Some(true),
        operator: g("operator"),
    };
    let uuid = db::add_qso_src(conn, &q, "wsjtx")?;
    // pozostałe pola ADIF (strefy, PROP_MODE, wymiana zawodów…) do adif_extra — nic nie ginie
    let known = ["call", "qso_date", "time_on", "qso_date_off", "time_off", "station_callsign", "operator", "freq", "band", "mode", "submode",
        "tx_pwr", "rst_sent", "rst_rcvd", "name", "qth", "gridsquare", "pota_ref", "wwff_ref", "sota_ref", "iota", "sig", "sig_info", "comment",
        "my_gridsquare"];
    let mut extra: Map<String, Value> = f.iter().filter(|(k, v)| !known.contains(&k.as_str()) && !v.trim().is_empty())
        .map(|(k, v)| (k.clone(), Value::String(v.trim().to_string()))).collect();
    if grid_note.is_some() {
        // lokator z programu do wglądu (pole aplikacji wg konwencji ADIF APP_<program>_<pole>)
        extra.insert("app_logger_program_grid".into(), Value::String(my_grid.clone()));
    }
    if !extra.is_empty() {
        conn.execute("UPDATE qso SET adif_extra = ?2 WHERE uuid = ?1", rusqlite::params![uuid, Value::Object(extra).to_string()])
            .map_err(|e| e.to_string())?;
    }
    Ok(Some(Stored { uuid, grid: grid_note }))
}

// ---------------------------------------------------------------- nasłuch

/// Adresy IPv4 wszystkich interfejsów (dołączenie do grupy multicast na każdym — WSJT-X wysyła przez wybraną kartę).
/// Poza Uniksem (Windows): interfejs domyślny (0.0.0.0) — getifaddrs jest uniksowe.
#[cfg(not(unix))]
fn local_v4() -> Vec<Ipv4Addr> {
    vec![Ipv4Addr::UNSPECIFIED]
}
#[cfg(unix)]
fn local_v4() -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    unsafe {
        let mut ifa: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifa) != 0 {
            return out;
        }
        let mut p = ifa;
        while !p.is_null() {
            let a = (*p).ifa_addr;
            if !a.is_null() && (*a).sa_family as i32 == libc::AF_INET {
                let sin = a as *const libc::sockaddr_in;
                out.push(Ipv4Addr::from(u32::from_be((*sin).sin_addr.s_addr)));
            }
            p = (*p).ifa_next;
        }
        libc::freeifaddrs(ifa);
    }
    out.sort();
    out.dedup();
    out
}

fn open_socket(addr: SocketAddrV4) -> Result<(UdpSocket, bool), String> {
    let multicast = addr.ip().is_multicast();
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).map_err(|e| e.to_string())?;
    if multicast {
        // wspólnie z innymi słuchaczami tej grupy (GridTracker, JTAlert…)
        s.set_reuse_address(true).map_err(|e| e.to_string())?;
        #[cfg(unix)]   // na Windows SO_REUSEADDR (wyżej) już pozwala dzielić port; SO_REUSEPORT jest tylko w Uniksie
        let _ = s.set_reuse_port(true);
        let bind = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, addr.port());
        s.bind(&SocketAddr::V4(bind).into()).map_err(|e| format!("{addr}: {e}"))?;
    } else {
        s.bind(&SocketAddr::V4(addr).into()).map_err(|e| format!("{addr}: {e} (port zajęty przez inny program?)"))?;
    }
    let u: UdpSocket = s.into();
    u.set_read_timeout(Some(Duration::from_millis(500))).map_err(|e| e.to_string())?;
    Ok((u, multicast))
}

/// Odbiorca zdarzeń: w oknie — Tauri, w wierszu poleceń (`--udp-listen`, testy) — standardowe wyjście.
pub type Emit = Arc<dyn Fn(&str, Value) + Send + Sync>;

pub fn listen(emit_to: Emit, db_path: PathBuf, spec: String, generation: Arc<AtomicU64>, my_gen: u64) {
    let emit = |kind: &str, v: Value| emit_to(kind, v);
    let addr: SocketAddrV4 = match spec.trim().parse() {
        Ok(a) => a,
        Err(_) => {
            emit("wsjtx", json!({"type": "listen", "listener": spec, "ok": false, "error": format!("zły adres „{spec}” (ma być adres:port)")}));
            return;
        }
    };
    let (sock, multicast) = match open_socket(addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("WSJT-X UDP: {e}");
            emit("wsjtx", json!({"type": "listen", "listener": spec, "ok": false, "error": e}));
            return;
        }
    };
    let conn = match db::open(&db_path) {
        Ok(c) => {
            let _ = c.busy_timeout(Duration::from_secs(60));
            c
        }
        Err(e) => {
            emit("wsjtx", json!({"type": "listen", "listener": spec, "ok": false, "error": e}));
            return;
        }
    };
    eprintln!("WSJT-X UDP: nasłuch {spec}{}", if multicast { " (multicast)" } else { "" });
    emit("wsjtx", json!({"type": "listen", "listener": spec, "ok": true, "error": null}));
    let mut joined: Vec<Ipv4Addr> = Vec::new();
    let mut last_join = Instant::now() - Duration::from_secs(60);
    let mut station: HashMap<String, String> = HashMap::new(); // id instancji → znak z Status
    let mut seen: HashMap<String, (String, Instant)> = HashMap::new();
    let mut pending5: Vec<(Instant, String, HashMap<String, String>)> = Vec::new();
    let mut buf = [0u8; 65536];
    while generation.load(Ordering::SeqCst) == my_gen {
        if multicast && last_join.elapsed() > Duration::from_secs(30) {
            // dołączenie do grupy na każdym interfejsie (także nowym — np. po podpięciu stacji dokującej)
            for ip in local_v4() {
                if !joined.contains(&ip) && sock.join_multicast_v4(addr.ip(), &ip).is_ok() {
                    joined.push(ip);
                }
            }
            last_join = Instant::now();
        }
        let handle = |id: &str, f: HashMap<String, String>| {
            let fallback = station.get(id).cloned().unwrap_or_default();
            let (call, st) = (f.get("call").cloned().unwrap_or_default(), f.get("station_callsign").cloned().unwrap_or(fallback.clone()));
            match store(&conn, &f, &fallback) {
                Ok(Some(Stored { uuid, grid })) => {
                    eprintln!("WSJT-X: zapisana {call} na {st} ({id})");
                    if let Some((p, l, _)) = &grid {
                        eprintln!("WSJT-X: lokator w programie {p} ≠ lokalizacja {l} — zapisana w lokalizacji");
                    }
                    if let Ok(q) = db::qso_json(&conn, &uuid) {
                        emit("qso", json!({"type": "added", "qso": q}));
                    }
                    let grid = grid.map(|(p, l, n)| json!({"program": p, "location": l, "name": n}));
                    emit("wsjtx", json!({"type": "logged", "call": call, "st": st, "uuid": uuid, "duplicate": false, "error": null, "grid": grid, "id": id}));
                    // dalej przez UDP (RadioDyplom Bridge, HamConnect…) — jak łączność wpisana w oknie
                    // wstrzymane przełącznikiem „UDP” w oknie — pusta lista celów, nic nie idzie
                    let ts = if crate::udp_out::auto() { crate::udp_out::targets() } else { Vec::new() };
                    match crate::udp_out::send(&conn, &uuid, &ts, true) {
                        Ok(sent) if !sent.is_empty() => emit("udp", json!({"uuid": uuid, "call": call, "sent": sent})),
                        Ok(_) => {}
                        Err(e) => emit("udp", json!({"uuid": uuid, "call": call, "error": e})),
                    }
                }
                Ok(None) => emit("wsjtx", json!({"type": "logged", "call": call, "st": st, "uuid": null, "duplicate": true, "error": null})),
                Err(e) => {
                    eprintln!("WSJT-X: łączność {call} NIE zapisana: {e}");
                    emit("wsjtx", json!({"type": "logged", "call": call, "st": st, "uuid": null, "duplicate": false, "error": e}));
                }
            }
        };
        // „QSO Logged” bez „Logged ADIF” w ciągu 1,5 s (programy, które ADIF nie wysyłają)
        let now = Instant::now();
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut pending5).into_iter().partition(|(t, _, _)| now.duration_since(*t) > Duration::from_millis(1500));
        pending5 = rest;
        for (_, id, f) in due {
            handle(&id, f);
        }
        let n = match sock.recv_from(&mut buf) {
            Ok((n, _)) => n,
            Err(_) => continue, // przekroczony czas — pętla sprawdza konfigurację
        };
        match parse(&buf[..n]) {
            Some(Msg::Heartbeat { id }) => {
                let de = station.get(&id).cloned().unwrap_or_default();
                if seen.get(&id).map_or(true, |(_, t)| t.elapsed() > Duration::from_secs(10)) {
                    emit("wsjtx", json!({"type": "seen", "id": id, "listener": spec, "de": de, "mode": null, "dial_hz": null, "transmitting": false}));
                    seen.insert(id, (String::new(), Instant::now()));
                }
            }
            Some(Msg::Status { id, dial_hz, mode, de, transmitting }) => {
                station.insert(id.clone(), de.clone());
                let key = format!("{dial_hz}|{mode}|{de}|{transmitting}");
                if seen.get(&id).map_or(true, |(k, t)| *k != key || t.elapsed() > Duration::from_secs(10)) {
                    emit("wsjtx", json!({"type": "seen", "id": id, "listener": spec, "de": de, "mode": mode, "dial_hz": dial_hz, "transmitting": transmitting}));
                    seen.insert(id, (key, Instant::now()));
                }
            }
            // własne datagramy (cel wysyłki = adres nasłuchu) — pomijane, inaczej łączność wracałaby do logu
            Some(Msg::Logged { id, .. }) | Some(Msg::Adif { id, .. }) if id == crate::udp_out::OUR_ID => {}
            Some(Msg::Logged { id, f }) => pending5.push((Instant::now(), id, f)),
            Some(Msg::Adif { id, adif }) => {
                for f in parse_adif(&adif) {
                    // ten sam znak co w czekającym „QSO Logged” — ADIF wygrywa (pełniejszy)
                    let call = f.get("call").cloned().unwrap_or_default().to_uppercase();
                    pending5.retain(|(_, pid, p)| !(pid == &id && p.get("call").map(|c| c.to_uppercase()) == Some(call.clone())));
                    handle(&id, f);
                }
            }
            _ => {}
        }
    }
    eprintln!("WSJT-X UDP: koniec nasłuchu {spec}");
}

/// Wątek zarządzający: konfiguracja z okna → nasłuchy (każdy we własnym wątku; zmiana konfiguracji kończy stare).
pub fn start(app: tauri::AppHandle, db_path: PathBuf) -> mpsc::Sender<UdpCfg> {
    let (tx, rx) = mpsc::channel::<UdpCfg>();
    let emit: Emit = Arc::new(move |kind: &str, v: Value| {
        let _ = app.emit(kind, v);
    });
    std::thread::spawn(move || {
        let generation = Arc::new(AtomicU64::new(0));
        let mut cur: Option<UdpCfg> = None;
        while let Ok(cfg) = rx.recv() {
            if cur.as_ref() == Some(&cfg) {
                continue;
            }
            let g = generation.fetch_add(1, Ordering::SeqCst) + 1;
            std::thread::sleep(Duration::from_millis(600)); // stare nasłuchy zamykają gniazda (czas odczytu 500 ms)
            if cfg.enabled {
                for spec in cfg.listeners.iter().filter(|s| !s.trim().is_empty()) {
                    let (a, p, s, gg) = (emit.clone(), db_path.clone(), spec.clone(), generation.clone());
                    std::thread::spawn(move || listen(a, p, s, gg, g));
                }
            }
            cur = Some(cfg);
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qstr(v: &mut Vec<u8>, s: &str) {
        v.extend((s.len() as u32).to_be_bytes());
        v.extend(s.as_bytes());
    }

    #[test]
    fn lokator_programu() {
        assert!(!grid_mismatch("KO11BB", "KO11BB44"), "6 znaków zgodnych z 8");
        assert!(!grid_mismatch("KO11", "KO11BB44"), "4 znaki — zgodny duży kwadrat");
        assert!(!grid_mismatch("ko11eg", "KO11"), "lokalizacja 4-znakowa, wielkość liter bez znaczenia");
        assert!(grid_mismatch("KO01", "KO11BB44"), "MSHV z KO01 w domu");
        assert!(grid_mismatch("KO11BB", "KO11GE"), "ten sam kwadrat, inny podkwadrat (LLOTA KO11GE)");
        assert!(!grid_mismatch("", "KO11BB"), "bez lokatora w programie — bez sprawdzania");
    }

    #[test]
    fn komunikaty_i_adif() {
        // Logged ADIF (12) jak z WSJT-X
        let adif = "<adif_ver:5>3.1.0\n<programid:6>WSJT-X\n<EOH>\n<call:5>TE5TA <gridsquare:4>JO01 <mode:3>FT8 <rst_sent:3>-10 <rst_rcvd:3>-12 \
                    <qso_date:8>20261123 <time_on:6>101500 <qso_date_off:8>20261123 <time_off:6>101615 <band:3>20m <freq:9>14.075123 \
                    <station_callsign:6>SQ8BWM <my_gridsquare:6>KO11BB <tx_pwr:2>50 <comment:7>Łódź ok <eor>";
        let mut v = Vec::new();
        v.extend(MAGIC.to_be_bytes());
        v.extend(3u32.to_be_bytes());
        v.extend(12u32.to_be_bytes());
        qstr(&mut v, "WSJT-X");
        qstr(&mut v, adif);
        let Some(Msg::Adif { id, adif }) = parse(&v) else { panic!("nie ADIF") };
        assert_eq!(id, "WSJT-X");
        let recs = parse_adif(&adif);
        assert_eq!(recs.len(), 1);
        let r = &recs[0];
        assert_eq!((r["call"].as_str(), r["mode"].as_str(), r["freq"].as_str(), r["comment"].as_str()), ("TE5TA", "FT8", "14.075123", "Łódź ok"));
        // QDateTime: 2026-11-23 10:15:00 UTC = JD 2461368 (od 1970-01-01 = 2440588), spec 1 (UTC)
        let mut d = Vec::new();
        d.extend(2_461_368u64.to_be_bytes());
        d.extend((36_900_000u32).to_be_bytes());
        d.push(1);
        let mut rd = Rd { b: &d, p: 0 };
        assert_eq!(rd.datetime().unwrap().format("%Y-%m-%d %H:%M:%S").to_string(), "2026-11-23 10:15:00");
        assert_eq!(iso("20261123", "1015").as_deref(), Some("2026-11-23T10:15:00.000Z"));
    }
}
