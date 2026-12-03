//! ADIF files (.adi): import of QSOs logged in another program (e.g. Ham2K PoLo on a phone).
//!
//! - first a plan (nothing written): QSOs to add, duplicates, errors, and for each group of QSOs (station callsign +
//!   locator + activation references) the location they go to — an existing one or a new one made from the file;
//! - overrides from the window, applied to the file's fields before anything else: a value always, only when empty, or
//!   appended (e.g. a note at the end of COMMENT); STATION_CALLSIGN for all QSOs;
//! - text: UTF-8, otherwise Windows-1250 or ISO-8859-2 (whichever gives more Polish letters); numeric entities `&#322;`
//!   (PoLo writes every non-ASCII character this way) are decoded; field length in characters, or in bytes when the
//!   file was written that way;
//! - PoLo writes one QSO with several references (P2P, several parks) as several rows one second apart — rows of the
//!   same station, call, band and day within 5 s are one QSO with the references joined;
//! - references: SIG/MY_SIG POTA, WWFF, SOTA go to their own fields (as the logger keeps them), LLOTA_REF /
//!   MY_LLOTA_REF (PoLo) to SIG/MY_SIG LLOTA when that pair is free;
//! - duplicate: the same station callsign, call and band within ±2 minutes of a QSO already in the log;
//! - QSOs saved like any new one (source "adif"): they go to Wavelog unless the window says otherwise; Wavelog refuses
//!   a QSO it already has, and the upload links to it instead (sync.rs).

use crate::adif::{adif_pair, main_mode, to_ascii};
use crate::db;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

/// One ADIF record: lower-case field names → values (trimmed, entities decoded).
pub type Rec = BTreeMap<String, String>;

const CP1250: &str = "€\u{FFFD}‚\u{FFFD}„…†‡\u{FFFD}‰Š‹ŚŤŽŹ\u{FFFD}‘’“”•–—\u{FFFD}™š›śťžź\u{A0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{AD}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
const ISO8859_2: &str = "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8A}\u{8B}\u{8C}\u{8D}\u{8E}\u{8F}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9A}\u{9B}\u{9C}\u{9D}\u{9E}\u{9F}\u{A0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{AD}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";

fn single_byte(bytes: &[u8], table: &str) -> String {
    let t: Vec<char> = table.chars().collect();
    bytes.iter().map(|&b| if b < 128 { b as char } else { t[(b - 128) as usize] }).collect()
}

/// File bytes → text and the encoding name.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_string(), "UTF-8");
    }
    let pl = |s: &str| s.chars().filter(|c| "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ".contains(*c)).count();
    let (a, b) = (single_byte(bytes, CP1250), single_byte(bytes, ISO8859_2));
    if pl(&b) > pl(&a) { (b, "ISO-8859-2") } else { (a, "Windows-1250") }
}

/// `&#322;` / `&#x142;` → ł (other text unchanged).
fn entities(s: &str) -> String {
    if !s.contains("&#") {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 2..];
        let decoded = tail.find(';').filter(|&j| j > 0 && j <= 8).and_then(|j| {
            let num = &tail[..j];
            let code = match num.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => num.parse::<u32>().ok(),
            };
            code.and_then(char::from_u32).map(|c| (c, j))
        });
        match decoded {
            Some((c, j)) => {
                out.push(c);
                rest = &tail[j + 1..];
            }
            None => {
                out.push_str("&#");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Records and header fields. The header is the text before `<EOH>` unless the file starts with `<`.
pub fn parse(text: &str) -> (Vec<Rec>, Rec) {
    let chars: Vec<char> = text.chars().collect();
    // byte offset of each character (and of the end) — for files that count the length in bytes
    let mut offs: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    offs.push(text.len());
    let has_header = !text.trim_start().starts_with('<');
    let (mut recs, mut header, mut cur) = (Vec::new(), Rec::new(), Rec::new());
    let mut in_header = has_header;
    let ends_ok = |k: usize| k >= chars.len() || chars[k] == '<' || chars[k].is_whitespace();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '<' {
            i += 1;
            continue;
        }
        let Some(end) = chars[i..].iter().position(|c| *c == '>').map(|e| i + e) else { break };
        let tag: String = chars[i + 1..end].iter().collect();
        let mut parts = tag.split(':');
        let name = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let len: Option<usize> = parts.next().and_then(|l| l.trim().parse().ok());
        match (name.as_str(), len) {
            ("eoh", _) => {
                header.append(&mut cur);
                in_header = false;
                i = end + 1;
                continue;
            }
            ("eor", _) => {
                if !in_header && !cur.is_empty() {
                    recs.push(std::mem::take(&mut cur));
                }
                i = end + 1;
                continue;
            }
            (_, None) | ("", _) => {
                i = end + 1;
                continue;
            }
            _ => {}
        }
        let n = len.unwrap_or(0);
        let start = end + 1;
        // length in characters (ADIF, Wavelog); when that does not end at a tag but the byte count does — bytes
        let mut stop = (start + n).min(chars.len());
        if !ends_ok(stop) {
            let want = offs[start.min(chars.len())] + n;
            if let Some(k) = offs.iter().position(|&o| o == want) {
                if ends_ok(k) {
                    stop = k;
                }
            }
        }
        let val: String = chars[start..stop].iter().collect();
        let val = entities(val.trim());
        if !val.is_empty() {
            cur.insert(name, val);
        }
        i = stop;
    }
    if in_header {
        // header without <EOH> — treat it as records
        header.clear();
    }
    if !cur.is_empty() && cur.contains_key("call") && !in_header {
        recs.push(cur);
    }
    (recs, header)
}

fn secs(t: &str) -> Option<i64> {
    let t: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
    let t = if t.len() == 4 { format!("{t}00") } else { t };
    let h: i64 = t.get(0..2)?.parse().ok()?;
    let m: i64 = t.get(2..4)?.parse().ok()?;
    let s: i64 = t.get(4..6)?.parse().ok()?;
    Some(h * 3600 + m * 60 + s)
}


fn join_list(a: &str, b: &str) -> String {
    let mut v: Vec<String> = Vec::new();
    for x in a.split(',').chain(b.split(',')).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()) {
        if !v.iter().any(|y| y.eq_ignore_ascii_case(&x)) {
            v.push(x);
        }
    }
    v.join(",")
}

