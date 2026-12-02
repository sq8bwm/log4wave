//! Sending saved QSOs over UDP (step 6): RadioDyplom Bridge, HamConnect, GridTracker…
//!
//! Decisions (WIZJA.md; docs/loggery.md of the radiodyplom bridge):
//! - several targets at once, each with its own port — on one machine a datagram to a shared port reaches ONLY ONE
//!   listener (12060: both the bridge and the HamConnect console), with no error;
//! - formats: `adif` — a bare ADIF record with `<EOR>` in one datagram (the bridge recognises it by `<name:length>`; this is
//!   how BBLogger sends to HamAward); `wsjtx` — WSJT-X NetworkMessage "Logged ADIF" (type 12) for GridTracker, JTAlert;
//! - field length in CHARACTERS (bridge: `str.substr` on UTF-8 text; Wavelog: `mb_strlen`), Polish letters in UTF-8;
//!   target option `ascii` — versions without Polish letters (`*_ascii`);
//! - always STATION_CALLSIGN and OPERATOR (the bridge rejects a QSO without the station; it detects duplicates by call,
//!   qso_date, time_on, band, mode, station_callsign);
//! - a new QSO is sent (from the window and from WSJT-X), also one added after the fact; edits are not (the bridge does
//!   not accept them); "Send again" for the selected ones; UDP has no acknowledgement — `qso.udp_sent_at` = sent;
//! - NEVER a trial QSO to a live service (it would land in a live activity log) — tests only on test ports.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::net::{ToSocketAddrs, UdpSocket};
use std::sync::Mutex;

/// Sending of new QSOs enabled (the "UDP" switch in the window's top bar) — when paused, new QSOs (from the window and
/// from WSJT-X) do not go to the targets; manual "Send via UDP" always works. Enabled after program start.
static AUTO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
pub fn set_auto(on: bool) {
    AUTO.store(on, std::sync::atomic::Ordering::SeqCst);
}
pub fn auto() -> bool {
    AUTO.load(std::sync::atomic::Ordering::SeqCst)
}

/// Sender id in WSJT-X messages — the listener (wsjtx.rs) skips our own datagrams (loop when a target = listen address).
pub const OUR_ID: &str = "Log4Wave";   // program id over UDP (WSJT-X)

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Target {
    pub name: String,
    pub host: String,
    pub port: u16,
    /// "adif" | "wsjtx"
    #[serde(default = "adif_fmt")]
    pub format: String,
    #[serde(default)]
    pub enabled: bool,
    /// station callsigns (profiles) to send for; empty — all
    #[serde(default)]
    pub profiles: Vec<String>,
    /// text versions without Polish letters
    #[serde(default)]
    pub ascii: bool,
    /// also QSOs received from WSJT-X/JTDX/MSHV (UDP); off by default — that program is often connected to the target
    /// itself (e.g. WSJT-X → RadioDyplom Bridge), and the logger would send them a second time
    #[serde(default)]
    pub from_udp: bool,
}

fn adif_fmt() -> String {
    "adif".into()
}

static TARGETS: Mutex<Vec<Target>> = Mutex::new(Vec::new());

pub fn set_targets(t: Vec<Target>) {
    if let Ok(mut g) = TARGETS.lock() {
        *g = t;
    }
}

pub fn targets() -> Vec<Target> {
    TARGETS.lock().map(|g| g.clone()).unwrap_or_default()
}

fn field(out: &mut String, name: &str, v: &str) {
    let v = v.trim();
    if !v.is_empty() {
        out.push_str(&format!("<{name}:{}>{v} ", v.chars().count()));
    }
}

