//! Window size, position and maximised state between runs.
//!
//! File `window.json` next to the database (formerly `okno.json` — renamed at startup, db::migrate_names), written when
//! the window closes, read at startup (setup). No tauri-plugin-window-state: its build dependency (tauri-plugin ≥ 2.4 →
//! latest) would bump all of Tauri when added (wry 0.58, webkit2gtk 3). The position is restored only when the window
//! overlaps one of the current monitors — after a monitor is unplugged (docking station) the window does not land
//! off-screen but where the system puts it. Maximised: the previous normal size is kept (un-maximising returns to it).
//! Values in physical pixels (as the system reports).
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const FILE: &str = "window.json";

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

/// Whether the window (x, y, w, h) shows enough on monitor (mx, my, mw, mh) to grab it: at least 120 × 40 px in common,
/// starting from the window's top edge (title bar) — only the bottom 40 px above the screen does not count.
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
        eprintln!("window: saved position ({}, {}) outside current monitors — system position", s.x, s.y);
    }
    if s.max {
        let _ = win.maximize();
    }
}

pub fn save(win: &tauri::Window, file: &Path) {
    // minimised — the system reports a dummy position (e.g. -32000 on Windows): keep the previous record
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
            eprintln!("window: writing {}: {e}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_screen_or_off() {
        let s = |x, y| State { x, y, w: 1500, h: 900, max: false };
        // monitor 1920×1080 at (0,0)
        assert!(visible_on(&s(100, 100), 0, 0, 1920, 1080));
        assert!(visible_on(&s(1700, 100), 0, 0, 1920, 1080), "almost past the right edge, but 220 px visible");
        assert!(!visible_on(&s(1850, 100), 0, 0, 1920, 1080), "only 70 px visible — too little");
        assert!(!visible_on(&s(2000, 100), 0, 0, 1920, 1080), "on an unplugged second monitor");
        assert!(!visible_on(&s(100, -500), 0, 0, 1920, 1080), "title bar above the screen");
        assert!(!visible_on(&s(100, 1060), 0, 0, 1920, 1080), "title bar below the screen");
        // second monitor on the right (1920,0) — window on it
        assert!(visible_on(&s(2000, 100), 1920, 0, 2560, 1440));
    }

    #[test]
    fn write_read() {
        let dir = std::env::temp_dir().join(format!("okno-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join(FILE);
        let s = State { x: -10, y: 20, w: 1600, h: 1000, max: true };
        std::fs::write(&f, serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(read(&f), Some(s));
        std::fs::write(&f, "{zepsuty").unwrap();
        assert_eq!(read(&f), None, "damaged file — no restore, not an error");
        std::fs::remove_file(&f).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }
}