/// Fields in which the rows of one split QSO differ: times and references.
const SPLIT_TIMES: &[&str] = &["time_on", "time_off", "qso_date_off"];
const SPLIT_REFS: &[&str] = &["sig", "sig_info", "my_sig", "my_sig_info", "pota_ref", "wwff_ref", "sota_ref", "my_pota_ref", "my_wwff_ref",
    "my_sota_ref", "llota_ref", "my_llota_ref", "iota"];

/// Rows of one QSO split by reference (PoLo: +1 s per row) → one record: everything else equal, start within 5 s, and
/// the references differ (identical rows are a duplicate, not a split). Returns the records and the number of rows joined.
pub fn merge_split(recs: Vec<Rec>) -> (Vec<Rec>, usize) {
    let rest = |r: &Rec| -> Vec<(String, String)> {
        r.iter().filter(|(k, _)| !SPLIT_TIMES.contains(&k.as_str()) && !SPLIT_REFS.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.to_uppercase())).collect()
    };
    let refs = |r: &Rec| -> Vec<String> { SPLIT_REFS.iter().map(|k| r.get(*k).map(|v| v.to_uppercase()).unwrap_or_default()).collect() };
    let (mut out, mut merged): (Vec<Rec>, usize) = (Vec::new(), 0);
    for r in recs {
        let t = r.get("time_on").and_then(|t| secs(t));
        let same = out.last().is_some_and(|p: &Rec| {
            matches!((p.get("time_on").and_then(|x| secs(x)), t), (Some(a), Some(b)) if (a - b).abs() <= 5)
                && r.contains_key("call") && rest(p) == rest(&r) && refs(p) != refs(&r)
        });
        if !same {
            out.push(r);
            continue;
        }
        merged += 1;
        let p = out.last_mut().unwrap();
        let sig_of = |x: &Rec, k: &str| x.get(k).map(|s| s.trim().to_uppercase()).filter(|s| !s.is_empty());
        let same_sig = (sig_of(p, "sig").is_some() && sig_of(p, "sig") == sig_of(&r, "sig"), sig_of(p, "my_sig").is_some() && sig_of(p, "my_sig") == sig_of(&r, "my_sig"));
        for (k, v) in r {
            let list = match k.as_str() {
                // SIG_INFO lists only under the same SIG (PoLo: POTA rows); another SIG keeps the first row's pair
                "sig_info" => same_sig.0,
                "my_sig_info" => same_sig.1,
                _ => k.ends_with("_ref"),
            };
            if list {
                let joined = join_list(p.get(&k).map(|s| s.as_str()).unwrap_or(""), &v);
                p.insert(k, joined);
            } else {
                p.entry(k).or_insert(v);
            }
        }
    }
    (out, merged)
}

/// References as the logger keeps them: SIG POTA/WWFF/SOTA → their own fields, SIG IOTA → IOTA, LLOTA_REF → SIG LLOTA.
/// LLOTA reference in the current form: "PL-0137" (PoLo before 2026, older logs) → "LLPL-0137" — the program adds "LL" to
/// the country code (llota.app rules). Anything else (already with "LL", other shapes) stays as it is.
fn llota_ref(s: &str) -> String {
    let v = s.trim().to_uppercase();
    let ok = v.split_once('-').is_some_and(|(c, n)| (1..=3).contains(&c.len()) && c.chars().all(|x| x.is_ascii_alphanumeric())
        && !n.is_empty() && n.chars().all(|x| x.is_ascii_digit()));
    if ok && !v.starts_with("LL") { format!("LL{v}") } else { s.trim().to_string() }
}

