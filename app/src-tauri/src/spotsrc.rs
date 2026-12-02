//! Spoty z serwisów programów (1.12.2026, Marek: „spoty z llota.app … pewnie też pota.app … oraz wwff.co/dx-cluster; do wyboru,
//! w menu i w menu pod prawym myszki”): aktywacje często nie trafiają na DX Cluster (llota.app — „spoty nie wchodzą
//! automatycznie na DX Cluster”, SQ9SZ w Guru-RF/OpenX6X00#81). Publiczne listy JSON, bez logowania:
//!   POTA   https://api.pota.app/spot/activator        (spotTime UTC bez strefy, frequency w kHz jako tekst)
//!   WWFF   https://spots.wwff.co/static/spots.json     (spot_time — Unix, frequency_khz)
//!   LLOTA  https://llota.app/api/spots                 (frequency w kHz albo MHz — jak formatFrequency strony; is_active=false — QRT)
//! Co 60 s każde włączone źródło; do okna zdarzenia „dxc” {type: "spot", …, source: "POTA"} — ta sama lista co DX Cluster
//! (dxcluster.rs), referencja i nazwa w komentarzu („POTA US-0619 Allegheny National Forest · …”), więc kliknięcie spotu wpisuje
//! referencję jak dla spotu z clustra. Wysyłane tylko nowe i zmienione (klucz: źródło + znak + referencja).
use crate::dxcluster::Emit;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc;
use std::time::Duration;

#[derive(serde::Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SrcCfg {
    #[serde(default)]
    pub pota: bool,
    #[serde(default)]
    pub wwff: bool,
    #[serde(default)]
    pub llota: bool,
}

pub const POTA_URL: &str = "https://api.pota.app/spot/activator";
pub const WWFF_URL: &str = "https://spots.wwff.co/static/spots.json";
pub const LLOTA_URL: &str = "https://llota.app/api/spots";
const EVERY: Duration = Duration::from_secs(60);

/// Spot w postaci zdarzenia „dxc” (jak dxcluster.rs) + źródło.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub source: &'static str,
    pub call: String,
    pub freq_khz: f64,
    pub mode: String,
    pub reference: String,
    pub name: String,
    pub comment: String,
    pub spotter: String,
    /// UTC „YYYY-MM-DDTHH:MM”
    pub when: String,
    pub grid: Option<String>,
}

impl Spot {
    fn event(&self) -> Value {
        let comment = [format!("{} {}", self.source, self.reference), self.name.clone(), self.mode.clone(), self.comment.clone()]
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        json!({"type": "spot", "freq_khz": self.freq_khz, "call": self.call, "spotter": self.spotter, "comment": comment,
               "time": self.when.get(11..16).map(|t| t.replace(':', "")).unwrap_or_default(), "date": self.when.get(..10),
               "grid": self.grid, "live": true, "source": self.source})
    }
}

