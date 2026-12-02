//! Data about the other station from Wavelog: `GET /api/v2/lookup?callsign=…&detail=full&callbook=true`
//! (scope `lookup:read`).
//!
//! Response (Lookup_resource.php, Wavelog 3.2.5 = dev, read from the server code):
//! - top level: DXCC from tables (dxcc, dxcc_id, dxcc_flag, dxcc_cqz, dxcc_ituz, cont, dxcc_lat/long), `lotw_member`
//!   (false or the number of days since the last upload), `suffix_slash`; name/gridsquare/location — from the account's
//!   LOG in Wavelog (the logger has its own log, so it does not use them), worked/confirmed flags (also from that log);
//! - `callbook`: raw data from the first of the server's callbooks that knows the call (here HamQTH, then QRZ — fields
//!   are not merged): name (HamQTH: nick), city, gridsquare, lat/long, email, image (direct URL), source;
//!   unknown → `error`. The server caches successful callbook answers for 10 days; "not found" is not cached (every
//!   query goes to HamQTH and QRZ).
//!
//! On our side: result cache in the database (`lookup_cache`, lifetime from settings; unknown call — 1 day, so as not to
//! use up the QRZ limit), photos downloaded by the program (not by the window) and kept on disk next to the database.

use crate::{db, sync, wavelog};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Account for lookups: the first one with the `lookup:read` scope (the callbook result is shared by the server, so every
/// account gives the same; a personal account before a club one — worked flags are computed from its log).
pub fn lookup_account(conn: &Connection) -> Result<Option<sync::Account>, String> {
    let mut accs: Vec<sync::Account> = sync::list_accounts(conn)?.into_iter().filter(|a| a.scopes.split_whitespace().any(|s| s == "lookup:read")).collect();
    accs.sort_by_key(|a| (a.operator.is_some(), a.id));
    Ok(accs.into_iter().next())
}

/// Cached result if fresh: (data, when fetched).
pub fn cached(conn: &Connection, call: &str, days: i64) -> Result<Option<(Value, String)>, String> {
    if days <= 0 {
        return Ok(None);
    }
    let row: Option<(String, String, i64)> = conn
        .query_row("SELECT data, fetched_at, found FROM lookup_cache WHERE call = ?1 AND source = 'wavelog'", [call], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((data, at, found)) = row else { return Ok(None) };
    let ttl_h = if found != 0 { days * 24 } else { 24 };
    let fresh = chrono::DateTime::parse_from_rfc3339(&at)
        .map(|t| (chrono::Utc::now() - t.with_timezone(&chrono::Utc)).num_hours() < ttl_h)
        .unwrap_or(false);
    Ok(if fresh { serde_json::from_str(&data).ok().map(|v| (v, at)) } else { None })
}

/// Whether the callbook knows the call (there is data and no error).
pub fn callbook_found(data: &Value) -> bool {
    let cb = &data["callbook"];
    let has = |k: &str| cb[k].as_str().map_or(false, |v| !v.trim().is_empty());
    cb.is_object() && !has("error") && (has("name") || has("gridsquare") || has("city"))
}

pub fn store(conn: &Connection, call: &str, data: &Value) -> Result<String, String> {
    let now = db::now_iso();
    conn.execute(
        "INSERT INTO lookup_cache (call, source, data, fetched_at, found) VALUES (?1, 'wavelog', ?2, ?3, ?4)
         ON CONFLICT (call, source) DO UPDATE SET data = excluded.data, fetched_at = excluded.fetched_at, found = excluded.found",
        params![call, data.to_string(), now, callbook_found(data) as i64],
    )
    .map_err(|e| e.to_string())?;
    Ok(now)
}

/// Query to Wavelog (no database — the caller does not hold the lock during network access).
pub fn fetch(acc: &sync::Account, call: &str) -> Result<Value, String> {
    let token = acc.token()?;
    let cl = wavelog::Client::new(&acc.base_url, &token);
    let enc: String = call.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let r = cl.request("GET", &format!("lookup?callsign={enc}&detail=full&callbook=true"), None)?;
    if !r.ok() {
        return Err(tr!("lookup {call}: {}", "wyszukiwanie {call}: {}", r.error_text()));
    }
    Ok(r.body["data"].clone())
}

/// Callbook photo to show: rejects HamQTH default images and non-https addresses.
pub fn photo_url(data: &Value) -> Option<String> {
    let u = data["callbook"]["image"].as_str()?.trim();
    (u.starts_with("https://") && !u.contains("/images/default/")).then(|| u.to_string())
}

/// Directory of downloaded photos next to the database (formerly `zdjecia/` — renamed at startup, db::migrate_names).
pub const PHOTO_DIR: &str = "photos";

fn photo_dir(db_path: &Path) -> PathBuf {
    db_path.parent().map(|p| p.join(PHOTO_DIR)).unwrap_or_else(|| PathBuf::from(PHOTO_DIR))
}

fn name_of(url: &str) -> String {
    // FNV-1a — a stable file name for the URL (no extra dependency)
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Photo as a `data:` URL: from disk, or if missing — downloaded (up to 5 MB, images only) and saved next to the database.
pub fn photo(db_path: &Path, url: &str) -> Result<String, String> {
    use base64::Engine;
    if !url.starts_with("https://") || url.contains("/images/default/") {
        return Err(tr!("photo address rejected", "adres zdjęcia odrzucony"));
    }
    let dir = photo_dir(db_path);
    let base = dir.join(name_of(url));
    for (ext, mime) in [("jpg", "image/jpeg"), ("png", "image/png"), ("gif", "image/gif"), ("webp", "image/webp")] {
        let p = base.with_extension(ext);
        if let Ok(b) = std::fs::read(&p) {
            return Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
        }
    }
    let resp = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(20))
        .user_agent(concat!("Log4Wave/", env!("CARGO_PKG_VERSION")))
        .build()
        .get(url)
        .call()
        .map_err(|e| tr!("downloading the photo: {e}", "pobieranie zdjęcia: {e}"))?;
    let mime = resp.content_type().to_string();
    let ext = match mime.as_str() {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => return Err(tr!("not an image ({mime})", "to nie obrazek ({mime})")),
    };
    let mut b = Vec::new();
    use std::io::Read;
    resp.into_reader().take(5 * 1024 * 1024 + 1).read_to_end(&mut b).map_err(|e| tr!("downloading the photo: {e}", "pobieranie zdjęcia: {e}"))?;
    if b.len() > 5 * 1024 * 1024 {
        return Err(tr!("photo larger than 5 MB", "zdjęcie większe niż 5 MB"));
    }
    std::fs::create_dir_all(&dir).map_err(|e| tr!("photo directory: {e}", "katalog zdjęć: {e}"))?;
    let _ = std::fs::write(base.with_extension(ext), &b);
    let mime = if ext == "jpg" { "image/jpeg".to_string() } else { mime };
    Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}

/// Result for the window: data the panel needs (without worked flags from the Wavelog log — the logger has its own,
/// more complete log).
pub fn for_ui(data: &Value, at: &str, cached: bool, acc_name: &str) -> Value {
    let cb = &data["callbook"];
    let cb_ok = callbook_found(data);
    let s = |v: &Value| v.as_str().map(str::trim).filter(|x| !x.is_empty()).map(String::from);
    let num = |v: &Value| v.as_i64().or_else(|| v.as_str().and_then(|x| x.trim().parse().ok()));
    // QRZ: first name (fname / name) + last name (name_last) — the log wants the full name ("Brane" → "Brane Hvala");
    // HamQTH gives only name (nick)
    let full_name = match (s(&cb["fname"]).or(s(&cb["name"])), s(&cb["name_last"])) {
        (Some(f), Some(l)) if !f.to_lowercase().contains(&l.to_lowercase()) => Some(format!("{f} {l}")),
        (f, _) => f,
    };
    let qth = s(&cb["city"]);
    // address without repeating the QTH (QRZ: addr2 = city — "address Cerkno" under "QTH Cerkno")
    let address: String = [s(&cb["addr1"]), s(&cb["addr2"])].into_iter().flatten()
        .filter(|a| qth.as_deref().map_or(true, |q| !a.eq_ignore_ascii_case(q))).collect::<Vec<_>>().join(", ");
    json!({
        "call": data["callsign"],
        "dxcc": data["dxcc"].as_str(), "dxcc_id": num(&data["dxcc_id"]), "flag": s(&data["dxcc_flag"]), "cont": s(&data["cont"]),
        "cqz": num(&cb["cqz"]).filter(|_| cb_ok).or(num(&data["dxcc_cqz"])), "ituz": num(&cb["ituz"]).filter(|_| cb_ok).or(num(&data["dxcc_ituz"])),
        "lotw_days": num(&data["lotw_member"]),
        "suffix": s(&data["suffix_slash"]),
        "callbook": if cb_ok { json!({
            "source": s(&cb["source"]), "name": full_name, "qth": qth, "grid": s(&cb["gridsquare"]),
            "email": s(&cb["email"]), "iota": s(&cb["iota"]), "photo": photo_url(data),
            "address": address,
        }) } else { Value::Null },
        "callbook_error": if cb_ok { Value::Null } else { cb["error"].clone() },
        "fetched_at": at, "cached": cached, "account": acc_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_from_cache() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE lookup_cache (call TEXT, source TEXT, data TEXT, fetched_at TEXT, found INTEGER);
            INSERT INTO lookup_cache VALUES ('SN5N','wavelog','{\"callbook\":{\"gridsquare\":\"ko02nb\"}}','2026-11-25',1);
            INSERT INTO lookup_cache VALUES ('DL0VK','wavelog','{\"gridsquare\":\"JO41RH\",\"callbook\":{\"gridsquare\":\"\"}}','2026-11-25',1);
            INSERT INTO lookup_cache VALUES ('X1X','wavelog','{\"callbook\":{\"gridsquare\":\"nonsense\"}}','2026-11-25',1);
            INSERT INTO lookup_cache VALUES ('NF0','wavelog','{\"callbook\":{\"gridsquare\":\"JO22\"}}','2026-11-25',0);").unwrap();
        let g = super::cached_grids(&c, &["sn5n".into(), "DL0VK".into(), "X1X".into(), "NF0".into(), "BRAK".into()]).unwrap();
        assert_eq!(g.get("SN5N").and_then(|v| v.as_str()), Some("KO02NB"));
        assert_eq!(g.get("DL0VK").and_then(|v| v.as_str()), Some("JO41RH"), "empty callbook — locator from the top level");
        assert!(!g.contains_key("X1X") && !g.contains_key("NF0") && !g.contains_key("BRAK"), "{g:?}");
    }

    #[test]
    fn result_and_photo() {
        let d = json!({"callsign": "SP9JMP", "dxcc": "Poland", "dxcc_flag": "🇵🇱", "dxcc_cqz": "15", "dxcc_ituz": 28, "cont": "EU",
            "lotw_member": 12, "name": "z logu", "callbook": {"source": "HamQTH", "name": "Janek", "city": "Kraków", "gridsquare": "KN09XX",
            "cqz": "15", "ituz": "28", "image": "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg", "error": ""}});
        let u = for_ui(&d, "t", false, "SQ8BWM");
        assert_eq!(u["callbook"]["name"], "Janek");
        assert_eq!(u["callbook"]["qth"], "Kraków");
        assert_eq!(u["callbook"]["photo"], "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg");
        assert_eq!(u["cqz"], 15);
        assert_eq!(u["lotw_days"], 12);
        let def = json!({"callbook": {"name": "X", "image": "https://www.hamqth.com/images/default/hexbeam1.png"}});
        assert!(photo_url(&def).is_none(), "HamQTH default image filtered out");
        let q = json!({"callsign": "S51B", "dxcc": "SLOVENIA", "callbook": {"source": "QRZ", "fname": "Brane", "name": "Brane", "name_last": "Hvala",
            "city": "Cerkno", "addr1": "", "addr2": "Cerkno", "error": ""}});
        let u = for_ui(&q, "t", false, "a");
        assert_eq!(u["callbook"]["name"], "Brane Hvala", "QRZ: first and last name");
        assert_eq!(u["callbook"]["address"], "", "address = QTH — not repeated");
        let nf = json!({"callsign": "TE5TXX", "dxcc": "Poland", "callbook": {"error": "Not found: TE5TXX", "gridsquare": ""}});
        assert!(!callbook_found(&nf));
        assert!(for_ui(&nf, "t", false, "a")["callbook"].is_null());
    }
}

/// Locators of calls from the lookup cache — no network (map: spot dots in their real place). The server's callbook
/// (`callbook.gridsquare`), otherwise the top level; only valid locators (4–8 characters).
pub fn cached_grids(conn: &rusqlite::Connection, calls: &[String]) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let mut out = serde_json::Map::new();
    let mut st = conn.prepare("SELECT data FROM lookup_cache WHERE call = ?1 AND found = 1 ORDER BY fetched_at DESC LIMIT 1").map_err(|e| e.to_string())?;
    for c in calls.iter().take(500) {
        let call = c.trim().to_uppercase();
        let data: Option<String> = st.query_row([&call], |r| r.get(0)).ok();
        let Some(v) = data.and_then(|d| serde_json::from_str::<serde_json::Value>(&d).ok()) else { continue };
        let g = [&v["callbook"]["gridsquare"], &v["gridsquare"]]
            .iter()
            .filter_map(|x| x.as_str())
            .map(|x| x.trim().to_uppercase())
            .find(|x| {
                let b = x.as_bytes();
                matches!(b.len(), 4 | 6 | 8) && b[0].is_ascii_uppercase() && b[1].is_ascii_uppercase() && b[2].is_ascii_digit() && b[3].is_ascii_digit()
            });
        if let Some(g) = g {
            out.insert(call, serde_json::Value::String(g));
        }
    }
    Ok(out)
}