pub fn normalize(r: &mut Rec) {
    for side in ["", "my_"] {
        let sig = r.get(&format!("{side}sig")).map(|s| s.trim().to_uppercase()).unwrap_or_default();
        let info = r.get(&format!("{side}sig_info")).cloned().unwrap_or_default();
        let own = match sig.as_str() {
            "POTA" => Some("pota_ref"),
            "WWFF" => Some("wwff_ref"),
            "SOTA" => Some("sota_ref"),
            "IOTA" if side.is_empty() => Some("iota"),
            _ => None,
        };
        if let Some(f) = own {
            let k = format!("{side}{f}");
            let joined = if f == "iota" { r.get(&k).cloned().unwrap_or(info.clone()) } else { join_list(r.get(&k).map(|s| s.as_str()).unwrap_or(""), &info) };
            if !joined.is_empty() {
                r.insert(k, joined);
            }
            r.remove(&format!("{side}sig"));
            r.remove(&format!("{side}sig_info"));
        }
        let ll = format!("{side}llota_ref");
        if let Some(list) = r.get(&ll).cloned() {
            let free = !r.contains_key(&format!("{side}sig"));
            let same = r.get(&format!("{side}sig")).is_some_and(|s| s.eq_ignore_ascii_case("LLOTA"));
            if free {
                r.insert(format!("{side}sig"), "LLOTA".into());
                r.insert(format!("{side}sig_info"), list.split(',').next().unwrap_or("").trim().to_string());
            }
            if free || same {
                r.remove(&ll);
            } else {
                let fixed: Vec<String> = list.split(',').map(llota_ref).collect();
                r.insert(ll, fixed.join(","));
            }
        }
        if r.get(&format!("{side}sig")).is_some_and(|s| s.trim().eq_ignore_ascii_case("LLOTA")) {
            let k = format!("{side}sig_info");
            if let Some(v) = r.get(&k).map(|v| llota_ref(v)) {
                r.insert(k, v);
            }
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct Override {
    pub field: String,
    pub value: String,
    /// "always" | "empty" (only when the file has no value) | "append" (at the end, after a space)
    pub mode: String,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Opts {
    pub overrides: Vec<Override>,
    /// group key → location id; 0 — a new location made from the file
    pub locations: HashMap<String, i64>,
    /// false — saved with "do not send to Wavelog"
    pub wavelog: Option<bool>,
}

pub fn apply_overrides(r: &mut Rec, ov: &[Override]) {
    for o in ov {
        let k = o.field.trim().to_ascii_lowercase();
        let v = o.value.trim();
        if k.is_empty() {
            continue;
        }
        let cur = r.get(&k).cloned().unwrap_or_default();
        let new = match o.mode.as_str() {
            "empty" if !cur.is_empty() => continue,
            "append" if !cur.is_empty() && !v.is_empty() => format!("{cur} {v}"),
            _ => v.to_string(),
        };
        if new.is_empty() {
            r.remove(&k);
        } else {
            r.insert(k, new);
        }
    }
}

/// Location key of a record: callsign, locator, references (upper case).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct LocKey {
    call: String,
    grid: String,
    pota: String,
    wwff: String,
    sota: String,
    sig: String,
    info: String,
}

impl LocKey {
    fn of(r: &Rec) -> LocKey {
        let g = |k: &str| r.get(k).map(|v| v.trim().to_uppercase()).unwrap_or_default();
        LocKey { call: g("station_callsign"), grid: g("my_gridsquare"), pota: g("my_pota_ref"), wwff: g("my_wwff_ref"), sota: g("my_sota_ref"),
            sig: g("my_sig"), info: g("my_sig_info") }
    }
    fn id(&self) -> String {
        format!("{}|{}|{}|{}|{}|{}|{}", self.call, self.grid, self.pota, self.wwff, self.sota, self.sig, self.info)
    }
    fn refs(&self) -> Vec<String> {
        [("POTA", &self.pota), ("WWFF", &self.wwff), ("SOTA", &self.sota)].iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k} {v}"))
            .chain((!self.sig.is_empty()).then(|| format!("{} {}", self.sig, self.info))).collect()
    }
}

fn same_list(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let mut v: Vec<String> = s.split(',').map(|x| x.trim().to_uppercase()).filter(|x| !x.is_empty()).collect();
        v.sort();
        v
    };
    norm(a) == norm(b)
}

/// The existing location for a key: same callsign and references, locator matching (common prefix up to 6); without
/// references and locator — the default (★) one.
fn find_location(conn: &Connection, k: &LocKey) -> Result<Option<(i64, String)>, String> {
    let mut st = conn
        .prepare("SELECT id, name, grid, my_pota_ref, my_wwff_ref, my_sota_ref, my_sig, my_sig_info, active FROM location WHERE callsign = ?1 ORDER BY active DESC, id")
        .map_err(|e| e.to_string())?;
    let rows: Vec<(i64, String, String, String, String, String, String, String)> = st
        .query_map([&k.call], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    if k.grid.is_empty() && k.refs().is_empty() {
        return Ok(rows.first().map(|r| (r.0, r.1.clone())));
    }
    // a location with a matching locator before one without a locator (which would match any)
    let mut rows = rows;
    rows.sort_by_key(|r| r.2.trim().is_empty());
    Ok(rows
        .iter()
        .find(|r| {
            same_list(&r.3, &k.pota) && same_list(&r.4, &k.wwff) && same_list(&r.5, &k.sota) && r.6.eq_ignore_ascii_case(&k.sig)
                && r.7.eq_ignore_ascii_case(&k.info) && (k.grid.is_empty() || !crate::wsjtx::grid_mismatch(&k.grid, &r.2))
        })
        .map(|r| (r.0, r.1.clone())))
}

#[derive(Serialize, Debug)]
pub struct Group {
    pub key: String,
    pub callsign: String,
    pub grid: String,
    pub refs: Vec<String>,
    pub n: usize,
    /// chosen location (None — a new one from the file)
    pub location: Option<i64>,
    /// the existing location matching the file (None — there is none)
    pub matched: Option<i64>,
    pub name: String,
    /// the callsign's locations to choose from: (id, name)
    pub choices: Vec<(i64, String)>,
}

#[derive(Serialize, Debug, Default)]
pub struct Plan {
    pub encoding: String,
    pub program: String,
    /// rows in the file and rows joined into others (PoLo: one QSO with several references)
    pub rows: usize,
    pub merged: usize,
    pub groups: Vec<Group>,
    pub new: usize,
    pub dups: usize,
    pub errors: usize,
    pub ex_new: Vec<String>,
    pub ex_dup: Vec<String>,
    pub ex_err: Vec<String>,
    /// fields present in the file (upper case) with counts — for the override list in the window
    pub fields: Vec<(String, usize)>,
    /// after the import: added QSOs and new locations
    pub added: usize,
    pub locations_created: Vec<String>,
}

fn desc(r: &Rec) -> String {
    let g = |k: &str| r.get(k).cloned().unwrap_or_default();
    let t = g("time_on");
    format!("{} {}:{} {} {} {} [{}]", g("qso_date"), t.get(0..2).unwrap_or(""), t.get(2..4).unwrap_or(""), g("call").to_uppercase(), g("band").to_lowercase(),
        g("mode").to_uppercase(), g("station_callsign").to_uppercase()).replace("  ", " ")
}

/// A record → QSO for the database (location set by the caller) and the fields left for `adif_extra`.
fn to_qso(r: &Rec, wavelog: bool) -> Result<(db::QsoIn, Map<String, Value>), String> {
    let g = |k: &str| r.get(k).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    let call = g("call").ok_or_else(|| tr!("no callsign of the other station (CALL)", "brak znaku korespondenta (CALL)"))?.to_uppercase();
    let date = g("qso_date").ok_or_else(|| tr!("no QSO_DATE", "brak QSO_DATE"))?;
    let time = g("time_on").ok_or_else(|| tr!("no TIME_ON", "brak TIME_ON"))?;
    let start = crate::wsjtx::iso(&date, &time).ok_or_else(|| tr!("bad QSO time", "zły czas łączności"))?;
    let end = match (g("qso_date_off").or_else(|| g("qso_date")), g("time_off")) {
        (Some(d), Some(t)) => crate::wsjtx::iso(&d, &t).filter(|e| e.as_str() >= start.as_str()),
        _ => None,
    };
    let st = g("station_callsign").ok_or_else(|| tr!("unknown station callsign (no STATION_CALLSIGN)", "nie wiadomo, na jaki znak (brak STATION_CALLSIGN)"))?.to_uppercase();
    let freq: Option<f64> = g("freq").and_then(|v| v.parse().ok()).filter(|f: &f64| *f > 0.0);
    let band = g("band").map(|b| b.to_lowercase()).or_else(|| freq.map(db::band_of).filter(|b| !b.is_empty()));
    let (mode, submode) = adif_pair(&g("mode").unwrap_or_default(), &g("submode").unwrap_or_default());
    // the international version when the file has one (QLog, ADX-style exports)
    let intl = |k: &str| g(&format!("{k}_intl")).or_else(|| g(k));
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
        name: intl("name"),
        qth: intl("qth"),
        grid: g("gridsquare"),
        pota: g("pota_ref"),
        wwff: g("wwff_ref"),
        sota: g("sota_ref"),
        iota: g("iota"),
        sig: g("sig"),
        sig_info: g("sig_info"),
        comment: intl("comment"),
        group_uuid: None,
        location_id: None,
        wavelog: Some(wavelog),
        operator: g("operator"),
    };
    db::check(&q)?;
    // fields with their own place (columns, the location) — the rest to adif_extra, nothing is lost
    let known = ["call", "qso_date", "time_on", "qso_date_off", "time_off", "station_callsign", "operator", "freq", "band", "mode", "submode",
        "tx_pwr", "rst_sent", "rst_rcvd", "name", "name_intl", "qth", "qth_intl", "gridsquare", "pota_ref", "wwff_ref", "sota_ref", "iota", "sig",
        "sig_info", "comment", "comment_intl", "notes", "notes_intl", "country", "country_intl", "dxcc", "my_gridsquare", "my_pota_ref",
        "my_wwff_ref", "my_sota_ref", "my_sig", "my_sig_info"];
    let extra: Map<String, Value> = r.iter().filter(|(k, v)| !known.contains(&k.as_str()) && !v.trim().is_empty())
        .map(|(k, v)| (k.clone(), Value::String(v.trim().to_string()))).collect();
    Ok((q, extra))
}

/// A QSO already in the log that this one duplicates: the same station callsign, call, band and main mode within ±2 minutes,
/// the closest one not yet claimed by another QSO of the file (two real QSOs a minute apart do not vanish into one).
/// The query goes through the `call` index with a time range — not a scan of the whole log per QSO.
fn dup_of(conn: &Connection, q: &db::QsoIn, claimed: &std::collections::HashSet<String>) -> Result<Option<String>, String> {
    let Some(start) = db::to_utc_iso(&q.start_time).and_then(|s| chrono::DateTime::parse_from_rfc3339(&s).ok()) else { return Ok(None) };
    let fmt = |d: chrono::DateTime<chrono::FixedOffset>| d.with_timezone(&chrono::Utc).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let w = chrono::Duration::seconds(120);
    let mut st = conn
        .prepare_cached(
            // `+station_callsign`: not through the station index (tens of thousands of rows per callsign; without
            // statistics SQLite picked it over the `call` index — a 50 000-row plan took over 10 minutes)
            "SELECT uuid, coalesce(mode,''), coalesce(submode,''), start_utc FROM qso WHERE deleted_at IS NULL AND call = ?1 AND +station_callsign = ?2
               AND coalesce(band,'') = coalesce(?3,'') AND start_utc BETWEEN ?4 AND ?5",
        )
        .map_err(|e| e.to_string())?;
    let want = main_mode(q.mode.as_deref().unwrap_or(""), q.submode.as_deref().unwrap_or(""));
    let rows: Vec<(String, String, String, String)> = st
        .query_map(rusqlite::params![q.callsign, q.st, q.band, fmt(start - w), fmt(start + w)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    let dist = |t: &str| chrono::DateTime::parse_from_rfc3339(t).map(|d| (d - start).num_milliseconds().abs()).unwrap_or(i64::MAX);
    Ok(rows
        .into_iter()
        .filter(|(u, m, sm, _)| !claimed.contains(u) && main_mode(m, sm) == want)
        .min_by_key(|(_, _, _, t)| dist(t))
        .map(|r| r.0))
}

const EXAMPLES: usize = 8;

/// The plan, and with `write` — the import itself. `bytes` — the file.
pub fn run(conn: &Connection, bytes: &[u8], opts: &Opts, write: bool) -> Result<Plan, String> {
    let (text, enc) = decode(bytes);
    let (rows, header) = parse(&text);
    let mut plan = Plan { encoding: enc.into(), rows: rows.len(), ..Default::default() };
    plan.program = [header.get("programid"), header.get("programversion")].into_iter().flatten().cloned().collect::<Vec<_>>().join(" ");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for r in &rows {
        for k in r.keys() {
            *counts.entry(k.to_ascii_uppercase()).or_default() += 1;
        }
    }
    plan.fields = counts.into_iter().collect();
    let mut recs: Vec<Rec> = rows;
    for r in &mut recs {
        apply_overrides(r, &opts.overrides);
    }
    let (mut recs, merged) = merge_split(recs);
    plan.merged = merged;
    for r in &mut recs {
        normalize(r);
    }
    let wavelog = opts.wavelog != Some(false);
    let parsed: Vec<Result<(db::QsoIn, Map<String, Value>), String>> = recs.iter().map(|r| to_qso(r, wavelog)).collect();
    // groups by location key (records without errors), in the order of first appearance
    let mut order: Vec<LocKey> = Vec::new();
    let mut members: HashMap<LocKey, Vec<usize>> = HashMap::new();
    for (i, r) in recs.iter().enumerate() {
        if parsed[i].is_err() {
            continue;
        }
        let k = LocKey::of(r);
        if !members.contains_key(&k) {
            order.push(k.clone());
        }
        members.entry(k).or_default().push(i);
    }
    let mut loc_of: HashMap<LocKey, Option<i64>> = HashMap::new();
    for k in &order {
        let matched = if k.call.is_empty() { None } else { find_location(conn, k)? };
        let mut st = conn.prepare("SELECT id, name FROM location WHERE callsign = ?1 ORDER BY active DESC, name").map_err(|e| e.to_string())?;
        let choices: Vec<(i64, String)> = st.query_map([&k.call], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|e| e.to_string())?
            .collect::<Result<_, _>>().map_err(|e| e.to_string())?;
        let chosen = match opts.locations.get(&k.id()) {
            Some(0) => None,
            Some(id) if choices.iter().any(|c| c.0 == *id) => Some(*id),
            _ => matched.as_ref().map(|m| m.0),
        };
        let name = match chosen {
            Some(id) => choices.iter().find(|c| c.0 == id).map(|c| c.1.clone()).unwrap_or_default(),
            None if !k.refs().is_empty() => format!("Aktywacja {}", k.refs().join(" · ")),
            None if k.grid.is_empty() => "bez lokatora".into(),
            None => k.grid.clone(),
        };
        loc_of.insert(k.clone(), chosen);
        plan.groups.push(Group { key: k.id(), callsign: k.call.clone(), grid: k.grid.clone(), refs: k.refs(), n: members[k].len(), location: chosen,
            matched: matched.map(|m| m.0), name, choices });
    }
    // what goes in, what is a duplicate, what is wrong
    let mut todo: Vec<(usize, db::QsoIn, Map<String, Value>)> = Vec::new();
    let mut claimed: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut in_file: std::collections::HashSet<(String, String, Option<String>, String, String)> = std::collections::HashSet::new();
    for (i, (r, res)) in recs.iter().zip(parsed).enumerate() {
        match res {
            Err(e) => {
                plan.errors += 1;
                if plan.ex_err.len() < EXAMPLES {
                    plan.ex_err.push(format!("{} — {e}", desc(r)));
                }
            }
            Ok((q, extra)) => {
                // the same row twice in the file (to the second) — a duplicate; QSOs a little apart are kept
                let s = db::to_utc_iso(&q.start_time).unwrap_or_default();
                let twice = !in_file.insert((q.st.clone(), q.callsign.clone(), q.band.clone(), q.mode.clone().unwrap_or_default(), s.get(..19).unwrap_or("").to_string()));
                let in_log = if twice { None } else { dup_of(conn, &q, &claimed)? };
                if twice || in_log.is_some() {
                    if let Some(u) = in_log {
                        claimed.insert(u);
                    }
                    plan.dups += 1;
                    if plan.ex_dup.len() < EXAMPLES {
                        plan.ex_dup.push(desc(r));
                    }
                } else {
                    plan.new += 1;
                    if plan.ex_new.len() < EXAMPLES {
                        plan.ex_new.push(desc(r));
                    }
                    todo.push((i, q, extra));
                }
            }
        }
    }
    if !write || todo.is_empty() {
        return Ok(plan);
    }
    // new locations first (each in its own transaction, as from the window), then the QSOs in one transaction
    let mut created: HashMap<LocKey, i64> = HashMap::new();
    for k in &order {
        if loc_of[k].is_some() || !todo.iter().any(|(i, _, _)| LocKey::of(&recs[*i]) == *k) {
            continue;
        }
        // another group of the file may have just created it (e.g. KO11EG and KO11EG41 — the same location)
        if let Some((id, _)) = find_location(conn, k)? {
            created.insert(k.clone(), id);
            continue;
        }
        let account_id: Option<i64> = conn
            .query_row("SELECT account_id FROM location WHERE callsign = ?1 AND account_id IS NOT NULL ORDER BY active DESC, id LIMIT 1", [&k.call], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        let grid: String = k.grid.chars().take(8).collect();
        let li = db::LocationIn { callsign: k.call.clone(), grid: grid.clone(), pota: k.pota.clone(), wwff: k.wwff.clone(), sota: k.sota.clone(),
            sig: k.sig.clone(), sig_info: k.info.clone(), account_id, ..Default::default() };
        let id = match db::add_location(conn, &li) {
            Ok(id) => id,
            // the file's locator is not one the logger accepts (e.g. 10 characters cut to 8 is still odd) — without it
            Err(e) if e.starts_with("loc.err.grid") => db::add_location(conn, &db::LocationIn { grid: String::new(), ..li })?,
            Err(e) => return Err(tr!("new location {} {}: {e}", "nowa lokalizacja {} {}: {e}", k.call, [vec![k.grid.clone()], k.refs()].concat().join(" "))),
        };
        let name: String = conn.query_row("SELECT name FROM location WHERE id = ?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?;
        eprintln!("ADIF import: new location {id} {} ({name})", k.call);
        plan.locations_created.push(format!("{} — {name}", k.call));
        created.insert(k.clone(), id);
    }
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    for (i, mut q, extra) in todo {
        let r = &recs[i];
        let k = LocKey::of(r);
        q.location_id = loc_of[&k].or_else(|| created.get(&k).copied());
        let uuid = db::add_qso_src(&tx, &q, "adif").map_err(|e| format!("{}: {e}", desc(r)))?;
        let g = |k: &str| r.get(&format!("{k}_intl")).or_else(|| r.get(k)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let dxcc: Option<i64> = r.get("dxcc").and_then(|d| d.trim().parse().ok());
        let notes = g("notes");
        // "send to Wavelog": the "send" decision — a new QSO from an import ("local") would not go on its own
        // (db::sendable_source: only the window and WSJT-X)
        tx.execute(
            "UPDATE qso SET adif_extra = ?2, notes = ?3, notes_ascii = ?4, country = ?5, dxcc = ?6,
                            sync_state = CASE WHEN ?7 AND sync_state = 'local' THEN 'send' ELSE sync_state END WHERE uuid = ?1",
            rusqlite::params![uuid, Value::Object(extra).to_string(), notes, notes.as_deref().and_then(to_ascii), g("country"), dxcc, wavelog],
        )
        .map_err(|e| e.to_string())?;
        // the QSO keeps the file's locator when it agrees with the location's (KO11EG41 in the location KO11EG, or KO11EG in
        // KO11EG41, or any in a location without a locator) — the location's would lose or invent precision
        if let Some(fg) = r.get("my_gridsquare").map(|v| v.trim().to_uppercase()).filter(|v| !v.is_empty()) {
            let lg: String = tx.query_row("SELECT coalesce(my_grid,'') FROM qso WHERE uuid = ?1", [&uuid], |x| x.get(0)).map_err(|e| e.to_string())?;
            if lg.to_uppercase() != fg && !crate::wsjtx::grid_mismatch(&fg, &lg) {
                tx.execute("UPDATE qso SET my_grid = ?2 WHERE uuid = ?1", rusqlite::params![uuid, fg]).map_err(|e| e.to_string())?;
            }
        }
        plan.added += 1;
    }
    tx.commit().map_err(|e| e.to_string())?;
    eprintln!("ADIF import: {} QSOs added, {} duplicates, {} errors", plan.added, plan.dups, plan.errors);
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding_and_parsing() {
        // PoLo: entities, length counted on the escaped text; header before <EOH>
        let polo = "ADIF for SQ8BWM \n<ADIF_VER:5>3.1.5\n<PROGRAMID:21>Ham2K Portable Logger\n<EOH>\n\
            <CALL:6>SP9XYZ <NAME:11>Pawe&#322; <QSO_DATE:8>20261203 <TIME_ON:6>101500 <EOR>\n";
        let (r, h) = parse(polo);
        assert_eq!(h["programid"], "Ham2K Portable Logger");
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["name"], "Paweł");
        // UTF-8 with the length in characters, and another program's — in bytes
        let (r, _) = parse("<CALL:4>SP9Z <QTH:4>Łódź <EOR>\n<CALL:4>SP9Y <QTH:7>Łódź <EOR>");
        assert_eq!((r[0]["qth"].as_str(), r[1]["qth"].as_str()), ("Łódź", "Łódź"));
        assert!(!r[1].contains_key("eor"));
        // Windows-1250: ł = 0xB3, ś = 0x9C (in ISO-8859-2 0x9C is a control character)
        let (t, enc) = decode(b"<QTH:7>Gda\xF1sk \x9C\xB3 <EOR>");
        assert_eq!((t.as_str(), enc), ("<QTH:7>Gdańsk śł <EOR>", "Windows-1250"));
        let (t, enc) = decode(b"\xA1\xB6\xBC");
        assert_eq!((t.as_str(), enc), ("ĄśŸ".replace('Ÿ', "ź").as_str(), "ISO-8859-2"));
    }

    #[test]
    fn split_rows_and_references() {
        let rec = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Rec>();
        let base = [("call", "SP9XYZ"), ("station_callsign", "SQ8BWM"), ("band", "20m"), ("qso_date", "20261203")];
        let a = rec(&[base.as_slice(), &[("time_on", "101500"), ("sig", "POTA"), ("sig_info", "PL-0001"), ("pota_ref", "PL-0001")]].concat());
        let b = rec(&[base.as_slice(), &[("time_on", "101501"), ("sig", "POTA"), ("sig_info", "PL-0002"), ("pota_ref", "PL-0002")]].concat());
        let c = rec(&[base.as_slice(), &[("time_on", "102000")]].concat());
        let (mut v, merged) = merge_split(vec![a, b, c]);
        assert_eq!((v.len(), merged), (2, 1));
        assert_eq!(v[0]["pota_ref"], "PL-0001,PL-0002");
        normalize(&mut v[0]);
        assert!(!v[0].contains_key("sig") && !v[0].contains_key("sig_info"), "SIG POTA → POTA_REF only: {:?}", v[0]);
        // PoLo with POTA and LLOTA at once: MY_SIG POTA, MY_LLOTA_REF → MY_SIG LLOTA
        let mut r = rec(&[("my_sig", "POTA"), ("my_sig_info", "PL-0371"), ("my_pota_ref", "PL-0371"), ("my_llota_ref", "LLPL-0451"),
            ("sig", "WWFF"), ("sig_info", "SPFF-0026")]);
        normalize(&mut r);
        assert_eq!(r.get("my_pota_ref").map(|s| s.as_str()), Some("PL-0371"));
        assert_eq!((r["my_sig"].as_str(), r["my_sig_info"].as_str()), ("LLOTA", "LLPL-0451"));
        assert_eq!(r["wwff_ref"], "SPFF-0026");
        assert!(!r.contains_key("my_llota_ref") && !r.contains_key("sig"));
        // PoLo 26.2 (May 2026): references without "LL" — completed as on llota.app
        let mut r = rec(&[("my_sig", "LLOTA"), ("my_sig_info", "PL-0137"), ("my_llota_ref", "PL-0137"), ("sig", "llota"), ("sig_info", "es-0033")]);
        normalize(&mut r);
        assert_eq!((r["my_sig_info"].as_str(), r["sig_info"].as_str()), ("LLPL-0137", "LLES-0033"));
        assert!(!r.contains_key("my_llota_ref"));
        let mut r = rec(&[("my_sig", "GMA"), ("my_sig_info", "X-1"), ("my_llota_ref", "PL-0137"), ("sig", "LLOTA"), ("sig_info", "LLPL-0451")]);
        normalize(&mut r);
        assert_eq!((r["my_sig_info"].as_str(), r["my_llota_ref"].as_str(), r["sig_info"].as_str()), ("X-1", "LLPL-0137", "LLPL-0451"));
        assert_eq!(llota_ref("PL0621"), "PL0621");
    }

    #[test]
    fn overrides() {
        let mut r: Rec = [("comment".to_string(), "tnx".to_string()), ("operator".to_string(), "SP9OP".to_string())].into();
        apply_overrides(&mut r, &[
            Override { field: "COMMENT".into(), value: "[PoLo]".into(), mode: "append".into() },
            Override { field: "operator".into(), value: "SQ8BWM".into(), mode: "empty".into() },
            Override { field: "TX_PWR".into(), value: "5".into(), mode: "empty".into() },
            Override { field: "station_callsign".into(), value: "sq8bwa".into(), mode: "always".into() },
        ]);
        assert_eq!((r["comment"].as_str(), r["operator"].as_str(), r["tx_pwr"].as_str(), r["station_callsign"].as_str()),
            ("tnx [PoLo]", "SP9OP", "5", "sq8bwa"));
    }

    fn db_with_locations() -> Connection {
        let c = db::open(std::path::Path::new(":memory:")).unwrap();
        for (grid, pota, active) in [("KO11BB", "", true), ("KO01XH", "PL-0371", false)] {
            db::add_location(&c, &db::LocationIn { callsign: "SQ8BWM".into(), grid: grid.into(), pota: pota.into(), active, ..Default::default() }).unwrap();
        }
        c
    }

    #[test]
    fn plan_and_import() {
        crate::tr::force("en");
        let c = db_with_locations();
        let file = "PoLo\n<PROGRAMID:21>Ham2K Portable Logger <EOH>\n\
            <CALL:6>SP9AAA <QSO_DATE:8>20261203 <TIME_ON:6>101500 <BAND:3>20m <MODE:3>SSB <STATION_CALLSIGN:6>SQ8BWM <MY_GRIDSQUARE:8>KO01XH12 \
              <MY_SIG:4>POTA <MY_SIG_INFO:7>PL-0371 <MY_POTA_REF:7>PL-0371 <NAME:11>Pawe&#322; <NOTES:3>abc <EOR>\n\
            <CALL:6>SP9BBB <QSO_DATE:8>20261203 <TIME_ON:4>1020 <BAND:3>40m <MODE:2>CW <STATION_CALLSIGN:6>SQ8BWM <MY_GRIDSQUARE:6>KO11BB <EOR>\n\
            <CALL:6>SP9CCC <QSO_DATE:8>20261203 <TIME_ON:4>1030 <BAND:3>20m <MODE:3>SSB <STATION_CALLSIGN:6>SQ8BWM <MY_GRIDSQUARE:6>JO90WB \
              <MY_SIG:4>WWFF <MY_SIG_INFO:9>SPFF-0026 <EOR>\n\
            <CALL:6>SP9DDD <QSO_DATE:8>20261203 <BAND:3>20m <STATION_CALLSIGN:6>SQ8BWM <EOR>\n";
        let opts = Opts::default();
        let p = run(&c, file.as_bytes(), &opts, false).unwrap();
        assert_eq!((p.rows, p.new, p.dups, p.errors), (4, 3, 0, 1), "{p:?}");
        assert!(p.ex_err[0].contains("TIME_ON"), "{:?}", p.ex_err);
        assert_eq!(p.program, "Ham2K Portable Logger");
        assert_eq!(p.groups.len(), 3, "no group for the record with an error");
        let g: Vec<(Option<i64>, &str)> = p.groups.iter().map(|g| (g.location, g.name.as_str())).collect();
        assert_eq!(g[0], (Some(2), "Aktywacja POTA PL-0371"), "activation matched by references and locator");
        assert_eq!(g[1].0, Some(1), "home by locator");
        assert_eq!(g[2], (None, "Aktywacja WWFF SPFF-0026"), "new location from the file");
        assert_eq!(c.query_row("SELECT count(*) FROM qso", [], |r| r.get::<_, i64>(0)).unwrap(), 0, "the plan writes nothing");
        // import with "append to comment" and without Wavelog
        let opts = Opts { overrides: vec![Override { field: "COMMENT".into(), value: "[PoLo]".into(), mode: "append".into() }], wavelog: Some(false), ..Default::default() };
        let p = run(&c, file.as_bytes(), &opts, true).unwrap();
        assert_eq!((p.added, p.locations_created.len()), (3, 1), "{p:?}");
        let (name, notes, my_pota, comment, state, source): (String, String, String, String, String, String) = c.query_row(
            "SELECT name, notes, my_pota_ref, comment, sync_state, source FROM qso WHERE call = 'SP9AAA'", [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).unwrap();
        assert_eq!((name.as_str(), notes.as_str(), my_pota.as_str(), comment.as_str(), state.as_str(), source.as_str()),
            ("Paweł", "abc", "PL-0371", "[PoLo]", "off", "adif"));
        let wwff: String = c.query_row("SELECT my_wwff_ref FROM qso WHERE call = 'SP9CCC'", [], |r| r.get(0)).unwrap();
        assert_eq!(wwff, "SPFF-0026");
        let mg: String = c.query_row("SELECT my_grid FROM qso WHERE call = 'SP9AAA'", [], |r| r.get(0)).unwrap();
        assert_eq!(mg, "KO01XH12", "the file's more precise locator in the location KO01XH");
        // the same file again — everything is a duplicate
        let p = run(&c, file.as_bytes(), &Opts::default(), true).unwrap();
        assert_eq!((p.new, p.dups, p.added), (0, 3, 0));
        // with "send to Wavelog" (the default) — the "send" decision, so the upload takes them (sync.rs: push)
        c.execute("UPDATE qso SET deleted_at = '2026-12-03T00:00:00Z'", []).unwrap();
        let p = run(&c, file.as_bytes(), &Opts::default(), true).unwrap();
        assert_eq!(p.added, 3, "deleted QSOs are not duplicates: {p:?}");
        let states: Vec<String> = c.prepare("SELECT DISTINCT sync_state FROM qso WHERE deleted_at IS NULL").unwrap()
            .query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(states, ["send"]);
        assert!(p.groups.iter().all(|g| g.location.is_some()), "the WWFF location now exists and is matched: {:?}", p.groups);
    }
}
