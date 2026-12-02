//! ADIF modes (Mode Enumeration) — the same table as in the window (adif_modes.json, generated from the specification
//! by tools/adif-modes.py). The main mode is needed to match QSOs and detect duplicates the way Wavelog does
//! (callsign, minute, band, main mode).

use std::collections::HashMap;
use std::sync::OnceLock;

struct Table {
    main: HashMap<String, Vec<String>>,   // MODE → submodes
    short: HashMap<String, String>,       // short name (MODE, SUBMODE, old name) → MODE
    old: HashMap<String, (String, String)>, // old "import-only" name → proper pair
}

fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(include_str!("adif_modes.json")).expect("adif_modes.json: bad JSON");
        let mut main = HashMap::new();
        let mut short = HashMap::new();
        let mut old = HashMap::new();
        for m in v["modes"].as_array().expect("adif_modes.json: no modes") {
            let name = m[0].as_str().unwrap_or_default().to_string();
            let subs: Vec<String> = m[1].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            for s in &subs {
                short.insert(s.clone(), name.clone());
            }
            short.insert(name.clone(), name.clone());
            main.insert(name, subs);
        }
        if let Some(io) = v["import_only"].as_object() {
            for (k, pair) in io {
                if let Some(m) = pair[0].as_str() {
                    short.entry(k.clone()).or_insert_with(|| m.to_string());
                    old.insert(k.clone(), (m.to_string(), pair[1].as_str().unwrap_or("").to_string()));
                }
            }
        }
        Table { main, short, old }
    })
}

/// ADIF main mode: MODE from the table; a short or old name (USB, FT4, PSK31, C4FM) → its MODE; empty MODE → from the
/// submode; unknown → unchanged (upper case).
pub fn main_mode(mode: &str, sub: &str) -> String {
    let t = table();
    let m = mode.trim().to_uppercase();
    if t.main.contains_key(&m) {
        return m;
    }
    if let Some(mm) = t.short.get(&m) {
        return mm.clone();
    }
    if m.is_empty() {
        let s = sub.trim().to_uppercase();
        return t.short.get(&s).cloned().unwrap_or(s);
    }
    m
}

/// ADIF-compliant MODE/SUBMODE pair: a submode stored as MODE (QLog: MODE=FT2) → (MFSK, FT2); an old name (PSK31) →
/// the proper pair; compliant or unknown — unchanged (upper case). This is how Wavelog stores it.
pub fn adif_pair(mode: &str, sub: &str) -> (String, String) {
    let t = table();
    let (m, s) = (mode.trim().to_uppercase(), sub.trim().to_uppercase());
    if t.main.contains_key(&m) || !s.is_empty() {
        return (m, s);
    }
    if let Some(p) = t.old.get(&m) {
        return p.clone();
    }
    match t.short.get(&m) {
        Some(mm) => (mm.clone(), m),
        None => (m, s),
    }
}

/// Whether the pair is ADIF-compliant (MODE from the table, SUBMODE empty or one of its submodes).
#[allow(dead_code)]
pub fn valid(mode: &str, sub: &str) -> bool {
    table().main.get(mode).is_some_and(|subs| sub.is_empty() || subs.iter().any(|s| s == sub))
}

// ---------------------------------------------------------------- ASCII version of text fields

