//! Katalogi referencji PGA, POTA, WWFF (1.12.2026, Marek: „lista gmin mogłaby się pobierać co jakiś czas … a WWFF też?”):
//! nazwy w dymkach znaczników referencji, ostrzeżenie przy referencji spoza katalogu albo usuniętej z programu.
//!   PGA   http://www.spga.pl/lista_pga2.php           (HTML, 2482 gminy; tylko HTTP — certyfikat HTTPS na inną domenę)
//!   POTA  https://pota.app/all_parks_ext.csv          (CSV, ~10,6 MB: reference, name, active, …, locationDesc, …)
//!   WWFF  https://wwff.co/wwff-data/wwff_directory.csv (CSV, ~24,7 MB, codziennie: reference, status, name, program, …)
//!   IOTA  https://www.iota-world.org/…/download-file.html?path=groups.json (JSON, ~0,3 MB, 1178 grup)
//!   LLOTA https://llota.app/api/public/references (JSON, ~6,7 MB, 9461 jezior)
//!   SOTA  https://storage.sota.org.uk/summitslist.csv (CSV, ~25 MB, 182 282 szczyty; wycofane — ValidTo w przeszłości)
//! Raz na REFRESH_DAYS w tle (jak cty.csv), do katalogu danych w zwięzłej postaci `katalog-<prog>.json`
//! {"date", "source", "n", "g": {"REF": ["nazwa", aktywna 1/0, "dodatek"]}}. Nowy katalog zastępuje poprzedni tylko
//! kompletny (MIN pozycji) — strona PGA bez szyfrowania, pobranie może się urwać. Bez pobranego: PGA i programy POTA
//! z listy wbudowanej w okno (adif/pga-gminy.js, adif/pota-programy.js), nazw POTA / WWFF brak.
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

pub const REFRESH_DAYS: u64 = 30;

pub struct Kat {
    pub prog: &'static str,
    pub url: &'static str,
    min: usize,
    parse: fn(&str) -> BTreeMap<String, (String, bool, String)>,
}

pub const KATALOGI: [Kat; 6] = [
    Kat { prog: "PGA", url: "http://www.spga.pl/lista_pga2.php", min: 2000, parse: parse_pga },
    Kat { prog: "POTA", url: "https://pota.app/all_parks_ext.csv", min: 50_000, parse: parse_pota },
    Kat { prog: "WWFF", url: "https://wwff.co/wwff-data/wwff_directory.csv", min: 50_000, parse: parse_wwff },
    // IOTA (1.12, Marek: „IOTA nie mamy, pewnie też gdzieś jest baza”): grupy z iota-world.org, JSON ~0,3 MB, 1178 grup
    Kat { prog: "IOTA", url: "https://www.iota-world.org/islands-on-the-air/downloads/download-file.html?path=groups.json", min: 1000, parse: parse_iota },
    // LLOTA i SOTA (1.12, Marek: „LLOTA też … czy wszystkich mamy bazy?”)
    Kat { prog: "LLOTA", url: "https://llota.app/api/public/references", min: 5000, parse: parse_llota },
    Kat { prog: "SOTA", url: "https://storage.sota.org.uk/summitslist.csv", min: 100_000, parse: parse_sota },
];

/// CSV (RFC 4180): pola w cudzysłowach z przecinkami, podwojony cudzysłów, nowe wiersze w cudzysłowach.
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

pub fn parse_pota(text: &str) -> BTreeMap<String, (String, bool, String)> {
    by_header(text, &["reference", "name", "active", "locationDesc"])
        .into_iter()
        .filter(|r| !r[0].trim().is_empty())
        .map(|r| (r[0].trim().to_uppercase(), (r[1].trim().to_string(), r[2].trim() == "1", r[3].trim().to_string())))
        .collect()
}

pub fn parse_wwff(text: &str) -> BTreeMap<String, (String, bool, String)> {
    by_header(text, &["reference", "status", "name", "program"])
        .into_iter()
        .filter(|r| !r[0].trim().is_empty())
        .map(|r| (r[0].trim().to_uppercase(), (r[2].trim().to_string(), r[1].trim() != "deleted", r[3].trim().to_string())))
        .collect()
}

