//! Reference catalogues (PGA, POTA, WWFF, IOTA, LLOTA, SOTA): names in the reference chip tooltips, a warning for a
//! reference missing from the catalogue or deleted from the programme.
//!   PGA   http://www.spga.pl/lista_pga2.php           (HTML, 2482 gminas; HTTP only — HTTPS cert is for another domain)
//!   POTA  https://pota.app/all_parks_ext.csv          (CSV, ~10.6 MB: reference, name, active, …, locationDesc, …)
//!   WWFF  https://wwff.co/wwff-data/wwff_directory.csv (CSV, ~24.7 MB, daily: reference, status, name, program, …)
//!   IOTA  https://www.iota-world.org/…/download-file.html?path=groups.json (JSON, ~0.3 MB, 1178 groups)
//!   LLOTA https://llota.app/api/public/references (JSON, ~6.7 MB, 9461 lakes)
//!   SOTA  https://storage.sota.org.uk/summitslist.csv (CSV, ~25 MB, 182 282 summits; retired — ValidTo in the past)
//! Once every REFRESH_DAYS in the background (like cty.csv), into the data directory in compact form `catalog-<prog>.json`
//! {"date", "source", "n", "g": {"REF": ["name", active 1/0, "extra"(, "grid"(, "kind"))]}}. A new catalogue replaces the
//! previous one only when complete (MIN entries) — the PGA site is unencrypted and a download may break off. Without a
//! downloaded one: PGA and POTA programmes from the lists built into the window (adif/pga-gminy.js,
//! adif/pota-programs.js); no POTA / WWFF names.
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub const REFRESH_DAYS: u64 = 30;
/// File format version: 2 — with grid and area kind. An older-format catalogue is downloaded at once, not after 30 days.
pub const FORMAT: u64 = 2;

/// Catalogue entry: name, active, extra (region, voivodeship…), grid (6 characters; POTA, WWFF, SOTA, LLOTA — the grid is
/// taken from the reference, from the smallest unit), area kind (WWFF: IUCN category — reserve Ia/Ib/IV is smaller than
/// landscape park V; the window uses it to pick the smallest of several references).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    pub name: String,
    pub active: bool,
    pub extra: String,
    pub grid: String,
    pub kind: String,
}
fn entry(name: &str, active: bool, extra: String) -> Entry {
    Entry { name: name.trim().to_string(), active, extra, ..Default::default() }
}
impl Entry {
    fn grid(mut self, g: &str) -> Self {
        let g = g.trim();
        if valid_grid(g) {
            self.grid = format!("{}{}", g[..4].to_uppercase(), g[4..].to_lowercase());
        }
        self
    }
    fn at(self, lat: &str, lon: &str) -> Self {
        if !self.grid.is_empty() {
            return self;
        }
        match (lat.trim().parse::<f64>(), lon.trim().parse::<f64>()) {
            (Ok(a), Ok(o)) if (-90.0..90.0).contains(&a) && (-180.0..180.0).contains(&o) && (a != 0.0 || o != 0.0) => {
                let g = locator(a, o);
                self.grid(&g)
            }
            _ => self,
        }
    }
    fn json(&self) -> Value {
        let mut v = vec![json!(self.name), json!(self.active as u8), json!(self.extra)];
        if !self.grid.is_empty() || !self.kind.is_empty() {
            v.push(json!(self.grid));
        }
        if !self.kind.is_empty() {
            v.push(json!(self.kind));
        }
        Value::Array(v)
    }
}
fn valid_grid(g: &str) -> bool {
    let b = g.as_bytes();
    b.len() == 6 && b[..2].iter().all(|c| (b'A'..=b'R').contains(&c.to_ascii_uppercase())) && b[2..4].iter().all(u8::is_ascii_digit)
        && b[4..].iter().all(|c| (b'A'..=b'X').contains(&c.to_ascii_uppercase()))
}
/// Maidenhead locator (6 characters) from coordinates.
pub fn locator(lat: f64, lon: f64) -> String {
    let (x, y) = (lon + 180.0, lat + 90.0);
    let c = |base: u8, v: f64| (base + v as u8) as char;
    [c(b'A', x / 20.0), c(b'A', y / 10.0), c(b'0', (x % 20.0) / 2.0), c(b'0', y % 10.0), c(b'a', (x % 2.0) * 12.0), c(b'a', (y % 1.0) * 24.0)]
        .iter()
        .collect()
}

