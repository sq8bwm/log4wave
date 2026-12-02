//! Import of a log from a QLog database (read-only — the QLog file is not modified).
//!
//! Every QSO gets `source = 'qlog'` and `source_ref = id in QLog`, so a repeated import only adds new QSOs.
//! The whole import is one transaction: all or nothing.
//! Fields without their own column go to `adif_extra` — together with the "plain" version of fields QLog keeps twice
//! (name / name_intl etc.) when it differs from the international one; for name, QTH, comment and notes that version
//! then goes to the `*_ascii` columns (`db::fill_ascii`).

use rusqlite::{types::Value, Connection, OpenFlags};
use serde_json::{Map, Value as J};
use std::collections::HashMap;
use std::path::Path;

/// (our column, QLog column, optional international version in QLog)
const CORE: &[(&str, &str, Option<&str>)] = &[
    ("call", "callsign", None),
    ("start_utc", "start_time", None),
    ("end_utc", "end_time", None),
    ("freq_mhz", "freq", None),
    ("band", "band", None),
    ("mode", "mode", None),
    ("submode", "submode", None),
    ("rst_sent", "rst_sent", None),
    ("rst_rcvd", "rst_rcvd", None),
    ("tx_pwr", "tx_pwr", None),
    ("name", "name", Some("name_intl")),
    ("qth", "qth", Some("qth_intl")),
    ("grid", "gridsquare", None),
    ("country", "country", Some("country_intl")),
    ("dxcc", "dxcc", None),
    ("pota_ref", "pota_ref", None),
    ("wwff_ref", "wwff_ref", None),
    ("sota_ref", "sota_ref", None),
    ("iota", "iota", None),
    ("sig", "sig", Some("sig_intl")),
    ("sig_info", "sig_info", Some("sig_info_intl")),
    ("my_grid", "my_gridsquare", None),
    ("my_pota_ref", "my_pota_ref", None),
    ("my_wwff_ref", "my_wwff_ref", None),
    ("my_sota_ref", "my_sota_ref", None),
    ("my_sig", "my_sig", Some("my_sig_intl")),
    ("my_sig_info", "my_sig_info", Some("my_sig_info_intl")),
    ("comment", "comment", Some("comment_intl")),
    ("notes", "notes", Some("notes_intl")),
    ("station_callsign", "station_callsign", None),
    ("operator", "operator", None),
];

#[derive(Debug, Default, serde::Serialize)]
pub struct Report {
    pub read: usize,
    pub inserted: usize,
    pub already: usize,
    pub bad_time: usize,
    pub trimmed_calls: usize,
}

fn as_text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Integer(i) => Some(i.to_string()),
        Value::Real(f) => Some(f.to_string()),
        Value::Text(s) => Some(s.clone()),
        Value::Blob(_) => None,
    }
    .filter(|s| !s.trim().is_empty())
}

fn as_json(v: &Value) -> Option<J> {
    match v {
        Value::Null => None,
        Value::Integer(i) => Some(J::from(*i)),
        Value::Real(f) => serde_json::Number::from_f64(*f).map(J::Number),
        Value::Text(s) if !s.trim().is_empty() => Some(J::String(s.clone())),
        _ => None,
    }
}

