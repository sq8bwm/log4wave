//! Klient Wavelog REST API v2 (Bearer wl2_…, koperty {data, meta} / {error}).
//! Limit zapytań (429) obsługuje sam: czeka tyle, ile każe Retry-After (najwyżej 2 min), i ponawia.
//! Token nigdy nie trafia do komunikatów błędów.

use serde_json::Value;
use std::time::Duration;

pub struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
}

pub struct Resp {
    pub status: u16,
    pub body: Value,
}

impl Resp {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    /// „kod: komunikat” z koperty błędu (do raportu).
    pub fn error_text(&self) -> String {
        let e = &self.body["error"];
        let mut s = format!("HTTP {} {}: {}", self.status, e["code"].as_str().unwrap_or("?"), e["message"].as_str().unwrap_or(""));
        if !e["details"].is_null() {
            s.push_str(&format!(" {}", e["details"]));
        }
        s
    }
}

impl Client {
    pub fn new(base: &str, token: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("Log4Wave/", env!("CARGO_PKG_VERSION")))
            .build();
        Client { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// Adres bez przepisywania adresów (mod_rewrite) wymaga „/index.php” — sprawdza oba warianty, zwraca działający
    /// klienta i odpowiedź /token (właściciel, zakresy).
    pub fn probe(base: &str, token: &str) -> Result<(Client, Value), String> {
        let base = base.trim_end_matches('/');
        let mut variants = vec![base.to_string()];
        if !base.ends_with("/index.php") {
            variants.push(format!("{base}/index.php"));
        }
        let mut last = String::new();
        for b in variants {
            let c = Client::new(&b, token);
            match c.request("GET", "token", None) {
                Ok(r) if r.ok() && r.body["data"].is_object() => return Ok((c, r.body["data"].clone())),
                Ok(r) if r.status == 401 || r.status == 403 => return Err(format!("{}: token odrzucony — {}", b, r.error_text())),
                Ok(r) => last = format!("{b}: HTTP {}", r.status),
                Err(e) => last = e,
            }
        }
        Err(format!("nie znalazłam API v2 Waveloga pod tym adresem ({last})"))
    }

    pub fn request(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Resp, String> {
        let url = format!("{}/api/v2/{}", self.base, path);
        for attempt in 0..6 {
            let req = self
                .agent
                .request(method, &url)
                .set("Authorization", &format!("Bearer {}", self.token))
                .set("Accept", "application/json");
            let res = match body {
                Some(b) => req.send_json(b.clone()),
                None => req.call(),
            };
            let (status, retry, r) = match res {
                Ok(r) => (r.status(), None, r),
                Err(ureq::Error::Status(code, r)) => {
                    let retry = r.header("Retry-After").and_then(|v| v.trim().parse::<u64>().ok());
                    (code, retry, r)
                }
                Err(ureq::Error::Transport(t)) => return Err(format!("{method} {path}: połączenie: {t}")),
            };
            if status == 429 && attempt < 5 {
                let wait = retry.unwrap_or(30).clamp(1, 120);
                eprintln!("  limit zapytań Waveloga — czekam {wait} s");
                std::thread::sleep(Duration::from_secs(wait));
                continue;
            }
            let text = r.into_string().unwrap_or_default();
            let body = if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::String(text)) };
            return Ok(Resp { status, body });
        }
        Err(format!("{method} {path}: limit zapytań nie ustąpił"))
    }

    /// Wszystkie strony listy łączności (JSON, po 5000).
    pub fn all_qsos(&self, station_ids: &[i64], progress: &dyn Fn(usize, usize)) -> Result<Vec<Value>, String> {
        let ids: Vec<String> = station_ids.iter().map(|i| i.to_string()).collect();
        let mut out = Vec::new();
        let mut page = 1;
        loop {
            let r = self.request("GET", &format!("qso?station_id={}&per_page=5000&page={page}", ids.join(",")), None)?;
            if !r.ok() {
                return Err(format!("pobieranie łączności, strona {page}: {}", r.error_text()));
            }
            let data = r.body["data"].as_array().ok_or("pobieranie łączności: brak „data”")?;
            out.extend(data.iter().cloned());
            let meta = &r.body["meta"];
            eprintln!("  pobrane {} z {}", out.len(), meta["total"]);
            progress(out.len(), meta["total"].as_u64().unwrap_or(0) as usize);
            if !meta["has_more"].as_bool().unwrap_or(false) || data.is_empty() {
                break;
            }
            page += 1;
        }
        Ok(out)
    }
}