/// Accented Latin letters, Polish letters, Cyrillic (transliterated as in QLog: „Владимир” → „Vladimir”) and
/// typography. Pairs: character, replacement.
const TRANSLIT: &[(&str, &str)] = &[
    ("À", "A"), ("Á", "A"), ("Â", "A"), ("Ã", "A"), ("Ä", "A"), ("Å", "A"), ("Æ", "AE"), ("Ç", "C"), ("È", "E"), ("É", "E"),
    ("Ê", "E"), ("Ë", "E"), ("Ì", "I"), ("Í", "I"), ("Î", "I"), ("Ï", "I"), ("Ð", "D"), ("Ñ", "N"), ("Ò", "O"), ("Ó", "O"),
    ("Ô", "O"), ("Õ", "O"), ("Ö", "O"), ("Ø", "O"), ("Ù", "U"), ("Ú", "U"), ("Û", "U"), ("Ü", "U"), ("Ý", "Y"), ("Þ", "TH"),
    ("ß", "ss"), ("à", "a"), ("á", "a"), ("â", "a"), ("ã", "a"), ("ä", "a"), ("å", "a"), ("æ", "ae"), ("ç", "c"), ("è", "e"),
    ("é", "e"), ("ê", "e"), ("ë", "e"), ("ì", "i"), ("í", "i"), ("î", "i"), ("ï", "i"), ("ð", "d"), ("ñ", "n"), ("ò", "o"),
    ("ó", "o"), ("ô", "o"), ("õ", "o"), ("ö", "o"), ("ø", "o"), ("ù", "u"), ("ú", "u"), ("û", "u"), ("ü", "u"), ("ý", "y"),
    ("þ", "th"), ("ÿ", "y"),
    ("Ā", "A"), ("ā", "a"), ("Ă", "A"), ("ă", "a"), ("Ą", "A"), ("ą", "a"), ("Ć", "C"), ("ć", "c"), ("Ĉ", "C"), ("ĉ", "c"),
    ("Ċ", "C"), ("ċ", "c"), ("Č", "C"), ("č", "c"), ("Ď", "D"), ("ď", "d"), ("Đ", "D"), ("đ", "d"), ("Ē", "E"), ("ē", "e"),
    ("Ĕ", "E"), ("ĕ", "e"), ("Ė", "E"), ("ė", "e"), ("Ę", "E"), ("ę", "e"), ("Ě", "E"), ("ě", "e"), ("Ĝ", "G"), ("ĝ", "g"),
    ("Ğ", "G"), ("ğ", "g"), ("Ġ", "G"), ("ġ", "g"), ("Ģ", "G"), ("ģ", "g"), ("Ĥ", "H"), ("ĥ", "h"), ("Ħ", "H"), ("ħ", "h"),
    ("Ĩ", "I"), ("ĩ", "i"), ("Ī", "I"), ("ī", "i"), ("Ĭ", "I"), ("ĭ", "i"), ("Į", "I"), ("į", "i"), ("İ", "I"), ("ı", "i"),
    ("Ĳ", "IJ"), ("ĳ", "ij"), ("Ĵ", "J"), ("ĵ", "j"), ("Ķ", "K"), ("ķ", "k"), ("ĸ", "k"), ("Ĺ", "L"), ("ĺ", "l"), ("Ļ", "L"),
    ("ļ", "l"), ("Ľ", "L"), ("ľ", "l"), ("Ŀ", "L"), ("ŀ", "l"), ("Ł", "L"), ("ł", "l"), ("Ń", "N"), ("ń", "n"), ("Ņ", "N"),
    ("ņ", "n"), ("Ň", "N"), ("ň", "n"), ("ŉ", "n"), ("Ŋ", "N"), ("ŋ", "n"), ("Ō", "O"), ("ō", "o"), ("Ŏ", "O"), ("ŏ", "o"),
    ("Ő", "O"), ("ő", "o"), ("Œ", "OE"), ("œ", "oe"), ("Ŕ", "R"), ("ŕ", "r"), ("Ŗ", "R"), ("ŗ", "r"), ("Ř", "R"), ("ř", "r"),
    ("Ś", "S"), ("ś", "s"), ("Ŝ", "S"), ("ŝ", "s"), ("Ş", "S"), ("ş", "s"), ("Š", "S"), ("š", "s"), ("Ţ", "T"), ("ţ", "t"),
    ("Ť", "T"), ("ť", "t"), ("Ŧ", "T"), ("ŧ", "t"), ("Ũ", "U"), ("ũ", "u"), ("Ū", "U"), ("ū", "u"), ("Ŭ", "U"), ("ŭ", "u"),
    ("Ů", "U"), ("ů", "u"), ("Ű", "U"), ("ű", "u"), ("Ų", "U"), ("ų", "u"), ("Ŵ", "W"), ("ŵ", "w"), ("Ŷ", "Y"), ("ŷ", "y"),
    ("Ÿ", "Y"), ("Ź", "Z"), ("ź", "z"), ("Ż", "Z"), ("ż", "z"), ("Ž", "Z"), ("ž", "z"), ("ſ", "s"), ("Ș", "S"), ("ș", "s"),
    ("Ț", "T"), ("ț", "t"),
    // Cyrillic (Russian, Ukrainian, Belarusian, Bulgarian)
    ("А", "A"), ("Б", "B"), ("В", "V"), ("Г", "G"), ("Д", "D"), ("Е", "E"), ("Ё", "E"), ("Ж", "Zh"), ("З", "Z"), ("И", "I"),
    ("Й", "Y"), ("К", "K"), ("Л", "L"), ("М", "M"), ("Н", "N"), ("О", "O"), ("П", "P"), ("Р", "R"), ("С", "S"), ("Т", "T"),
    ("У", "U"), ("Ф", "F"), ("Х", "Kh"), ("Ц", "Ts"), ("Ч", "Ch"), ("Ш", "Sh"), ("Щ", "Shch"), ("Ъ", ""), ("Ы", "Y"), ("Ь", ""),
    ("Э", "E"), ("Ю", "Yu"), ("Я", "Ya"), ("Є", "Ye"), ("І", "I"), ("Ї", "Yi"), ("Ґ", "G"), ("Ў", "U"),
    ("а", "a"), ("б", "b"), ("в", "v"), ("г", "g"), ("д", "d"), ("е", "e"), ("ё", "e"), ("ж", "zh"), ("з", "z"), ("и", "i"),
    ("й", "y"), ("к", "k"), ("л", "l"), ("м", "m"), ("н", "n"), ("о", "o"), ("п", "p"), ("р", "r"), ("с", "s"), ("т", "t"),
    ("у", "u"), ("ф", "f"), ("х", "kh"), ("ц", "ts"), ("ч", "ch"), ("ш", "sh"), ("щ", "shch"), ("ъ", ""), ("ы", "y"), ("ь", ""),
    ("э", "e"), ("ю", "yu"), ("я", "ya"), ("є", "ye"), ("і", "i"), ("ї", "yi"), ("ґ", "g"), ("ў", "u"),
    // typography
    ("\u{2018}", "'"), ("\u{2019}", "'"), ("\u{201A}", "'"), ("\u{2032}", "'"), ("\u{00B4}", "'"), ("\u{201C}", "\""),
    ("\u{201D}", "\""), ("\u{201E}", "\""), ("\u{2033}", "\""), ("\u{00AB}", "\""), ("\u{00BB}", "\""), ("\u{2013}", "-"),
    ("\u{2014}", "-"), ("\u{2212}", "-"), ("\u{2010}", "-"), ("\u{2026}", "..."), ("\u{00A0}", " "), ("\u{2009}", " "),
    ("\u{202F}", " "), ("\u{00B7}", "."), ("\u{00B0}", "deg"),
];