pub fn import(src_path: &Path, dst: &mut Connection) -> Result<Report, String> {
    // read-only: the QLog file stays untouched (QLog may be running meanwhile)
    let src = Connection::open_with_flags(src_path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|e| tr!("cannot open the QLog database {}: {e}", "nie mogę otworzyć bazy QLoga {}: {e}", src_path.display()))?;

    let columns: Vec<String> = src
        .prepare("SELECT name FROM pragma_table_info('contacts')")
        .and_then(|mut st| st.query_map([], |r| r.get(0))?.collect())
        .map_err(|e| tr!("reading QLog columns: {e}", "odczyt kolumn QLoga: {e}"))?;
    if !columns.iter().any(|c| c == "callsign") {
        return Err(tr!(
            "this does not look like a QLog database (no contacts table with a callsign column)",
            "to nie wygląda na bazę QLoga (brak tabeli contacts z kolumną callsign)"
        ));
    }
    let has_autovalue: bool = src
        .query_row("SELECT count(*) FROM sqlite_master WHERE name = 'contacts_autovalue'", [], |r| r.get::<_, i64>(0))
        .map(|n| n > 0)
        .unwrap_or(false);

    let consumed: Vec<&str> = CORE
        .iter()
        .flat_map(|(_, q, intl)| std::iter::once(*q).chain(intl.iter().copied()))
        .chain(["id", "fields"])
        .collect();

    let select = format!(
        "SELECT {}{} FROM contacts c{}",
        columns.iter().map(|c| format!("c.\"{c}\"")).collect::<Vec<_>>().join(", "),
        if has_autovalue { ", a.wavelog_qso_upload_status" } else { ", NULL" },
        if has_autovalue { " LEFT JOIN contacts_autovalue a ON a.contactid = c.id" } else { "" },
    );
    let mut st = src.prepare(&select).map_err(|e| tr!("QLog query: {e}", "zapytanie do QLoga: {e}"))?;
    let ncol = columns.len();

    let tx = dst.transaction().map_err(|e| e.to_string())?;
    let mut report = Report::default();
    {
        let mut ins = tx
            .prepare(&format!(
                "INSERT OR IGNORE INTO qso (uuid, {}, adif_extra, sync_state, source, source_ref, created_at, updated_at)
                 VALUES (?1, {}, ?{}, ?{}, 'qlog', ?{}, ?{}, ?{})",
                CORE.iter().map(|c| c.0).collect::<Vec<_>>().join(", "),
                (0..CORE.len()).map(|i| format!("?{}", i + 2)).collect::<Vec<_>>().join(", "),
                CORE.len() + 2, CORE.len() + 3, CORE.len() + 4, CORE.len() + 5, CORE.len() + 6,
            ))
            .map_err(|e| e.to_string())?;
        let now = crate::db::now_iso();

        let mut rows = st.query([]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            report.read += 1;
            let row: HashMap<&str, Value> = columns
                .iter()
                .enumerate()
                .map(|(i, c)| (c.as_str(), r.get::<_, Value>(i).unwrap_or(Value::Null)))
                .collect();
            let wavelog_status: Option<String> = r.get(ncol).unwrap_or(None);

            let mut extra = Map::new();
            let mut core: Vec<Value> = Vec::with_capacity(CORE.len());
            for (ours, q, intl) in CORE {
                let plain = row.get(q).cloned().unwrap_or(Value::Null);
                let mut v = match intl.and_then(|i| row.get(i)).filter(|v| as_text(v).is_some()) {
                    Some(iv) => {
                        // international version in the column; the plain one, if different — to adif_extra
                        if let (Some(p), Some(i)) = (as_text(&plain), as_text(iv)) {
                            if p != i {
                                extra.insert((*q).to_string(), J::String(p));
                            }
                        }
                        iv.clone()
                    }
                    None => plain,
                };
                match *ours {
                    "call" => {
                        let raw = as_text(&v).unwrap_or_default();
                        let t = raw.trim().to_uppercase();
                        if raw != raw.trim() {
                            report.trimmed_calls += 1; // e.g. a tab at the end of the callsign
                        }
                        v = Value::Text(t);
                    }
                    "start_utc" | "end_utc" => {
                        v = match as_text(&v).and_then(|s| crate::db::to_utc_iso(&s)) {
                            Some(t) => Value::Text(t),
                            None if *ours == "end_utc" => Value::Null,
                            None => {
                                report.bad_time += 1;
                                Value::Null
                            }
                        };
                    }
                    _ => {}
                }
                core.push(v);
            }
            if matches!(core[1], Value::Null) || matches!(&core[0], Value::Text(s) if s.is_empty()) {
                continue; // no start time or no callsign — not imported (counted in bad_time)
            }
            if matches!(core[CORE.len() - 2], Value::Null) {
                core[CORE.len() - 2] = Value::Text(String::new()); // station_callsign NOT NULL
            }
            for (c, v) in &row {
                if consumed.contains(c) {
                    continue;
                }
                if let Some(j) = as_json(v) {
                    extra.insert((*c).to_string(), j);
                }
            }
            if let Some(f) = row.get("fields").and_then(as_text) {
                if let Ok(j) = serde_json::from_str::<J>(&f) {
                    extra.insert("_qlog_fields".into(), j);
                }
            }
            if let Some(s) = &wavelog_status {
                extra.insert("_qlog_wavelog_status".into(), J::String(s.clone()));
            }
            let sync_state = if wavelog_status.as_deref() == Some("Y") { "synced" } else { "local" };
            let id = row.get("id").and_then(as_text).unwrap_or_default();

            let mut params: Vec<Value> = vec![Value::Text(uuid::Uuid::new_v4().to_string())];
            params.extend(core);
            params.push(Value::Text(J::Object(extra).to_string()));
            params.push(Value::Text(sync_state.into()));
            params.push(Value::Text(id));
            params.push(Value::Text(now.clone()));
            params.push(Value::Text(now.clone()));
            let n = ins.execute(rusqlite::params_from_iter(params)).map_err(|e| tr!("saving the QSO: {e}", "zapis łączności: {e}"))?;
            if n == 1 { report.inserted += 1 } else { report.already += 1 }
        }
    }
    tx.commit().map_err(|e| tr!("committing the import: {e}", "zatwierdzenie importu: {e}"))?;
    // ASCII versions (plain QLog fields that differ from *_intl) from adif_extra to the *_ascii columns, missing ones
    // computed (schema 5)
    crate::db::fill_ascii(dst)?;
    Ok(report)
}