pub struct Catalog {
    pub prog: &'static str,
    pub url: &'static str,
    min: usize,
    parse: fn(&str) -> BTreeMap<String, Entry>,
}

pub const CATALOGS: [Catalog; 6] = [
    Catalog { prog: "PGA", url: "http://www.spga.pl/lista_pga2.php", min: 2000, parse: parse_pga },
    Catalog { prog: "POTA", url: "https://pota.app/all_parks_ext.csv", min: 50_000, parse: parse_pota },
    Catalog { prog: "WWFF", url: "https://wwff.co/wwff-data/wwff_directory.csv", min: 50_000, parse: parse_wwff },
    // IOTA: groups from iota-world.org, JSON ~0.3 MB, 1178 groups
    Catalog { prog: "IOTA", url: "https://www.iota-world.org/islands-on-the-air/downloads/download-file.html?path=groups.json", min: 1000, parse: parse_iota },
    Catalog { prog: "LLOTA", url: "https://llota.app/api/public/references", min: 5000, parse: parse_llota },
    Catalog { prog: "SOTA", url: "https://storage.sota.org.uk/summitslist.csv", min: 100_000, parse: parse_sota },
];

/// CSV (RFC 4180): quoted fields with commas, doubled quotes, newlines inside quotes.
pub fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut field, mut q) = (Vec::new(), Vec::new(), String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if q {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    field.push('"');
                    it.next();
                } else {
                    q = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => q = true,
                ',' => row.push(std::mem::take(&mut field)),
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                }
                '\r' => {}
                _ => field.push(c),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn by_header(text: &str, cols: &[&str]) -> Vec<Vec<String>> {
    let mut rows = csv(text).into_iter();
    let Some(head) = rows.next() else { return vec![] };
    let idx: Vec<Option<usize>> = cols.iter().map(|c| head.iter().position(|h| h.trim().trim_start_matches('\u{feff}') == *c)).collect();
    rows.map(|r| idx.iter().map(|i| i.and_then(|i| r.get(i)).cloned().unwrap_or_default()).collect()).collect()
}

pub fn parse_pota(text: &str) -> BTreeMap<String, Entry> {
    by_header(text, &["reference", "name", "active", "locationDesc", "grid", "latitude", "longitude"])
        .into_iter()
        .filter(|r| !r[0].trim().is_empty())
        .map(|r| (r[0].trim().to_uppercase(), entry(&r[1], r[2].trim() == "1", r[3].trim().to_string()).grid(&r[4]).at(&r[5], &r[6])))
        .collect()
}

pub fn parse_wwff(text: &str) -> BTreeMap<String, Entry> {
    by_header(text, &["reference", "status", "name", "program", "iaruLocator", "latitude", "longitude", "IUCNcat"])
        .into_iter()
        .filter(|r| !r[0].trim().is_empty())
        .map(|r| {
            let mut p = entry(&r[2], r[1].trim() != "deleted", r[3].trim().to_string()).grid(&r[4]).at(&r[5], &r[6]);
            let k = r[7].trim().trim_start_matches("Cat").trim();
            p.kind = if k.is_empty() || k.eq_ignore_ascii_case("n/a") || k == "-" { String::new() } else { k.to_string() };
            (r[0].trim().to_uppercase(), p)
        })
        .collect()
}

/// iota-world.org groups.json: [{refno, name, dxcc_num, …, comment}] — groups (not split into islands); all active.
pub fn parse_iota(text: &str) -> BTreeMap<String, Entry> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let r = g["refno"].as_str()?.trim().to_uppercase();
            Some((r, entry(g["name"].as_str().unwrap_or("").trim().trim_end_matches('-'), true, String::new())))
        })
        .collect()
}

/// llota.app /api/public/references: [{reference_code, name, region, country_name, …}] (~6.7 MB, 9461 lakes); all active.
pub fn parse_llota(text: &str) -> BTreeMap<String, Entry> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let r = g["reference_code"].as_str()?.trim().to_uppercase();
            let reg = [g["region"].as_str().unwrap_or("").trim(), g["country_name"].as_str().unwrap_or("").trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            let s = |k: &str| match &g[k] { Value::String(x) => x.clone(), Value::Number(n) => n.to_string(), _ => String::new() };
            Some((r, entry(g["name"].as_str().unwrap_or(""), true, reg).grid(&s("grid_locator")).at(&s("latitude"), &s("longitude"))))
        })
        .collect()
}