fn s(v: &Value) -> String {
    match v {
        Value::String(x) => x.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn f(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(x) => x.trim().replace(',', ".").parse().ok(),
        _ => None,
    }
}
/// ISO (z „Z” albo bez — UTC) albo znacznik Unix → „YYYY-MM-DDTHH:MM”
fn when(v: &Value) -> String {
    if let Some(n) = v.as_i64() {
        return chrono::DateTime::from_timestamp(n, 0).map(|d| d.format("%Y-%m-%dT%H:%M").to_string()).unwrap_or_default();
    }
    let t = s(v);
    t.get(..16).map(|x| x.replace(' ', "T")).unwrap_or_default()
}

pub fn parse_pota(v: &Value) -> Vec<Spot> {
    v.as_array().into_iter().flatten().filter(|x| !x["invalid"].as_bool().unwrap_or(false)).filter_map(|x| {
        Some(Spot {
            source: "POTA", call: s(&x["activator"]).to_uppercase(), freq_khz: f(&x["frequency"])?, mode: s(&x["mode"]),
            reference: s(&x["reference"]).to_uppercase(), name: s(&x["name"]), comment: s(&x["comments"]), spotter: s(&x["spotter"]).to_uppercase(),
            when: when(&x["spotTime"]), grid: Some(s(&x["grid6"])).filter(|g| !g.is_empty()),
        })
    }).filter(|p| !p.call.is_empty() && p.freq_khz > 0.0).collect()
}

pub fn parse_wwff(v: &Value) -> Vec<Spot> {
    v.as_array().into_iter().flatten().filter_map(|x| {
        Some(Spot {
            source: "WWFF", call: s(&x["activator"]).to_uppercase(), freq_khz: f(&x["frequency_khz"])?, mode: s(&x["mode"]),
            reference: s(&x["reference"]).to_uppercase(), name: s(&x["reference_name"]), comment: s(&x["remarks"]),
            spotter: s(&x["spotter"]).to_uppercase(), when: when(&x["spot_time"]), grid: None,
        })
    }).filter(|p| !p.call.is_empty() && p.freq_khz > 0.0).collect()
}

pub fn parse_llota(v: &Value) -> Vec<Spot> {
    let list = v.as_array().cloned().or_else(|| v["data"].as_array().cloned()).or_else(|| v["spots"].as_array().cloned()).unwrap_or_default();
    list.iter().filter(|x| !matches!(x["is_active"], Value::Bool(false)) && x["is_active"].as_i64() != Some(0)).filter_map(|x| {
        let fq = f(&x["frequency"])?;
        // ostatni wpis historii (komentarz, spotujący)
        let last = x["history"].as_array().and_then(|h| h.iter().max_by_key(|e| s(&e["timestamp"])).cloned()).unwrap_or(Value::Null);
        Some(Spot {
            source: "LLOTA", call: s(&x["callsign"]).to_uppercase(), freq_khz: if fq < 1000.0 { fq * 1000.0 } else { fq }, mode: s(&x["mode"]),
            reference: s(&x["reference"]).to_uppercase(), name: s(&x["reference_name"]), comment: s(&last["comment"]),
            spotter: { let sp = s(&last["spotter_callsign"]); if sp.is_empty() { s(&x["spotted_by_app"]) } else { sp } }.to_uppercase(),
            when: when(if x["updated_at"].is_null() { &x["created_at"] } else { &x["updated_at"] }), grid: None,
        })
    }).filter(|p| !p.call.is_empty() && p.freq_khz > 0.0).collect()
}

fn fetch(url: &str) -> Result<Value, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).build();
    agent
        .get(url)
        .set("User-Agent", concat!("Log4Wave/", env!("CARGO_PKG_VERSION")))
        .set("Accept", "application/json")
        .call()
        .map_err(|e| format!("{url}: {e}"))?
        .into_json::<Value>()
        .map_err(|e| format!("{url}: {e}"))
}

/// Adresy do testów (atrapy): LOGGER_SPOTS_POTA / _WWFF / _LLOTA.
fn url(env: &str, default: &'static str) -> String {
    std::env::var(env).unwrap_or_else(|_| default.to_string())
}

