//! ADIF files (.adi): export of chosen QSOs.
//!
//! - every column of the QSO plus the other ADIF fields kept in `adif_extra` — nothing is lost; app-private keys
//!   (`_qlog_…`) are not written;
//! - ADI allows no `*_INTL` fields (ADIF spec: only in ADX), so each field is written once: the version with Polish letters
//!   (`utf8`) or the version without them (default; `*_ascii` columns, `to_ascii` for the rest);
//! - field length in characters, as in udp_out.rs (Wavelog: `mb_strlen`); in an ASCII file characters = bytes;
//! - MODE/SUBMODE as the ADIF-compliant pair (`adif_pair`), like the upload to Wavelog.

use crate::adif::{adif_pair, to_ascii};
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Fields taken from the QSO's columns, in the order they are written; the fields from `adif_extra` follow, alphabetically.
/// Date, time and call first — the file is easier to read by eye (as RadioDyplom's and most loggers' exports).
pub const COLUMN_FIELDS: &[&str] = &[
    "QSO_DATE", "TIME_ON", "CALL", "QSO_DATE_OFF", "TIME_OFF", "BAND", "FREQ", "MODE", "SUBMODE", "RST_SENT", "RST_RCVD",
    "TX_PWR", "STATION_CALLSIGN", "OPERATOR", "MY_GRIDSQUARE", "NAME", "QTH", "GRIDSQUARE", "COUNTRY", "DXCC", "POTA_REF",
    "WWFF_REF", "SOTA_REF", "IOTA", "SIG", "SIG_INFO", "MY_POTA_REF", "MY_WWFF_REF", "MY_SOTA_REF", "MY_SIG", "MY_SIG_INFO",
    "COMMENT", "NOTES",
];

const SELECT: &str = "SELECT call, start_utc, end_utc, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, tx_pwr, station_callsign,
    operator, my_grid, name, qth, grid, country, dxcc, pota_ref, wwff_ref, sota_ref, iota, sig, sig_info, my_pota_ref,
    my_wwff_ref, my_sota_ref, my_sig, my_sig_info, comment, notes, name_ascii, qth_ascii, comment_ascii, notes_ascii, adif_extra
    FROM qso WHERE uuid = ?1 AND deleted_at IS NULL";

fn num(f: Option<f64>, decimals: usize) -> String {
    match f {
        Some(v) => {
            let s = format!("{v:.decimals$}");
            if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
        }
        None => String::new(),
    }
}

/// „2026-11-23T10:15:07.000Z” → ("20261123", "101507")
fn date_time(s: &str) -> (String, String) {
    let d: String = s.get(..10).unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
    let t: String = s.get(11..19).unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
    (d, t)
}

fn extra_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "Y" } else { "N" }.into()),
        _ => None,
    }
}