/// storage.sota.org.uk summitslist.csv: the first line is a title ("SOTA Summits List (Date=…)"), then the header; a
/// retired summit has ValidTo (dd/mm/yyyy) in the past. Extra: region and altitude.
pub fn parse_sota(text: &str) -> BTreeMap<String, Entry> {
    let body = if text.starts_with("SOTA Summits List") { text.split_once('\n').map(|x| x.1).unwrap_or("") } else { text };
    let today = crate::db::now_iso().get(..10).unwrap_or("").replace('-', "");
    by_header(body, &["SummitCode", "SummitName", "RegionName", "AltM", "ValidTo", "Latitude", "Longitude"])
        .into_iter()
        .filter(|r| !r[0].trim().is_empty())
        .map(|r| {
            let to = r[4].trim().split('/').rev().collect::<Vec<_>>().concat();   // dd/mm/yyyy → yyyymmdd
            let alt = if r[3].trim().is_empty() { String::new() } else { format!(", {} m", r[3].trim()) };
            (r[0].trim().to_uppercase(), entry(&r[1], to.is_empty() || to >= today, format!("{}{alt}", r[2].trim())).at(&r[5], &r[6]))
        })
        .collect()
}

/// spga.pl lista_pga2.php: table rows "<a class=text3 …>CODE</td> … gmina … powiat … voivodeship … tak/nie".
pub fn parse_pga(text: &str) -> BTreeMap<String, Entry> {
    let cells: Vec<String> = text
        .split("<a class=text3")
        .skip(1)
        .map(|c| {
            let v = c.split_once('>').map(|x| x.1).unwrap_or("");
            let v = v.split("</td>").next().unwrap_or("");
            unescape(v).split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .collect();
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i + 4 < cells.len() {
        let code = &cells[i];
        let b = code.as_bytes();
        if b.len() == 4 && b[0].is_ascii_uppercase() && b[1].is_ascii_uppercase() && b[2].is_ascii_digit() && b[3].is_ascii_digit() {
            out.insert(code.clone(), entry(&cells[i + 1], cells[i + 4].to_lowercase() == "tak", format!("{}, {}", cells[i + 2], cells[i + 3])));
            i += 5;
        } else {
            i += 1;
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#39;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
}

/// File name of a programme's catalogue (formerly `katalog-<prog>.json` — renamed at startup, db::migrate_names).
pub fn file_name(prog: &str) -> String {
    format!("catalog-{}.json", prog.to_lowercase())
}

fn file(dir: &Path, prog: &str) -> PathBuf {
    dir.join(file_name(prog))
}

/// Address for tests (mock): LOG4WAVE_CATALOG_<PROG>.
fn url(k: &Catalog) -> String {
    std::env::var(format!("LOG4WAVE_CATALOG_{}", k.prog)).unwrap_or_else(|_| k.url.to_string())
}

/// Download and save one catalogue (only a complete one replaces the previous). Ok(n) — number of entries.
pub fn refresh_one(dir: &Path, k: &Catalog) -> Result<usize, String> {
    let u = url(k);
    let resp = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("Log4Wave/", env!("CARGO_PKG_VERSION")))
        .build()
        .get(&u)
        .call()
        .map_err(|e| format!("{}: {e}", k.prog))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut resp.into_reader(), &mut bytes).map_err(|e| format!("{}: {e}", k.prog))?;
    let text = String::from_utf8_lossy(&bytes);
    let g = (k.parse)(&text);
    if g.len() < k.min {
        return Err(tr!("{}: incomplete catalogue ({} entries, expected ≥ {}) — keeping the previous one",
                       "{}: niepełny katalog ({} pozycji, oczekiwane ≥ {}) — zostaje poprzedni", k.prog, g.len(), k.min));
    }
    let obj: serde_json::Map<String, Value> = g.iter().map(|(r, p)| (r.clone(), p.json())).collect();
    let v = json!({"date": crate::db::now_iso().get(..10), "source": u, "n": g.len(), "v": FORMAT, "g": obj});
    let p = file(dir, k.prog);
    let tmp = p.with_extension("json.new");
    std::fs::write(&tmp, v.to_string()).map_err(|e| tr!("writing {}: {e}", "zapis {}: {e}", p.display()))?;
    std::fs::rename(&tmp, &p).map_err(|e| tr!("writing {}: {e}", "zapis {}: {e}", p.display()))?;
    if let Ok(mut c) = CACHE.lock() {
        c.remove(k.prog);
    }
    Ok(g.len())
}

/// Refresh catalogues older than `days` (0 — all): [(programme, result)].
pub fn refresh_if_old(dir: &Path, days: u64) -> Vec<(&'static str, Result<Option<usize>, String>)> {
    CATALOGS
        .iter()
        .map(|k| {
            let old = std::fs::metadata(file(dir, k.prog))
                .and_then(|m| m.modified())
                .map(|t| t.elapsed().map(|e| e.as_secs() >= days * 86400).unwrap_or(true))
                .unwrap_or(true)
                || load(dir, k.prog).map(|v| v["v"].as_u64().unwrap_or(1) < FORMAT).unwrap_or(true);
            (k.prog, if old { refresh_one(dir, k).map(Some) } else { Ok(None) })
        })
        .collect()
}

static CACHE: Mutex<BTreeMap<&'static str, Value>> = Mutex::new(BTreeMap::new());

fn load(dir: &Path, prog: &'static str) -> Option<Value> {
    let mut c = CACHE.lock().ok()?;
    if let Some(v) = c.get(prog) {
        return Some(v.clone());
    }
    let v: Value = serde_json::from_str(&std::fs::read_to_string(file(dir, prog)).ok()?).ok()?;
    c.insert(prog, v.clone());
    Some(v)
}

/// Catalogue state for the settings: {PGA: {n, date}|null, …}; for PGA the whole catalogue (small — the window replaces its
/// built-in list), for POTA the programme prefixes (recognising POTA in spots).
pub fn info(dir: &Path) -> Value {
    let mut out = serde_json::Map::new();
    for k in &CATALOGS {
        let v = load(dir, k.prog);
        let mut o = json!({"n": v.as_ref().and_then(|v| v["n"].as_u64()), "date": v.as_ref().and_then(|v| v["date"].as_str().map(String::from))});
        if let Some(v) = &v {
            match k.prog {
                "PGA" => o["g"] = v["g"].clone(),
                "POTA" => {
                    let mut p: Vec<String> = v["g"].as_object().map(|g| g.keys().filter_map(|r| r.split('-').next().map(String::from)).collect()).unwrap_or_default();
                    p.sort();
                    p.dedup();
                    o["prefixes"] = json!(p);
                }
                _ => {}
            }
        }
        out.insert(k.prog.to_string(), o);
    }
    Value::Object(out)
}

/// Reference names: [[programme, reference], …] → {"PROG REF": [name, active, extra(, grid(, kind))] | null (not in the
/// catalogue)}; a programme without a downloaded catalogue is skipped (the window does not warn about "unknown" — it can't know).
pub fn names(dir: &Path, refs: &[(String, String)]) -> Value {
    let mut out = serde_json::Map::new();
    let mut have: HashMap<&'static str, Option<Value>> = HashMap::new();
    for (p, r) in refs {
        let Some(k) = CATALOGS.iter().find(|k| k.prog.eq_ignore_ascii_case(p)) else { continue };
        let cat = have.entry(k.prog).or_insert_with(|| load(dir, k.prog));
        let Some(cat) = cat else { continue };
        let r = r.trim().to_uppercase();
        out.insert(format!("{} {}", k.prog, r), cat["g"].get(&r).cloned().unwrap_or(Value::Null));
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_with_quotes() {
        let t = "reference,status,name,program\nSPFF-0049,active,\"Kazimierski, Landscape Park\",SPFF\r\nSPFF-0001,deleted,\"Ala \"\"ma\"\" kota\",SPFF\n";
        let w = parse_wwff(t);
        assert_eq!((w["SPFF-0049"].name.as_str(), w["SPFF-0049"].active, w["SPFF-0049"].extra.as_str()), ("Kazimierski, Landscape Park", true, "SPFF"));
        assert_eq!((w["SPFF-0001"].name.as_str(), w["SPFF-0001"].active), ("Ala \"ma\" kota", false), "deleted");
        let p = parse_pota("\"reference\",\"name\",\"active\",\"entityId\",\"locationDesc\",\"latitude\",\"longitude\",\"grid\"\n\"PL-0371\",\"Kozienicki\",\"1\",\"269\",\"PL-MZ\",\"51.57\",\"21.55\",\"KO01HN\"\n\"PL-0001\",\"Bez lokatora\",\"1\",\"269\",\"PL-LU\",\"51.2479\",\"22.5684\",\"\"\n");
        assert_eq!(p["PL-0371"], Entry { name: "Kozienicki".into(), active: true, extra: "PL-MZ".into(), grid: "KO01hn".into(), kind: "".into() });
        assert_eq!(p["PL-0001"].grid, "KO11gf", "grid from coordinates when the column is empty");
        let i = parse_iota(r#"[{"refno":"EU-004","name":"Balearic Islands","dxcc_num":"21"},{"refno":"NA-018","name":"Greenland -main island-"}]"#);
        assert_eq!(i["EU-004"].name, "Balearic Islands");
        assert_eq!(i["NA-018"].name, "Greenland -main island", "trailing \"-\" (instead of a bracket in the source) cut off");
        let l = parse_llota(r#"[{"reference_code":"LLPL-0137","name":"Zalew Zemborzycki","region":"Lubelskie","country_name":"Poland"}]"#);
        assert_eq!((l["LLPL-0137"].name.as_str(), l["LLPL-0137"].extra.as_str(), l["LLPL-0137"].grid.as_str()), ("Zalew Zemborzycki", "Lubelskie, Poland", ""));
        let l = parse_llota(r#"[{"reference_code":"LLPL-0044","name":"Zalew Zakrzówek","latitude":"50.0378","longitude":"19.9122","grid_locator":"JO90wa"}]"#);
        assert_eq!(l["LLPL-0044"].grid, "JO90wa");
        let s = parse_sota("SOTA Summits List (Date=01/12/2026)\nSummitCode,AssociationName,RegionName,SummitName,AltM,AltFt,Longitude,Latitude,ValidFrom,ValidTo\nSP/BZ-001,Poland,Beskid Zywiecki,\"Diablak (Babia Góra)\",1725,5659,19.5296,49.5733,01/01/2010,31/12/2099\nSP/BZ-099,Poland,Beskid,Stary,500,1640,,,01/01/2010,31/12/2019\n");
        assert_eq!((s["SP/BZ-001"].name.as_str(), s["SP/BZ-001"].active, s["SP/BZ-001"].extra.as_str(), s["SP/BZ-001"].grid.as_str()), ("Diablak (Babia Góra)", true, "Beskid Zywiecki, 1725 m", "JN99sn"));
        assert!(!s["SP/BZ-099"].active, "retired (ValidTo in the past)");
        let w = parse_wwff("reference,status,name,program,iaruLocator,latitude,longitude,IUCNcat\nSPFF-0026,active,Bielansko-Tyniecki,SPFF,JO90WB,50.04,19.85,Cat V\nSPFF-0355,active,Skala,SPFF,,,,n/a\n");
        assert_eq!((w["SPFF-0026"].grid.as_str(), w["SPFF-0026"].kind.as_str()), ("JO90wb", "V"));
        assert_eq!(w["SPFF-0355"].json(), serde_json::json!(["Skala", 1, "SPFF"]), "no grid and kind — short entry");
        assert_eq!(w["SPFF-0026"].json(), serde_json::json!(["Bielansko-Tyniecki", 1, "SPFF", "JO90wb", "V"]));
    }

    #[test]
    fn pga_list_from_html() {
        let t = r#"<tr><td width="70" align=center> <a class=text3 align=center>UL02</td> <td width="200" align=left> <a class=text3 align=left>Szadek</td> <td width="150" align=center> <a class=text3 align=left>Zduńska Wola
</td> <td width="150" align=center> <a class=text3 align=center>Łódzkie</td> <td width="20" align=center> <a class=text3 align=center>tak</td><tr><td> <a class=text3 align=center>ZZ01</td><td> <a class=text3>Zawieszona</td><td> <a class=text3>P</td><td> <a class=text3>W</td><td> <a class=text3>nie</td>"#;
        let g = parse_pga(t);
        assert_eq!((g["UL02"].name.as_str(), g["UL02"].active, g["UL02"].extra.as_str()), ("Szadek", true, "Zduńska Wola, Łódzkie"));
        assert!(!g["ZZ01"].active, "suspended");
    }
}