pub fn start(emit: Emit) -> mpsc::Sender<SrcCfg> {
    let (tx, rx) = mpsc::channel::<SrcCfg>();
    std::thread::spawn(move || {
        let mut cfg = SrcCfg::default();
        // ostatnio wysłane: (źródło, znak, referencja) → (częstotliwość, czas) — tylko nowe i zmienione do okna
        let mut seen: HashMap<(&'static str, String, String), (u64, String)> = HashMap::new();
        let mut errs: HashMap<&'static str, String> = HashMap::new();
        loop {
            let sources: [(&'static str, bool, String, fn(&Value) -> Vec<Spot>); 3] = [
                ("POTA", cfg.pota, url("LOGGER_SPOTS_POTA", POTA_URL), parse_pota),
                ("WWFF", cfg.wwff, url("LOGGER_SPOTS_WWFF", WWFF_URL), parse_wwff),
                ("LLOTA", cfg.llota, url("LOGGER_SPOTS_LLOTA", LLOTA_URL), parse_llota),
            ];
            for (name, on, u, parse) in sources {
                if !on {
                    seen.retain(|k, _| k.0 != name);
                    continue;
                }
                match fetch(&u) {
                    Ok(v) => {
                        if errs.remove(name).is_some() {
                            eprintln!("spoty {name}: znowu działa");
                        }
                        let list = parse(&v);
                        let keys: Vec<_> = list.iter().map(|p| (name, p.call.clone(), p.reference.clone())).collect();
                        for p in &list {
                            let k = (name, p.call.clone(), p.reference.clone());
                            let sig = ((p.freq_khz * 10.0).round() as u64, p.when.clone());
                            if seen.get(&k) != Some(&sig) {
                                seen.insert(k, sig);
                                emit(p.event());
                            }
                        }
                        seen.retain(|k, _| k.0 != name || keys.contains(k));
                        emit(json!({"type": "source", "source": name, "ok": true, "n": list.len()}));
                    }
                    Err(e) => {
                        if errs.get(name) != Some(&e) {
                            eprintln!("spoty {name}: {e}");
                            emit(json!({"type": "source", "source": name, "ok": false, "error": e}));
                            errs.insert(name, e);
                        }
                    }
                }
            }
            // czekanie do następnego odczytu; nowa konfiguracja — od razu (włączone źródło pobierane bez czekania)
            match rx.recv_timeout(EVERY) {
                Ok(n) => cfg = n,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            while let Ok(n) = rx.try_recv() {
                cfg = n;
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pota_wwff_llota_na_spot() {
        let p = parse_pota(&json!([{"activator": "k3es", "frequency": "7064.95", "mode": "CW", "reference": "US-0619",
            "name": "Allegheny National Forest", "spotTime": "2026-12-01T19:35:51", "comments": "539 tnx", "spotter": "WB3DDJ",
            "grid6": "FN01kl", "invalid": null}, {"activator": "X", "frequency": "14000", "invalid": true}]));
        assert_eq!(p.len(), 1, "invalid pominięty");
        let e = p[0].event();
        assert_eq!((e["call"].as_str(), e["freq_khz"].as_f64(), e["time"].as_str(), e["date"].as_str(), e["source"].as_str()),
                   (Some("K3ES"), Some(7064.95), Some("1935"), Some("2026-12-01"), Some("POTA")));
        assert_eq!(e["comment"].as_str(), Some("POTA US-0619 · Allegheny National Forest · CW · 539 tnx"));
        let w = parse_wwff(&json!([{"activator": "K3ES", "frequency_khz": 7065, "mode": "CW", "reference": "KFF-0619",
            "reference_name": "Allegheny", "remarks": "RBN", "spotter": "KG6NFJ", "spot_time": 1796153612}]));
        assert_eq!((w[0].when.as_str(), w[0].freq_khz), ("2026-12-01T19:33", 7065.0));
        let l = parse_llota(&json!([{"callsign": "sp8qc/p", "frequency": "7.155", "mode": "SSB", "reference": "LLPL-0672",
            "reference_name": "Staw Posmyk", "updated_at": "2026-06-06T10:04:00Z", "is_active": true,
            "history": [{"timestamp": "2026-06-06T10:03:00Z", "comment": "QRV", "spotter_callsign": "SQ8BWM"}]},
            {"callsign": "SP4VIT", "frequency": 7155, "is_active": false}]));
        assert_eq!(l.len(), 1, "QRT pominięty");
        assert_eq!((l[0].call.as_str(), l[0].freq_khz, l[0].spotter.as_str(), l[0].when.as_str()), ("SP8QC/P", 7155.0, "SQ8BWM", "2026-06-06T10:04"));
    }
}