/// ADIF fields of one QSO (name upper case, value trimmed, empty ones skipped). None — deleted or missing.
pub fn qso_fields(conn: &Connection, uuid: &str, utf8: bool) -> Result<Option<Vec<(String, String)>>, String> {
    let mut st = conn.prepare_cached(SELECT).map_err(|e| e.to_string())?;
    let row = st
        .query_row([uuid], |r| {
            let mut t: Vec<String> = Vec::with_capacity(36);
            for i in 0..36 {
                t.push(match i {
                    6 => num(r.get(i)?, 6),
                    9 => num(r.get(i)?, 3),
                    17 => r.get::<_, Option<i64>>(i)?.map(|x| x.to_string()).unwrap_or_default(),
                    _ => r.get::<_, Option<String>>(i)?.unwrap_or_default(),
                });
            }
            Ok(t)
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let Some(t) = row else { return Ok(None) };
    // text in the chosen version: with Polish letters, or the stored ASCII version (QLog's), else transliterated
    let text = |v: &str, ascii_col: Option<&str>| -> String {
        if utf8 {
            return v.to_string();
        }
        match ascii_col.filter(|a| !a.trim().is_empty()) {
            Some(a) => a.to_string(),
            None => to_ascii(v).unwrap_or_else(|| v.to_string()),
        }
    };
    let (d_on, t_on) = date_time(&t[1]);
    let (d_off, t_off) = if t[2].is_empty() { (String::new(), String::new()) } else { date_time(&t[2]) };
    let (mode, sub) = adif_pair(&t[4], &t[5]);
    let vals: Vec<(&str, String)> = vec![
        ("QSO_DATE", d_on),
        ("TIME_ON", t_on),
        ("CALL", t[0].to_uppercase()),
        ("QSO_DATE_OFF", d_off),
        ("TIME_OFF", t_off),
        ("BAND", t[3].to_lowercase()),
        ("FREQ", t[6].clone()),
        ("MODE", mode),
        ("SUBMODE", sub),
        ("RST_SENT", t[7].clone()),
        ("RST_RCVD", t[8].clone()),
        ("TX_PWR", t[9].clone()),
        ("STATION_CALLSIGN", t[10].to_uppercase()),
        ("OPERATOR", t[11].to_uppercase()),
        ("MY_GRIDSQUARE", t[12].clone()),
        ("NAME", text(&t[13], Some(&t[31]))),
        ("QTH", text(&t[14], Some(&t[32]))),
        ("GRIDSQUARE", t[15].clone()),
        ("COUNTRY", text(&t[16], None)),
        ("DXCC", t[17].clone()),
        ("POTA_REF", t[18].clone()),
        ("WWFF_REF", t[19].clone()),
        ("SOTA_REF", t[20].clone()),
        ("IOTA", t[21].clone()),
        ("SIG", text(&t[22], None)),
        ("SIG_INFO", text(&t[23], None)),
        ("MY_POTA_REF", t[24].clone()),
        ("MY_WWFF_REF", t[25].clone()),
        ("MY_SOTA_REF", t[26].clone()),
        ("MY_SIG", text(&t[27], None)),
        ("MY_SIG_INFO", text(&t[28], None)),
        ("COMMENT", text(&t[29], Some(&t[33]))),
        ("NOTES", text(&t[30], Some(&t[34]))),
    ];
    let mut out: Vec<(String, String)> = Vec::new();
    let mut written: HashSet<String> = HashSet::new();
    for (k, v) in vals {
        let v = v.trim();
        if !v.is_empty() {
            written.insert(k.to_string());
            out.push((k.to_string(), v.to_string()));
        }
    }
    // other fields: `x` and `x_intl` → one field `X` in the chosen version
    let extra: HashMap<String, Value> = serde_json::from_str(&t[35]).unwrap_or_default();
    let mut names: Vec<String> = extra
        .keys()
        .filter(|k| !k.starts_with('_'))
        .map(|k| k.strip_suffix("_intl").unwrap_or(k).to_ascii_uppercase())
        .filter(|k| !written.contains(k))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    names.sort();
    for name in names {
        let lower = name.to_ascii_lowercase();
        let plain = extra.get(&lower).and_then(extra_str).filter(|s| !s.trim().is_empty());
        let intl = extra.get(&format!("{lower}_intl")).and_then(extra_str).filter(|s| !s.trim().is_empty());
        let v = if utf8 {
            intl.or(plain)
        } else {
            plain.or(intl).map(|s| to_ascii(&s).unwrap_or(s))
        };
        if let Some(v) = v {
            out.push((name, v.trim().to_string()));
        }
    }
    Ok(Some(out))
}

fn push_field(out: &mut String, name: &str, v: &str) {
    out.push_str(&format!("<{name}:{}>{v} ", v.chars().count()));
}

/// File header: a readable description (program, time, what is in the file), then the header fields one per line,
/// `<EOH>` and an empty line. `set` — the field set's name from the window ("all fields", "activation…").
fn header(version: &str, n: usize, calls: &[String], days: (&str, &str), set: &str, utf8: bool) -> String {
    let now = chrono::Utc::now();
    let day = |d: &str| if d.len() == 8 { format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]) } else { d.to_string() };
    let period = if days.0 == days.1 { day(days.0) } else { format!("{} - {}", day(days.0), day(days.1)) };
    let mut lines = vec![
        format!("ADIF export from Log4Wave {version}"),
        format!("File generated on {} UTC", now.format("%Y-%m-%d at %H:%M:%S")),
        format!("QSOs: {n}, station {}, {period}", calls.join(", ")),
    ];
    if !set.trim().is_empty() {
        lines.push(format!("Fields: {}", set.trim()));
    }
    lines.push(if utf8 { "Characters: UTF-8 (national characters kept)".into() } else { "Characters: ASCII (as the ADIF standard requires)".into() });
    let mut h: String = lines.iter().map(|l| format!("{}\n", to_ascii(l).unwrap_or_else(|| l.clone()))).collect();
    for (k, v) in [("ADIF_VER", "3.1.5".to_string()), ("PROGRAMID", "Log4Wave".into()), ("PROGRAMVERSION", version.into()),
        ("CREATED_TIMESTAMP", now.format("%Y%m%d %H%M%S").to_string())] {
        h.push_str(&format!("<{k}:{}>{v}\n", v.chars().count()));
    }
    h.push_str("<EOH>\n\n");
    h
}

