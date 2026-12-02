//! Czy jest nowsze wydanie (2.12.2026, Marek: „sprawdzanie nowej wersji z informacją o nowej w pasku na dole —
//! coś takiego mamy już w radiodyplom-bridge”). Jak w mostku (src/updates.js): ŚWIADOMIE tylko powiadomienie, bez
//! samoaktualizacji — program chodzi w trakcie pracy w eterze (restart przerwałby nasłuch WSJT-X i CAT), instalatory
//! nie są podpisane (pobrana aktualizacja i tak trafiłaby na SmartScreen / Gatekeeper), a paczki deb / rpm / AUR
//! aktualizuje menedżer pakietów. Wychodzi do api.github.com, więc da się wyłączyć (okno: ⚙ → O programie).
//! Brak sieci to nie problem — błąd wraca do okna, które go nie pokazuje jako awarii.

use std::time::Duration;

pub const REPO: &str = "sq8bwm/log4wave";

/// „v0.1.10” → [0, 1, 10]; cokolwiek innego niż liczby rozdzielone kropkami → None.
fn parts(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    if v.is_empty() {
        return None;
    }
    v.split('.').map(|x| x.parse().ok()).collect()
}

/// Czy `latest` jest nowsze od `current` — porównanie SKŁADOWYMI, nie tekstem („0.1.9” < „0.1.10”; tekstowo odwrotnie,
/// w co wpadła numeracja mostka). Śmieci po którejkolwiek stronie → false.
pub fn is_newer(latest: &str, current: &str) -> bool {
    let (Some(a), Some(b)) = (parts(latest), parts(current)) else { return false };
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Odpowiedź GitHuba (`releases/latest` — bez szkiców i wydań wstępnych) → to, co dostaje okno.
pub fn from_release(v: &serde_json::Value, current: &str) -> Result<serde_json::Value, String> {
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    if parts(tag).is_none() {
        return Err(format!("wydanie bez numeru wersji ({tag:?})"));
    }
    let latest = tag.trim_start_matches(['v', 'V']);
    let url = v["html_url"].as_str().filter(|u| u.starts_with("https://github.com/")).map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases/latest"));
    Ok(serde_json::json!({"latest": latest, "current": current, "newer": is_newer(latest, current), "url": url}))
}

/// Numer wydania z adresu, na który przekierowuje strona `…/releases/latest`: `…/releases/tag/v0.1.1` → `v0.1.1`.
/// Tylko nasze repozytorium i kształt numeru wersji — cokolwiek innego → None.
pub fn tag_from_location(loc: &str) -> Option<String> {
    let tag = loc.trim().strip_prefix(&format!("https://github.com/{REPO}/releases/tag/"))?;
    parts(tag).map(|_| tag.to_string())
}

/// Strona `github.com/<repo>/releases/latest` przekierowuje (302) na najnowsze wydanie — bez limitu API (2.12, 16:25:
/// api.github.com oddał 403, bo 60 zapytań na godzinę dzielą wszystkie urządzenia za jednym adresem domowej sieci).
fn via_redirect(agent: &ureq::Agent, ua: &str) -> Result<String, String> {
    let url = format!("https://github.com/{REPO}/releases/latest");
    let resp = match agent.head(&url).set("User-Agent", ua).call() {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(e) => return Err(e.to_string()),
    };
    let loc = resp.header("location").ok_or_else(|| format!("{url}: HTTP {} bez przekierowania", resp.status()))?;
    tag_from_location(loc).ok_or_else(|| format!("{url}: przekierowanie na {loc}"))
}

/// Zapasowo: api.github.com (`releases/latest` — bez szkiców i wydań wstępnych; 60 zapytań na godzinę z adresu).
fn via_api(agent: &ureq::Agent, ua: &str) -> Result<serde_json::Value, String> {
    let resp = agent.get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .set("Accept", "application/vnd.github+json").set("User-Agent", ua).call();
    match resp {
        Ok(r) => r.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(403 | 429, _)) => Err("GitHub chwilowo ogranicza zapytania z tego adresu (HTTP 403)".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// Najnowsze wydanie: najpierw przekierowanie strony wydań, potem API. Błąd tylko, gdy obie drogi zawiodą.
pub fn check() -> Result<serde_json::Value, String> {
    let current = env!("CARGO_PKG_VERSION");
    let ua = format!("Log4Wave/{current}");
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).redirects(0).build();
    let e1 = match via_redirect(&agent, &ua) {
        Ok(tag) => {
            let url = format!("https://github.com/{REPO}/releases/tag/{tag}");
            return from_release(&serde_json::json!({"tag_name": tag, "html_url": url}), current);
        }
        Err(e) => e,
    };
    match via_api(&agent, &ua) {
        Ok(v) => from_release(&v, current),
        Err(e2) => Err(format!("sprawdzanie wersji: {e2} (strona wydań: {e1})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wersje_skladowymi() {
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("0.1.9", "0.1.10"));
        assert!(is_newer("v0.2.0", "0.1.99"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1", "0.1.0"));
        assert!(is_newer("0.1.0.1", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert!(!is_newer("0.2.0-rc1", "0.1.0"));
        assert!(!is_newer("", "0.1.0"));
    }

    /// Prawdziwe api.github.com (sieć): `cargo test github_naprawde -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn github_naprawde() {
        let r = check().unwrap();
        println!("{r}");
        assert!(r["latest"].as_str().is_some_and(|v| parts(v).is_some()));
        assert!(r["url"].as_str().unwrap().starts_with("https://github.com/sq8bwm/log4wave/releases/"));
    }

    #[test]
    fn przekierowanie() {
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1").as_deref(), Some("v0.1.1"));
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases/tag/0.2.0").as_deref(), Some("0.2.0"));
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases"), None);   // brak wydań
        assert_eq!(tag_from_location("https://github.com/inny/log4wave/releases/tag/v9.9.9"), None);
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases/tag/nightly"), None);
    }

    #[test]
    fn odpowiedz_githuba() {
        let r = from_release(&serde_json::json!({"tag_name": "v0.1.1", "html_url": "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1"}), "0.1.0").unwrap();
        assert_eq!(r["latest"], "0.1.1");
        assert_eq!(r["newer"], true);
        assert_eq!(r["url"], "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1");
        let r = from_release(&serde_json::json!({"tag_name": "v0.1.0", "html_url": "javascript:alert(1)"}), "0.1.0").unwrap();
        assert_eq!(r["newer"], false);
        assert_eq!(r["url"], "https://github.com/sq8bwm/log4wave/releases/latest");
        assert!(from_release(&serde_json::json!({"message": "Not Found"}), "0.1.0").is_err());
    }
}