/// iota-world.org groups.json: [{refno, name, dxcc_num, …, comment}] — grupy (bez podziału na wyspy); wszystkie aktywne.
pub fn parse_iota(text: &str) -> BTreeMap<String, (String, bool, String)> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let r = g["refno"].as_str()?.trim().to_uppercase();
            Some((r, (g["name"].as_str().unwrap_or("").trim().trim_end_matches('-').trim().to_string(), true, String::new())))
        })
        .collect()
}

/// llota.app /api/public/references: [{reference_code, name, region, country_name, …}] (~6,7 MB, 9461 jezior); wszystkie aktywne.
pub fn parse_llota(text: &str) -> BTreeMap<String, (String, bool, String)> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|g| {
            let r = g["reference_code"].as_str()?.trim().to_uppercase();
            let reg = [g["region"].as_str().unwrap_or("").trim(), g["country_name"].as_str().unwrap_or("").trim()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            Some((r, (g["name"].as_str().unwrap_or("").trim().to_string(), true, reg)))
        })
        .collect()
}

/// storage.sota.org.uk summitslist.csv: pierwszy wiersz to tytuł („SOTA Summits List (Date=…)”), potem nagłówek; szczyt
/// wycofany — ValidTo (dd/mm/rrrr) w przeszłości. Dodatek: region i wysokość.
pub fn parse_sota(text: &str) -> BTreeMap<String, (String, bool, String)> {
    let body = if text.starts_with("SOTA Summits List") { text.split_once('\n').map(|x| x.1).unwrap_or("") } else { text };
    let today = crate::db::now_iso().get(..10).unwrap_or("").replace('-', "");
    by_header(body, &["SummitCode", "SummitName", "RegionName", "AltM", "ValidTo"])
        .into_iter()
        .filter(|r| !r[0].trim().is_empty())
        .map(|r| {
            let to = r[4].trim().split('/').rev().collect::<Vec<_>>().concat();   // dd/mm/rrrr → rrrrmmdd
            let alt = if r[3].trim().is_empty() { String::new() } else { format!(", {} m", r[3].trim()) };
            (r[0].trim().to_uppercase(), (r[1].trim().to_string(), to.is_empty() || to >= today, format!("{}{alt}", r[2].trim())))
        })
        .collect()
}

/// spga.pl lista_pga2.php: wiersze tabeli „<a class=text3 …>KOD</td> … gmina … powiat … województwo … tak/nie”.
pub fn parse_pga(text: &str) -> BTreeMap<String, (String, bool, String)> {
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
            out.insert(code.clone(), (cells[i + 1].clone(), cells[i + 4].to_lowercase() == "tak", format!("{}, {}", cells[i + 2], cells[i + 3])));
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

fn file(dir: &Path, prog: &str) -> PathBuf {
    dir.join(format!("katalog-{}.json", prog.to_lowercase()))
}

/// Adres do testów (atrapa): LOGGER_KATALOG_<PROG>.
fn url(k: &Kat) -> String {
    std::env::var(format!("LOGGER_KATALOG_{}", k.prog)).unwrap_or_else(|_| k.url.to_string())
}

/// Pobranie i zapis jednego katalogu (tylko kompletny zastępuje poprzedni). Ok(n) — liczba pozycji.
pub fn refresh_one(dir: &Path, k: &Kat) -> Result<usize, String> {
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
        return Err(format!("{}: niepełny katalog ({} pozycji, oczekiwane ≥ {}) — zostaje poprzedni", k.prog, g.len(), k.min));
    }
    let obj: serde_json::Map<String, Value> = g.iter().map(|(r, (n, a, x))| (r.clone(), json!([n, *a as u8, x]))).collect();
    let v = json!({"date": crate::db::now_iso().get(..10), "source": u, "n": g.len(), "g": obj});
    let p = file(dir, k.prog);
    let tmp = p.with_extension("json.nowy");
    std::fs::write(&tmp, v.to_string()).map_err(|e| format!("zapis {}: {e}", p.display()))?;
    std::fs::rename(&tmp, &p).map_err(|e| format!("zapis {}: {e}", p.display()))?;
    if let Ok(mut c) = CACHE.lock() {
        c.remove(k.prog);
    }
    Ok(g.len())
}