/// The whole file: header and one record per line. `fields` — only these (upper-case names); None — all. `set` — the
/// field set's name for the header. Returns the text and the number of records (deleted / missing QSOs are skipped).
pub fn export(conn: &Connection, uuids: &[String], fields: Option<&HashSet<String>>, utf8: bool, version: &str, set: &str) -> Result<(String, usize), String> {
    let mut body = String::new();
    let mut n = 0;
    let (mut calls, mut first, mut last): (Vec<String>, String, String) = (Vec::new(), String::new(), String::new());
    for u in uuids {
        let Some(f) = qso_fields(conn, u, utf8)? else { continue };
        let get = |k: &str| f.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let mut rec = String::new();
        for (k, v) in f.iter().filter(|(k, _)| fields.map_or(true, |w| w.contains(k))) {
            push_field(&mut rec, k, v);
        }
        if rec.is_empty() {
            continue;
        }
        body.push_str(&rec);
        body.push_str("<EOR>\n");
        n += 1;
        let (st, d) = (get("STATION_CALLSIGN"), get("QSO_DATE"));
        if !st.is_empty() && !calls.contains(&st) {
            calls.push(st);
        }
        if !d.is_empty() && (first.is_empty() || d < first) {
            first = d.clone();
        }
        if d > last {
            last = d;
        }
    }
    calls.sort();
    Ok((header(version, n, &calls, (&first, &last), set, utf8) + &body, n))
}

/// Fields that the chosen QSOs have, with the number of QSOs having each — for the field chooser. Column fields in
/// their order, then the others alphabetically.
pub fn field_counts(conn: &Connection, uuids: &[String]) -> Result<Vec<(String, usize)>, String> {
    let mut m: HashMap<String, usize> = HashMap::new();
    for u in uuids {
        if let Some(f) = qso_fields(conn, u, true)? {
            for (k, _) in f {
                *m.entry(k).or_default() += 1;
            }
        }
    }
    let mut v: Vec<(String, usize)> = m.into_iter().collect();
    let pos = |k: &str| COLUMN_FIELDS.iter().position(|c| *c == k).unwrap_or(usize::MAX);
    v.sort_by(|a, b| pos(&a.0).cmp(&pos(&b.0)).then(a.0.cmp(&b.0)));
    Ok(v)
}