/// ASCII version of a text (like the "plain" ADIF field next to `*_INTL`; QLog does the same when uploading). `None`
/// when the text is already ASCII — both versions are then equal. Characters outside the table → "?" (as in QLog).
pub fn to_ascii(s: &str) -> Option<String> {
    if s.is_ascii() {
        return None;
    }
    static MAP: OnceLock<HashMap<char, &'static str>> = OnceLock::new();
    let map = MAP.get_or_init(|| TRANSLIT.iter().map(|(k, v)| (k.chars().next().unwrap(), *v)).collect());
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
        } else if let Some(r) = map.get(&c) {
            out.push_str(r);
        } else {
            out.push('?');
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_version() {
        assert_eq!(to_ascii("Lukasz"), None);
        assert_eq!(to_ascii("Łukasz Żółć, Gołąb").as_deref(), Some("Lukasz Zolc, Golab"));
        assert_eq!(to_ascii("ŚĆŃĘĄ źśćńęąóż").as_deref(), Some("SCNEA zscneaoz"));
        assert_eq!(to_ascii("Владимир").as_deref(), Some("Vladimir"));
        assert_eq!(to_ascii("Jean-Paul D´hondt „Eugene” – x…").as_deref(), Some("Jean-Paul D'hondt \"Eugene\" - x..."));
        assert_eq!(to_ascii("Černá Voda, kulturní dům").as_deref(), Some("Cerna Voda, kulturni dum"));
        assert_eq!(to_ascii("⚓ 王").as_deref(), Some("? ?"));
    }

    #[test]
    fn main_mode_and_pair() {
        for (m, s, want) in [
            ("SSB", "LSB", "SSB"), ("USB", "", "SSB"), ("lsb", "", "SSB"), ("FT4", "", "MFSK"), ("MFSK", "FT4", "MFSK"),
            ("", "FT4", "MFSK"), ("FT8", "", "FT8"), ("PSK31", "", "PSK"), ("C4FM", "", "DIGITALVOICE"), ("DSTAR", "", "DIGITALVOICE"),
            ("VARA HF", "", "DYNAMIC"), ("JT9H FAST", "", "JT9"), ("MFSK128L", "", "MFSK"), ("CW", "PCW", "CW"), ("XYZ", "", "XYZ"),
        ] {
            assert_eq!(main_mode(m, s), want, "{m}/{s}");
        }
        for (m, s, want) in [("FT2", "", ("MFSK", "FT2")), ("FT8", "", ("FT8", "")), ("SSB", "USB", ("SSB", "USB")), ("ft4", "", ("MFSK", "FT4")), ("XYZ", "", ("XYZ", ""))] {
            assert_eq!(adif_pair(m, s), (want.0.to_string(), want.1.to_string()), "{m}/{s}");
        }
    }

    #[test]
    fn adif_compliant_pairs() {
        assert!(valid("SSB", "USB") && valid("FT8", "") && valid("MFSK", "Q65") && valid("DYNAMIC", "VARA FM 9600"));
        assert!(!valid("SSB", "FT4") && !valid("USB", "") && !valid("FT8", "FT4"));
        let t = table();
        assert_eq!(t.main.len(), 49);
        assert_eq!(t.main.values().map(Vec::len).sum::<usize>(), 198);
    }
}