/// ADIF record of a QSO (with `<EOR>`) and the station callsign. None — QSO deleted or does not exist.
pub fn record(conn: &Connection, uuid: &str, ascii: bool) -> Result<Option<(String, String)>, String> {
    let row = conn
        .query_row(
            "SELECT call, start_utc, coalesce(end_utc, start_utc), coalesce(band,''), coalesce(mode,''), coalesce(submode,''), freq_mhz,
                    coalesce(rst_sent,''), coalesce(rst_rcvd,''), station_callsign, coalesce(nullif(operator,''), station_callsign),
                    coalesce(my_grid,''), coalesce(grid,''), coalesce(name,''), coalesce(qth,''), coalesce(comment,''), tx_pwr,
                    coalesce(pota_ref,''), coalesce(wwff_ref,''), coalesce(sota_ref,''), coalesce(iota,''), coalesce(sig,''), coalesce(sig_info,''),
                    coalesce(my_pota_ref,''), coalesce(my_wwff_ref,''), coalesce(my_sota_ref,''), coalesce(my_sig,''), coalesce(my_sig_info,''),
                    name_ascii, qth_ascii, comment_ascii
             FROM qso WHERE uuid = ?1 AND deleted_at IS NULL",
            [uuid],
            |r| {
                let mut v: Vec<String> = Vec::new();
                for i in 0..31 {
                    let s: Option<String> = match i {
                        6 => r.get::<_, Option<f64>>(i)?.map(|f| {
                            let s = format!("{f:.6}");
                            s.trim_end_matches('0').trim_end_matches('.').to_string()
                        }),
                        16 => r.get::<_, Option<f64>>(i)?.map(|p| if p.fract() == 0.0 { format!("{}", p as i64) } else { format!("{p}") }),
                        _ => r.get::<_, Option<String>>(i)?,
                    };
                    v.push(s.unwrap_or_default());
                }
                Ok(v)
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(v) = row else { return Ok(None) };
    // „2026-11-23T10:15:00.000Z” → 20261123 / 101500
    let dt = |s: &str| -> (String, String) {
        let d: String = s.get(..10).unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
        let t: String = s.get(11..19).unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
        (d, t)
    };
    let (d_on, t_on) = dt(&v[1]);
    let (d_off, t_off) = dt(&v[2]);
    let pick = |i: usize, a: usize| if ascii && !v[a].is_empty() { v[a].clone() } else { v[i].clone() };
    let mut r = String::new();
    field(&mut r, "CALL", &v[0].to_uppercase());
    field(&mut r, "QSO_DATE", &d_on);
    field(&mut r, "TIME_ON", &t_on);
    field(&mut r, "QSO_DATE_OFF", &d_off);
    field(&mut r, "TIME_OFF", &t_off);
    field(&mut r, "BAND", &v[3].to_lowercase());
    field(&mut r, "FREQ", &v[6]);
    field(&mut r, "MODE", &v[4].to_uppercase());
    field(&mut r, "SUBMODE", &v[5].to_uppercase());
    field(&mut r, "RST_SENT", &v[7]);
    field(&mut r, "RST_RCVD", &v[8]);
    field(&mut r, "STATION_CALLSIGN", &v[9].to_uppercase());
    field(&mut r, "OPERATOR", &v[10].to_uppercase());
    field(&mut r, "MY_GRIDSQUARE", &v[11]);
    field(&mut r, "GRIDSQUARE", &v[12]);
    field(&mut r, "NAME", &pick(13, 28));
    field(&mut r, "QTH", &pick(14, 29));
    field(&mut r, "COMMENT", &pick(15, 30));
    field(&mut r, "TX_PWR", &v[16]);
    for (i, k) in [(17, "POTA_REF"), (18, "WWFF_REF"), (19, "SOTA_REF"), (20, "IOTA"), (21, "SIG"), (22, "SIG_INFO"), (23, "MY_POTA_REF"),
        (24, "MY_WWFF_REF"), (25, "MY_SOTA_REF"), (26, "MY_SIG"), (27, "MY_SIG_INFO")]
    {
        field(&mut r, k, &v[i]);
    }
    r.push_str("<EOR>");
    Ok(Some((r, v[9].to_uppercase())))
}

/// Datagram in the target's format.
pub fn datagram(format: &str, rec: &str) -> Vec<u8> {
    if format == "wsjtx" {
        // NetworkMessage: magic, schema 3, type 12 (Logged ADIF), id (QByteArray UTF-8), ADIF with a header
        let adif = format!("<adif_ver:5>3.1.0\n<programid:{}>{}\n<EOH>\n{rec}", OUR_ID.len(), OUR_ID);
        let mut b = Vec::new();
        for x in [0xADBC_CBDAu32, 3, 12] {
            b.extend(x.to_be_bytes());
        }
        for s in [OUR_ID, adif.as_str()] {
            b.extend((s.len() as u32).to_be_bytes());
            b.extend(s.as_bytes());
        }
        b
    } else {
        rec.as_bytes().to_vec()
    }
}

/// Result of sending to one target.
#[derive(Serialize, Debug)]
pub struct Sent {
    pub target: String,
    pub ok: bool,
    pub error: Option<String>,
}

/// Sends a QSO to the enabled targets matching its station callsign; with at least one success — `udp_sent_at`.
/// `from_udp` — QSO received from WSJT-X: only targets with `from_udp` (manual "Send again" and the window — all).
pub fn send(conn: &Connection, uuid: &str, ts: &[Target], from_udp: bool) -> Result<Vec<Sent>, String> {
    let mut out = Vec::new();
    let active: Vec<&Target> = ts.iter().filter(|t| t.enabled && (!from_udp || t.from_udp)).collect();
    if active.is_empty() {
        return Ok(out);
    }
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| tr!("UDP socket: {e}", "gniazdo UDP: {e}"))?;
    let _ = sock.set_multicast_ttl_v4(1);
    for t in active {
        let Some((rec, st)) = record(conn, uuid, t.ascii)? else { return Ok(out) };
        if !t.profiles.is_empty() && !t.profiles.iter().any(|p| p.trim().eq_ignore_ascii_case(&st)) {
            continue;
        }
        let res = (t.host.as_str(), t.port)
            .to_socket_addrs()
            .map_err(|e| format!("{}:{}: {e}", t.host, t.port))
            .and_then(|mut a| a.find(|x| x.is_ipv4()).ok_or_else(|| tr!("{}: no IPv4 address", "{}: brak adresu IPv4", t.host)))
            .and_then(|addr| sock.send_to(&datagram(&t.format, &rec), addr).map_err(|e| format!("{addr}: {e}")));
        out.push(Sent { target: t.name.clone(), ok: res.is_ok(), error: res.err() });
    }
    if out.iter().any(|s| s.ok) {
        conn.execute("UPDATE qso SET udp_sent_at = ?2 WHERE uuid = ?1", rusqlite::params![uuid, crate::db::now_iso()]).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adif_record() {
        let dir = std::env::temp_dir().join(format!("logger-test-udpout-{}-{}", std::process::id(), crate::db::now_iso().replace(':', "")));
        let conn = crate::db::open(&dir.join("log.sqlite")).unwrap();
        conn.execute_batch(
            "INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode, rst_sent, rst_rcvd,
                              name, qth, my_grid, tx_pwr, pota_ref, sync_state, source, created_at, updated_at, name_ascii, qth_ascii)
             VALUES ('u1', 'SN0LPU', 'SQ8BWM', 'sp9jmp', '2026-11-23T10:15:07.000Z', '2026-11-23T10:16:00.000Z', 3.7294, '80M', 'SSB', 'LSB',
                     '59', '57', 'Łukasz', 'Łódź', 'KO11BB', 100, 'PL-0001', 'local', 'manual', 'a', 'a', 'Lukasz', 'Lodz');",
        )
        .unwrap();
        let (r, st) = record(&conn, "u1", false).unwrap().unwrap();
        assert_eq!(st, "SN0LPU");
        assert!(r.starts_with("<CALL:6>SP9JMP <QSO_DATE:8>20261123 <TIME_ON:6>101507 "), "{r}");
        assert!(r.contains("<BAND:3>80m ") && r.contains("<FREQ:6>3.7294 ") && r.contains("<MODE:3>SSB <SUBMODE:3>LSB "), "{r}");
        assert!(r.contains("<STATION_CALLSIGN:6>SN0LPU <OPERATOR:6>SQ8BWM "), "{r}");
        assert!(r.contains("<NAME:6>Łukasz ") && r.contains("<QTH:4>Łódź "), "length in characters: {r}");
        assert!(r.contains("<TX_PWR:3>100 ") && r.contains("<POTA_REF:7>PL-0001 ") && r.ends_with("<EOR>"), "{r}");
        let (a, _) = record(&conn, "u1", true).unwrap().unwrap();
        assert!(a.contains("<NAME:6>Lukasz ") && a.contains("<QTH:4>Lodz "), "{a}");
        let w = datagram("wsjtx", &r);
        assert_eq!(&w[..12], &[0xAD, 0xBC, 0xCB, 0xDA, 0, 0, 0, 3, 0, 0, 0, 12]);
        match crate::wsjtx::parse(&w) {
            Some(crate::wsjtx::Msg::Adif { id, adif }) => {
                assert_eq!(id, OUR_ID);
                assert_eq!(crate::wsjtx::parse_adif(&adif)[0].get("call").map(String::as_str), Some("SP9JMP"));
            }
            _ => panic!("WSJT-X datagram unreadable for our parser"),
        }
        assert!(record(&conn, "missing", false).unwrap().is_none());
    }
}
