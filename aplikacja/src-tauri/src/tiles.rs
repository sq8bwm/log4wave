//! Kafelki OpenStreetMap dla mapy w panelu korespondenta (25.11, Marek: „zróbmy mapę” — OSM, decyzja 19.11).
//! Pobiera je program (nie okno): własny User-Agent i pamięć na dysku obok bazy (`kafelki/z/x/y.png`) — zgodnie z zasadami
//! korzystania z kafelków OSM (https://operations.osmfoundation.org/policies/tiles/): identyfikacja programu, pamięć
//! podręczna, najwyżej 2 pobrania naraz, bez pobierania hurtowego. Świeże 14 dni; starsze odświeżane, a bez sieci —
//! z pamięci, nawet stare. Do okna jako data: URL (jak zdjęcia korespondentów).
//!
//! Adres serwera do testów: zmienna środowiskowa `LOGGER_TILE_URL` (np. `http://127.0.0.1:9/{z}/{x}/{y}.png`).

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

const URL: &str = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
const FRESH: Duration = Duration::from_secs(14 * 24 * 3600);
const MAX_PARALLEL: usize = 2;

static SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn dir(db_path: &Path) -> PathBuf {
    db_path.parent().map(|p| p.join("kafelki")).unwrap_or_else(|| PathBuf::from("kafelki"))
}

fn data_url(b: &[u8]) -> String {
    use base64::Engine;
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b))
}

/// Kafelek z/x/y jako data: URL. Zły numer — błąd; bez sieci i bez kopii — błąd (okno zostawia puste pole).
pub fn tile(db_path: &Path, z: u32, x: u32, y: u32) -> Result<String, String> {
    if z > 19 || (x as u64) >= (1u64 << z) || (y as u64) >= (1u64 << z) {
        return Err(format!("zły kafelek {z}/{x}/{y}"));
    }
    let path = dir(db_path).join(z.to_string()).join(x.to_string()).join(format!("{y}.png"));
    let cached = std::fs::read(&path).ok();
    let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < FRESH);
    if let (Some(b), true) = (&cached, fresh) {
        return Ok(data_url(b));
    }
    // najwyżej MAX_PARALLEL pobrań naraz (zasady OSM)
    {
        let (m, cv) = &SLOTS;
        let mut n = m.lock().unwrap_or_else(|e| e.into_inner());
        while *n >= MAX_PARALLEL {
            n = cv.wait(n).unwrap_or_else(|e| e.into_inner());
        }
        *n += 1;
    }
    let got = fetch(z, x, y);
    {
        let (m, cv) = &SLOTS;
        *m.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        cv.notify_one();
    }
    match got {
        Ok(b) => {
            if let Some(d) = path.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, &b).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
            Ok(data_url(&b))
        }
        // bez sieci — stara kopia lepsza niż nic
        Err(e) => cached.map(|b| data_url(&b)).ok_or(e),
    }
}

fn fetch(z: u32, x: u32, y: u32) -> Result<Vec<u8>, String> {
    let tpl = std::env::var("LOGGER_TILE_URL").unwrap_or_else(|_| URL.to_string());
    let url = tpl.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
    let resp = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("logger-idealny/", env!("CARGO_PKG_VERSION"), " (amateur radio logbook)"))
        .build()
        .get(&url)
        .call()
        .map_err(|e| format!("kafelek {z}/{x}/{y}: {e}"))?;
    if !resp.content_type().starts_with("image/") {
        return Err(format!("kafelek {z}/{x}/{y}: to nie obrazek ({})", resp.content_type()));
    }
    let mut b = Vec::new();
    use std::io::Read;
    resp.into_reader().take(2 * 1024 * 1024).read_to_end(&mut b).map_err(|e| format!("kafelek {z}/{x}/{y}: {e}"))?;
    Ok(b)
}
