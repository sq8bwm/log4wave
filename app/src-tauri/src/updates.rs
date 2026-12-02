//! Whether a newer release exists (shown in the status bar; same approach as radiodyplom-bridge, src/updates.js).
//! DELIBERATELY only a notice, no self-update: the program runs while on the air (a restart would break the WSJT-X
//! listener and CAT), the installers are not signed (a downloaded update would hit SmartScreen / Gatekeeper anyway),
//! and deb / rpm / AUR packages are updated by the package manager. It contacts api.github.com, so it can be turned
//! off (window: ⚙ → About). No network is not a problem — the error goes back to the window, which does not show it
//! as a failure.

use std::time::Duration;

pub const REPO: &str = "sq8bwm/log4wave";

/// "v0.1.10" → [0, 1, 10]; anything other than dot-separated numbers → None.
fn parts(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    if v.is_empty() {
        return None;
    }
    v.split('.').map(|x| x.parse().ok()).collect()
}

/// Whether `latest` is newer than `current` — compared BY COMPONENTS, not as text ("0.1.9" < "0.1.10"; as text it is the
/// other way round, which tripped up the bridge's numbering). Garbage on either side → false.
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

/// GitHub's response (`releases/latest` — no drafts or pre-releases) → what the window gets.
pub fn from_release(v: &serde_json::Value, current: &str) -> Result<serde_json::Value, String> {
    let tag = v["tag_name"].as_str().unwrap_or("").trim();
    if parts(tag).is_none() {
        return Err(tr!("release without a version number ({tag:?})", "wydanie bez numeru wersji ({tag:?})"));
    }
    let latest = tag.trim_start_matches(['v', 'V']);
    let url = v["html_url"].as_str().filter(|u| u.starts_with("https://github.com/")).map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases/latest"));
    Ok(serde_json::json!({"latest": latest, "current": current, "newer": is_newer(latest, current), "url": url}))
}

/// Release tag from the address the `…/releases/latest` page redirects to: `…/releases/tag/v0.1.1` → `v0.1.1`.
/// Only our repository and a version-shaped tag — anything else → None.
pub fn tag_from_location(loc: &str) -> Option<String> {
    let tag = loc.trim().strip_prefix(&format!("https://github.com/{REPO}/releases/tag/"))?;
    parts(tag).map(|_| tag.to_string())
}

/// The `github.com/<repo>/releases/latest` page redirects (302) to the latest release — no API limit (api.github.com
/// returned 403 because its 60 requests per hour are shared by all devices behind one home network address).
fn via_redirect(agent: &ureq::Agent, ua: &str) -> Result<String, String> {
    let url = format!("https://github.com/{REPO}/releases/latest");
    let resp = match agent.head(&url).set("User-Agent", ua).call() {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(e) => return Err(e.to_string()),
    };
    let loc = resp.header("location").ok_or_else(|| tr!("{url}: HTTP {} without a redirect", "{url}: HTTP {} bez przekierowania", resp.status()))?;
    tag_from_location(loc).ok_or_else(|| tr!("{url}: redirect to {loc}", "{url}: przekierowanie na {loc}"))
}

/// Fallback: api.github.com (`releases/latest` — no drafts or pre-releases; 60 requests per hour per address).
fn via_api(agent: &ureq::Agent, ua: &str) -> Result<serde_json::Value, String> {
    let resp = agent.get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .set("Accept", "application/vnd.github+json").set("User-Agent", ua).call();
    match resp {
        Ok(r) => r.into_json().map_err(|e| e.to_string()),
        Err(ureq::Error::Status(403 | 429, _)) => Err(tr!("GitHub is temporarily limiting requests from this address (HTTP 403)",
            "GitHub chwilowo ogranicza zapytania z tego adresu (HTTP 403)")),
        Err(e) => Err(e.to_string()),
    }
}

/// Latest release: first the releases page redirect, then the API. Error only when both fail.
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
        Err(e2) => Err(tr!("version check: {e2} (releases page: {e1})", "sprawdzanie wersji: {e2} (strona wydań: {e1})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_by_component() {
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

    /// Real api.github.com (network): `cargo test github_for_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn github_for_real() {
        let r = check().unwrap();
        println!("{r}");
        assert!(r["latest"].as_str().is_some_and(|v| parts(v).is_some()));
        assert!(r["url"].as_str().unwrap().starts_with("https://github.com/sq8bwm/log4wave/releases/"));
    }

    #[test]
    fn redirect() {
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1").as_deref(), Some("v0.1.1"));
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases/tag/0.2.0").as_deref(), Some("0.2.0"));
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases"), None);   // no releases
        assert_eq!(tag_from_location("https://github.com/inny/log4wave/releases/tag/v9.9.9"), None);
        assert_eq!(tag_from_location("https://github.com/sq8bwm/log4wave/releases/tag/nightly"), None);
    }

    #[test]
    fn github_response() {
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
