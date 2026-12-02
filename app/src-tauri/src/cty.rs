//! DXCC country table (cty.csv, AD1C / country-files.com — free to use): prefix, name, DXCC number (ADIF), continent,
//! CQ/ITU zones, list of prefixes and full callsigns (`=3D2CR`). A built-in copy works at once without network; every
//! 14 days a newer one from country-files.com is saved next to the database (`cty.csv`) and used on the next read.
//! The window matches callsigns (app.js: full callsign first, then the longest prefix); here only reading and updating.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

const BUILTIN: &str = include_str!("cty.csv");
const URL: &str = "https://www.country-files.com/cty/cty.csv";

fn local(db_path: &Path) -> PathBuf {
    db_path.with_file_name("cty.csv")
}

/// Prefix entry without the zone / continent overrides in brackets: `SP9(15)[28]` → `SP9`, `=SN0LPU` → (`SN0LPU`, full call).
fn clean(tok: &str) -> Option<(String, bool)> {
    let t = tok.trim().trim_end_matches(';');
    let exact = t.starts_with('=');
    let t = t.trim_start_matches('=');
    let end = t.find(['(', '[', '<', '{', '~']).unwrap_or(t.len());
    let p = t[..end].trim().to_uppercase();
    (!p.is_empty()).then_some((p, exact))
}

/// Table for the window: countries [prefix, name, dxcc, continent, cq, itu, lat, lon (E+)], prefixes {prefix: index},
/// full callsigns {call: index}.
pub fn parse(text: &str) -> Result<Value, String> {
    let (mut ents, mut pfx, mut exact) = (Vec::new(), Map::new(), Map::new());
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.splitn(10, ',').collect();
        if f.len() < 10 {
            continue;
        }
        let dxcc: i64 = f[2].trim().parse().map_err(|_| tr!("cty.csv: bad DXCC number in “{}”", "cty.csv: zły numer DXCC w „{}”", f[0]))?;
        let i = ents.len();
        // country centre for the map: in cty.csv longitude is positive to the WEST — here east is positive
        let lat = f[6].trim().parse::<f64>().ok();
        let lon = f[7].trim().parse::<f64>().ok().map(|x| -x);
        ents.push(json!([f[0].trim(), f[1].trim(), dxcc, f[3].trim(), f[4].trim().parse::<i64>().ok(), f[5].trim().parse::<i64>().ok(), lat, lon]));
        for tok in f[9].split_whitespace() {
            if let Some((p, is_exact)) = clean(tok) {
                if is_exact { exact.insert(p, json!(i)); } else { pfx.insert(p, json!(i)); }
            }
        }
    }
    if ents.len() < 300 || !pfx.contains_key("SP") {
        return Err(tr!("cty.csv looks incomplete ({} countries)", "cty.csv wygląda na niepełny ({} krajów)", ents.len()));
    }
    Ok(json!({"entities": ents, "prefixes": pfx, "exact": exact}))
}

/// Table: the fresh copy next to the database, otherwise the built-in one; `source` and `updated` for the window.
pub fn table(db_path: &Path) -> Result<Value, String> {
    let p = local(db_path);
    if let Ok(t) = std::fs::read_to_string(&p) {
        if let Ok(mut v) = parse(&t) {
            let at = std::fs::metadata(&p).and_then(|m| m.modified()).ok().map(|t| chrono::DateTime::<chrono::Utc>::from(t).to_rfc3339());
            v["source"] = json!("downloaded"); v["updated"] = json!(at);
            return Ok(v);
        }
    }
    let mut v = parse(BUILTIN)?;
    v["source"] = json!("builtin"); v["updated"] = Value::Null;
    Ok(v)
}

/// Downloads a newer table when there is no local one or it is older than `days` days. Returns true when downloaded.
pub fn refresh_if_old(db_path: &Path, days: u64) -> Result<bool, String> {
    let p = local(db_path);
    let old = std::fs::metadata(&p).and_then(|m| m.modified()).map(|t| t.elapsed().map(|e| e.as_secs() > days * 86400).unwrap_or(true)).unwrap_or(true);
    if !old {
        return Ok(false);
    }
    let text = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(30))
        .user_agent(concat!("Log4Wave/", env!("CARGO_PKG_VERSION"))).build()
        .get(URL).call().map_err(|e| format!("cty.csv: {e}"))?
        .into_string().map_err(|e| format!("cty.csv: {e}"))?;
    parse(&text)?;   // only a valid table replaces the previous one
    let tmp = p.with_extension("csv.new");
    std::fs::write(&tmp, &text).map_err(|e| format!("writing cty.csv: {e}"))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("writing cty.csv: {e}"))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn country_coordinates() {
        // cty.csv: longitude positive to the west — in the table east is positive
        let v = parse(BUILTIN).unwrap();
        let find = |p: &str| v["entities"].as_array().unwrap().iter().find(|e| e[0] == p).unwrap().clone();
        let (sp, k, ja) = (find("SP"), find("K"), find("JA"));
        assert!((sp[6].as_f64().unwrap() - 52.28).abs() < 0.01 && (sp[7].as_f64().unwrap() - 18.67).abs() < 0.01, "Poland: {sp}");
        assert!(k[7].as_f64().unwrap() < -80.0, "USA in the west: {k}");
        assert!(ja[7].as_f64().unwrap() > 130.0, "Japan in the east: {ja}");
    }


    #[test]
    fn builtin_table() {
        let v = parse(BUILTIN).unwrap();
        let ents = v["entities"].as_array().unwrap();
        let sp = v["prefixes"]["SP"].as_u64().unwrap() as usize;
        assert_eq!(ents[sp][1], "Poland");
        assert_eq!(ents[sp][2], 269);
        assert_eq!(v["prefixes"]["3Z"], v["prefixes"]["SP"], "3Z → Poland");
        assert_eq!(clean("SP9(15)[28]"), Some(("SP9".into(), false)));
        assert_eq!(clean("=3D2CR;"), Some(("3D2CR".into(), true)));
        assert!(v["exact"].as_object().unwrap().len() > 100, "full callsigns (e.g. Antarctic stations)");
        assert!(parse("1A,Malta,246,EU,15,28,0,0,0,1A;").is_err(), "incomplete table rejected");
    }
}
