"use strict";
// Window settings (localStorage): the keys were renamed from "makieta-…" (the mock-up's working name, Polish suffixes)
// to "log4wave-…". Loaded as the very first script in <head> — the skin, fonts and layout are read there before the
// first paint, i18n.js reads the language later. One-time and idempotent: an old key is copied only when the new one
// is absent (then the old one is removed); an old key whose new one already exists is left untouched. Built-in skin
// identifiers (stored in log4wave-skin) changed from Polish names to "dark" / "contrast" / "light"; a user's own skin
// with such a name stays as it is. The marker log4wave-migrated = "1" means done; the result goes to the program log.
const SETTINGS_RENAMED = [
  ["makieta-aktualizacje", "log4wave-updates"], ["makieta-cat", "log4wave-cat"], ["makieta-czas", "log4wave-datetime"],
  ["makieta-czcionki", "log4wave-fonts"], ["makieta-dxc", "log4wave-dxc"], ["makieta-emisje", "log4wave-modes"],
  ["makieta-jezyk", "log4wave-lang"], ["makieta-kolumny", "log4wave-columns"], ["makieta-kolumny-uklad", "log4wave-columns-layout"],
  ["makieta-mapa", "log4wave-map"], ["makieta-mapa-warstwy", "log4wave-map-layers"], ["makieta-operator", "log4wave-operator"],
  ["makieta-panel", "log4wave-panel"], ["makieta-panel-mapa", "log4wave-panel-map"], ["makieta-pasma", "log4wave-bands"],
  ["makieta-pokretlo", "log4wave-knob"], ["makieta-pola-szukania", "log4wave-search-fields"], ["makieta-raporty", "log4wave-rst"],
  ["makieta-sig-kolejnosc", "log4wave-sig-order"], ["makieta-skala", "log4wave-zoom"], ["makieta-skorka", "log4wave-skin"],
  ["makieta-skorki", "log4wave-skins"], ["makieta-udp-in", "log4wave-udp-in"], ["makieta-udp-out", "log4wave-udp-out"],
  ["makieta-uklad", "log4wave-layout"], ["makieta-wl-pobieranie", "log4wave-wl-pull"], ["makieta-wszystkie-znaki", "log4wave-all-calls"],
  ["makieta-znaki-operatorow", "log4wave-operator-calls"], ["makieta-zrodla", "log4wave-lookup-sources"],
  ["makieta-zrodla-kiedy", "log4wave-lookup-when"], ["makieta-zrodla-opcje", "log4wave-lookup-options"],
  ["makieta-zrodla-pola", "log4wave-lookup-fields"],
];
const SKINS_RENAMED = { "Ciemna": "dark", "Kontrast (jak QLog)": "contrast", "Jasna": "light" };
(function migrateSettings() {
  const DONE = "log4wave-migrated";
  try {
    const ls = localStorage;
    if (ls.getItem(DONE) === "1") return;
    let moved = 0;
    const kept = [];
    for (const [o, n] of SETTINGS_RENAMED) {
      const v = ls.getItem(o);
      if (v === null) continue;
      if (ls.getItem(n) === null) { ls.setItem(n, v); if (ls.getItem(n) === v) { ls.removeItem(o); moved++; } }
      else kept.push(o);
    }
    let skin = "";
    const name = ls.getItem("log4wave-skin");
    if (name !== null && Object.prototype.hasOwnProperty.call(SKINS_RENAMED, name)) {
      let mine = {};
      try { mine = JSON.parse(ls.getItem("log4wave-skins") || "{}") || {}; } catch (e) { /* corrupt — treated as no own skins */ }
      if (!Object.prototype.hasOwnProperty.call(mine, name)) { ls.setItem("log4wave-skin", SKINS_RENAMED[name]); skin = `, skin "${name}" → "${SKINS_RENAMED[name]}"`; }
    }
    ls.setItem(DONE, "1");
    if (moved || kept.length || skin) {
      const msg = `settings migrated: ${moved} keys makieta-… → log4wave-…${kept.length ? `, left (new key already set): ${kept.join(" ")}` : ""}${skin}`;
      console.info(msg);
      try { window.__TAURI__?.core.invoke("js_log", { msg }).catch(() => {}); } catch (e) { /* no backend */ }
    }
  } catch (e) { /* no localStorage — nothing to migrate */ }
})();
