//! Wielkość, położenie i maksymalizacja okna między uruchomieniami (30.11.2026, Marek: „zapamiętanie wielkości okna”).
//!
//! Plik `okno.json` obok bazy, zapis przy zamykaniu okna, odczyt na starcie (setup). Bez wtyczki tauri-plugin-window-state:
//! jej zależność budowania (tauri-plugin ≥ 2.4 → najnowsze) podbija przy dodaniu całe Tauri (wry 0.58, webkit2gtk 3).
//! Położenie wraca tylko wtedy, gdy okno zachodzi na któryś z obecnych monitorów — po odpięciu monitora (stacja dokująca)
//! okno nie ląduje poza ekranem, tylko tam, gdzie postawi je system. Zmaksymalizowane: zapamiętana zostaje poprzednia
//! wielkość zwykłego okna (po odmaksymalizowaniu wraca do niej). Wartości w pikselach fizycznych (jak podaje system).
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "okno.json";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub max: bool,
}

pub fn path(db_path: &Path) -> PathBuf {
    db_path.with_file_name(FILE)
}

fn read(file: &Path) -> Option<State> {
    serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
}

/// Czy okno (x, y, w, h) pokazuje na monitorze (mx, my, mw, mh) dość, żeby je złapać: co najmniej 120 × 40 px
/// wspólnej części, i to od górnej krawędzi okna (pasek tytułu) — samo dolne 40 px nad ekranem się nie liczy.
pub fn visible_on(s: &State, mx: i32, my: i32, mw: u32, mh: u32) -> bool {
    let (l, r) = (s.x.max(mx), (s.x + s.w as i32).min(mx + mw as i32));
    let top_in = s.y >= my && s.y + 40 <= my + mh as i32;
    r - l >= 120 && top_in
}

pub fn restore(win: &tauri::Window, file: &Path) {
    let Some(s) = read(file) else { return };
    if s.w < 400 || s.h < 300 {
        return;
    }
    let _ = win.set_size(tauri::PhysicalSize::new(s.w, s.h));
    let monitors = win.available_monitors().unwrap_or_default();
    if monitors.iter().any(|m| visible_on(&s, m.position().x, m.position().y, m.size().width, m.size().height)) {
        let _ = win.set_position(tauri::PhysicalPosition::new(s.x, s.y));
    } else {
        eprintln!("okno: zapisane położenie ({}, {}) poza obecnymi monitorami — położenie systemowe", s.x, s.y);
    }
    if s.max {
        let _ = win.maximize();
    }
}

pub fn save(win: &tauri::Window, file: &Path) {
    // zminimalizowane — system podaje położenie umowne (np. -32000 na Windows): zostaje poprzedni zapis
    if win.is_minimized().unwrap_or(false) {
        return;
    }
    let max = win.is_maximized().unwrap_or(false);
    let s = match (max, read(file)) {
        (true, Some(prev)) => State { max: true, ..prev },
        _ => {
            let (Ok(p), Ok(sz)) = (win.outer_position(), win.inner_size()) else { return };
            State { x: p.x, y: p.y, w: sz.width, h: sz.height, max }
        }
    };
    if let Ok(text) = serde_json::to_string(&s) {
        if let Err(e) = std::fs::write(file, text) {
            eprintln!("okno: zapis {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn na_ekranie_czy_poza() {
        let s = |x, y| State { x, y, w: 1500, h: 900, max: false };
        // monitor 1920×1080 w (0,0)
        assert!(visible_on(&s(100, 100), 0, 0, 1920, 1080));
        assert!(visible_on(&s(1700, 100), 0, 0, 1920, 1080), "prawie za prawą krawędzią, ale 220 px widać");
        assert!(!visible_on(&s(1850, 100), 0, 0, 1920, 1080), "widać tylko 70 px — za mało");
        assert!(!visible_on(&s(2000, 100), 0, 0, 1920, 1080), "na odpiętym drugim monitorze");
        assert!(!visible_on(&s(100, -500), 0, 0, 1920, 1080), "pasek tytułu nad ekranem");
        assert!(!visible_on(&s(100, 1060), 0, 0, 1920, 1080), "pasek tytułu pod ekranem");
        // drugi monitor po prawej (1920,0) — okno na nim
        assert!(visible_on(&s(2000, 100), 1920, 0, 2560, 1440));
    }

    #[test]
    fn zapis_odczyt() {
        let dir = std::env::temp_dir().join(format!("okno-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(FILE);
        let s = State { x: -10, y: 20, w: 1600, h: 1000, max: true };
        std::fs::write(&f, serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(read(&f), Some(s));
        std::fs::write(&f, "{zepsuty").unwrap();
        assert_eq!(read(&f), None, "uszkodzony plik — bez odtwarzania, nie błąd");
        std::fs::remove_file(&f).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