/// Odświeżenie katalogów starszych niż `days` (0 — wszystkich): [(program, wynik)].
pub fn refresh_if_old(dir: &Path, days: u64) -> Vec<(&'static str, Result<Option<usize>, String>)> {
    KATALOGI
        .iter()
        .map(|k| {
            let old = std::fs::metadata(file(dir, k.prog))
                .and_then(|m| m.modified())
                .map(|t| t.elapsed().map(|e| e.as_secs() >= days * 86400).unwrap_or(true))
                .unwrap_or(true);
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

/// Stan katalogów do ustawień: {PGA: {n, date}|null, …}; dla PGA cały katalog (mały — okno zastępuje wbudowaną listę),
/// dla POTA prefiksy programów (rozpoznawanie POTA w spotach).
pub fn info(dir: &Path) -> Value {
    let mut out = serde_json::Map::new();
    for k in &KATALOGI {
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

/// Nazwy referencji: [[program, referencja], …] → {"PROG REF": [nazwa, aktywna, dodatek] | null (nie ma w katalogu)};
/// program bez pobranego katalogu — pominięty (okno nie ostrzega o „nieznanej”, bo nie wie).
pub fn names(dir: &Path, refs: &[(String, String)]) -> Value {
    let mut out = serde_json::Map::new();
    let mut have: HashMap<&'static str, Option<Value>> = HashMap::new();
    for (p, r) in refs {
        let Some(k) = KATALOGI.iter().find(|k| k.prog.eq_ignore_ascii_case(p)) else { continue };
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
    fn csv_z_cudzyslowami() {
        let t = "reference,status,name,program\nSPFF-0049,active,\"Kazimierski, Landscape Park\",SPFF\r\nSPFF-0001,deleted,\"Ala \"\"ma\"\" kota\",SPFF\n";
        let w = parse_wwff(t);
        assert_eq!(w["SPFF-0049"], ("Kazimierski, Landscape Park".into(), true, "SPFF".into()));
        assert_eq!(w["SPFF-0001"], ("Ala \"ma\" kota".into(), false, "SPFF".into()), "usunięta");
        let p = parse_pota("\"reference\",\"name\",\"active\",\"entityId\",\"locationDesc\"\n\"PL-0371\",\"Kozienicki\",\"1\",\"269\",\"PL-MZ\"\n");
        assert_eq!(p["PL-0371"], ("Kozienicki".into(), true, "PL-MZ".into()));
        let i = parse_iota(r#"[{"refno":"EU-004","name":"Balearic Islands","dxcc_num":"21"},{"refno":"NA-018","name":"Greenland -main island-"}]"#);
        assert_eq!(i["EU-004"].0, "Balearic Islands");
        assert_eq!(i["NA-018"].0, "Greenland -main island", "końcowy „-” (zamiast nawiasu w źródle) obcięty");
        let l = parse_llota(r#"[{"reference_code":"LLPL-0137","name":"Zalew Zemborzycki","region":"Lubelskie","country_name":"Poland"}]"#);
        assert_eq!(l["LLPL-0137"], ("Zalew Zemborzycki".into(), true, "Lubelskie, Poland".into()));
        let s = parse_sota("SOTA Summits List (Date=01/12/2026)\nSummitCode,AssociationName,RegionName,SummitName,AltM,AltFt,ValidFrom,ValidTo\nSP/BZ-001,Poland,Beskid Zywiecki,\"Diablak (Babia Góra)\",1725,5659,01/01/2010,31/12/2099\nSP/BZ-099,Poland,Beskid,Stary,500,1640,01/01/2010,31/12/2019\n");
        assert_eq!(s["SP/BZ-001"], ("Diablak (Babia Góra)".into(), true, "Beskid Zywiecki, 1725 m".into()));
        assert!(!s["SP/BZ-099"].1, "wycofany (ValidTo w przeszłości)");
    }

    #[test]
    fn lista_pga_z_html() {
        let t = r#"<tr><td width="70" align=center> <a class=text3 align=center>UL02</td> <td width="200" align=left> <a class=text3 align=left>Szadek</td> <td width="150" align=center> <a class=text3 align=left>Zduńska Wola
</td> <td width="150" align=center> <a class=text3 align=center>Łódzkie</td> <td width="20" align=center> <a class=text3 align=center>tak</td><tr><td> <a class=text3 align=center>ZZ01</td><td> <a class=text3>Zawieszona</td><td> <a class=text3>P</td><td> <a class=text3>W</td><td> <a class=text3>nie</td>"#;
        let g = parse_pga(t);
        assert_eq!(g["UL02"], ("Szadek".into(), true, "Zduńska Wola, Łódzkie".into()));
        assert!(!g["ZZ01"].1, "zawieszona");
    }
}
