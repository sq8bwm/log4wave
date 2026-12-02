//! Language of the messages produced by the backend (errors and states shown in the window, notes in reports).
//! English is the main language; Polish when the window runs in Polish. The window reports its language with the
//! `set_ui_lang` command at startup and on every change; until then `LOG4WAVE_LANG` (pl/en), else the system locale.
//!
//! Usage: `tr!("Cannot open {p}", "Nie mogę otworzyć {p}")` — two literals with the same placeholders, formatted like
//! `format!` (captured identifiers, `{x:?}`, extra arguments after both literals); the result is a `String`.
//! Only the chosen language is formatted. Messages written only to log4wave.log stay in English (no `tr!`).

use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering};

const UNSET: u8 = 0;
const EN: u8 = 1;
const PL: u8 = 2;

static LANG: AtomicU8 = AtomicU8::new(UNSET);

thread_local! {
    /// Per-thread override for unit tests (tests run in parallel threads; the global setting would race).
    static FORCED: Cell<u8> = const { Cell::new(UNSET) };
}

fn code(lang: &str) -> u8 {
    if lang.trim().to_ascii_lowercase().starts_with("pl") { PL } else { EN }
}

/// Language of the window ("pl", "en", …); anything other than Polish means English.
pub fn set(lang: &str) {
    LANG.store(code(lang), Ordering::Relaxed);
}

/// Whether messages should be in Polish right now.
pub fn pl() -> bool {
    match FORCED.with(|c| c.get()) {
        UNSET => {}
        f => return f == PL,
    }
    match LANG.load(Ordering::Relaxed) {
        // command line and end-to-end tests: LOG4WAVE_LANG=pl|en wins over the system locale
        UNSET => code(&std::env::var("LOG4WAVE_LANG").unwrap_or_else(|_| crate::db::system_locale())) == PL,
        l => l == PL,
    }
}

/// Unit tests: messages in the given language on the current thread only.
#[cfg(test)]
pub fn force(lang: &str) {
    FORCED.with(|c| c.set(code(lang)));
}

/// `tr!("English {x}", "Polski {x}")` → `String` in the current language (see the module comment).
#[macro_export]
macro_rules! tr {
    ($en:literal, $pl:literal $(,)?) => {
        if $crate::tr::pl() { format!($pl) } else { format!($en) }
    };
    ($en:literal, $pl:literal, $($arg:tt)+) => {
        if $crate::tr::pl() { format!($pl, $($arg)+) } else { format!($en, $($arg)+) }
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn language_choice() {
        super::force("pl");
        let n = 3;
        assert_eq!(tr!("{n} files", "{n} pliki"), "3 pliki");
        assert_eq!(tr!("{} of {}", "{} z {}", 1, 2), "1 z 2");
        super::force("en");
        assert_eq!(tr!("{n} files", "{n} pliki"), "3 files");
        super::force("pl-PL");
        assert!(super::pl());
        super::force("de");
        assert!(!super::pl(), "other languages — English");
    }
}