/// Split export: the texts (file name, text, record count) into the folder. A name with a path is cut to the file name;
/// if any of the files is already there, nothing is written. Returns (path, name, count) for each file.
pub fn write_parts(folder: &std::path::Path, parts: Vec<(String, String, usize)>) -> Result<Vec<(std::path::PathBuf, String, usize)>, String> {
    let mut out = Vec::new();
    for (name, text, n) in parts {
        let base = std::path::Path::new(&name).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        if base.is_empty() || out.iter().any(|(_, b, _): &(String, String, usize)| *b == base) {
            return Err(tr!("bad or repeated file name: {name}", "zła albo powtórzona nazwa pliku: {name}"));
        }
        out.push((text, base, n));
    }
    let taken: Vec<&str> = out.iter().filter(|(_, b, _)| folder.join(b).exists()).map(|(_, b, _)| b.as_str()).collect();
    if !taken.is_empty() {
        return Err(tr!("these files already exist, nothing was written: {}", "te pliki już istnieją, niczego nie zapisano: {}", taken.join(", ")));
    }
    let mut done = Vec::new();
    for (text, base, n) in out {
        let path = folder.join(&base);
        std::fs::write(&path, text.as_bytes()).map_err(|e| tr!("writing {}: {e}", "zapis {}: {e}", path.display()))?;
        done.push((path, base, n));
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Connection {
        let c = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        c.execute_batch(
            r#"INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode, rst_sent,
                 rst_rcvd, tx_pwr, name, qth, grid, my_grid, my_pota_ref, my_sig, my_sig_info, comment, adif_extra, source,
                 created_at, updated_at, name_ascii, qth_ascii)
               VALUES ('a', 'sq8bwm', NULL, 'sp9xyz', '2026-12-03T10:15:07.000Z', '2026-12-03T10:16:00.000Z', 14.2855, '20M', 'USB',
                 '', '59', '57', 10.0, 'Paweł', 'Łódź', 'KO01AB', 'KO11BB', 'PL-0001', 'LLOTA', 'LLPL-0451', 'tnx',
                 '{"my_city":"Krakow","my_city_intl":"Kraków","cqz":15,"_qlog_fields":"x","distance":"212.5"}', 'manual',
                 '2026-12-03T10:15:07.000Z', '2026-12-03T10:15:07.000Z', 'Pawel', 'Lodz');
               INSERT INTO qso (uuid, station_callsign, call, start_utc, mode, source, created_at, updated_at, deleted_at)
               VALUES ('gone', 'SQ8BWM', 'SP1DEL', '2026-12-03T11:00:00.000Z', 'FT8', 'manual', 'x', 'x', 'x');"#,
        )
        .unwrap();
        c
    }

    #[test]
    fn export_ascii_and_utf8() {
        let c = db();
        let ids = vec!["a".to_string(), "gone".to_string(), "missing".to_string()];
        let (s, n) = export(&c, &ids, None, false, "0.1.2", "all fields").unwrap();
        assert_eq!(n, 1, "deleted and missing QSOs are skipped");
        let head = s.split("<EOH>").next().unwrap();
        assert!(head.starts_with("ADIF export from Log4Wave 0.1.2\nFile generated on "), "{head}");
        assert!(head.contains("\nQSOs: 1, station SQ8BWM, 2026-12-03\nFields: all fields\nCharacters: ASCII"), "{head}");
        assert!(head.contains("\n<ADIF_VER:5>3.1.5\n<PROGRAMID:8>Log4Wave\n<PROGRAMVERSION:5>0.1.2\n<CREATED_TIMESTAMP:15>"), "{head}");
        assert!(s.contains("<EOH>\n\n<QSO_DATE:8>20261203 <TIME_ON:6>101507 <CALL:6>SP9XYZ "), "date, time, call first: {s}");
        let rec = s.lines().find(|l| l.contains("<EOR>")).unwrap();
        for f in ["<CALL:6>SP9XYZ ", "<QSO_DATE:8>20261203 ", "<TIME_ON:6>101507 ", "<TIME_OFF:6>101600 ", "<BAND:3>20m ",
            "<FREQ:7>14.2855 ", "<MODE:3>SSB ", "<SUBMODE:3>USB ", "<TX_PWR:2>10 ", "<STATION_CALLSIGN:6>SQ8BWM ", "<NAME:5>Pawel ",
            "<QTH:4>Lodz ", "<MY_SIG:5>LLOTA ", "<MY_SIG_INFO:9>LLPL-0451 ", "<MY_CITY:6>Krakow ", "<CQZ:2>15 ", "<DISTANCE:5>212.5 "] {
            assert!(rec.contains(f), "missing {f} in {rec}");
        }
        assert!(rec.is_ascii());
        assert!(!rec.contains("OPERATOR") && !rec.contains("_INTL") && !rec.contains("QLOG"), "{rec}");
        let (s, _) = export(&c, &ids, None, true, "0.1.2", "").unwrap();
        for f in ["<NAME:5>Paweł ", "<QTH:4>Łódź ", "<MY_CITY:6>Kraków "] {
            assert!(s.contains(f), "missing {f} in {s}");
        }
        // only the chosen fields
        let want: HashSet<String> = ["CALL", "QSO_DATE", "MY_SIG_INFO"].iter().map(|s| s.to_string()).collect();
        let (s, _) = export(&c, &ids, Some(&want), false, "0.1.2", "").unwrap();
        assert!(s.ends_with("<QSO_DATE:8>20261203 <CALL:6>SP9XYZ <MY_SIG_INFO:9>LLPL-0451 <EOR>\n"), "{s}");
    }

    #[test]
    fn round_trip_through_the_parser() {
        let c = db();
        let (s, _) = export(&c, &["a".to_string()], None, true, "0.1.2", "").unwrap();
        let recs = crate::wsjtx::parse_adif(&s);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0]["qth"], "Łódź");
        assert_eq!(recs[0]["my_pota_ref"], "PL-0001");
        assert_eq!(recs[0]["comment"], "tnx");
    }

    #[test]
    fn counts_for_the_chooser() {
        let c = db();
        let v = field_counts(&c, &["a".to_string(), "gone".to_string()]).unwrap();
        assert_eq!(v[0], ("QSO_DATE".to_string(), 1));
        let names: Vec<&str> = v.iter().map(|x| x.0.as_str()).collect();
        let (i, j) = (names.iter().position(|n| *n == "NOTES").unwrap_or(0), names.iter().position(|n| *n == "CQZ").unwrap());
        assert!(!names.contains(&"NOTES") || i < j);
        assert!(names.contains(&"MY_CITY") && !names.contains(&"MY_CITY_INTL"));
    }

    #[test]
    fn split_files_without_overwriting() {
        let d = std::env::temp_dir().join(format!("log4wave-test-adif-split-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let parts = |a: &str| vec![(format!("../{a}"), "x".to_string(), 1), ("SN0LPU_1.adi".to_string(), "y".to_string(), 2)];
        let r = write_parts(&d, parts("SQ8BWM_1.adi")).unwrap();
        assert_eq!(r.iter().map(|x| (x.1.as_str(), x.2)).collect::<Vec<_>>(), [("SQ8BWM_1.adi", 1), ("SN0LPU_1.adi", 2)]);
        assert_eq!(std::fs::read_to_string(d.join("SQ8BWM_1.adi")).unwrap(), "x");   // "../" cut off — written in the folder
        // one of the files is already there — nothing is written, not even the new one
        let e = write_parts(&d, parts("SQ8BWM_2.adi")).unwrap_err();
        assert!(e.contains("SN0LPU_1.adi") && !e.contains("SQ8BWM_2.adi"), "{e}");
        assert!(!d.join("SQ8BWM_2.adi").exists());
        assert!(write_parts(&d, vec![("a.adi".into(), "".into(), 0), ("x/a.adi".into(), "".into(), 0)]).is_err());
        assert!(!d.join("a.adi").exists());
        for f in ["SQ8BWM_1.adi", "SN0LPU_1.adi"] {
            std::fs::remove_file(d.join(f)).unwrap();
        }
        std::fs::remove_dir(&d).unwrap();
    }
}
