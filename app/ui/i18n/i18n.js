"use strict";
// UI translation core. Language files (i18n/pl.js, i18n/en.js, …) load earlier and register themselves
// in window.I18N; this file picks the language and applies static texts before app.js builds the rest of the UI.
// Language: saved in settings (localStorage "log4wave-lang"; old keys are moved by settings-migrate.js) → the first browser language
// (navigator.languages, the part before "-" counts) that has a file → English.
window.I18N ||= {};
let LANG = (() => {
  const has = l => !!l && Object.prototype.hasOwnProperty.call(window.I18N, l);
  let saved = null; try { saved = localStorage.getItem("log4wave-lang"); } catch (e) { /* no localStorage */ }
  if (has(saved)) return saved;
  for (const x of navigator.languages || [navigator.language]) { const p = String(x).split("-")[0].toLowerCase(); if (has(p)) return p; }
  return has("en") ? "en" : Object.keys(window.I18N)[0];
})();
const i18nRules = {}, i18nWarned = new Set();   // Intl.PluralRules per language (costly to create in WebKit); missing keys already reported
// t("key", { n: 5, call: "SP8X" }): text in the current language with {name} substituted; an object value = plural forms by n.
// Missing key: English, and as a last resort the key itself (with one console warning per key).
function t(key, params) {
  const L = window.I18N;
  let v = L[LANG] && L[LANG][key], lang = LANG;
  if (v === undefined && L.en) { v = L.en[key]; lang = "en"; }
  if (v === undefined) {
    if (!i18nWarned.has(key)) { i18nWarned.add(key); console.warn("i18n: missing translation for key", key); }
    return key;
  }
  if (typeof v === "object") v = v[(i18nRules[lang] ||= new Intl.PluralRules(lang)).select(params ? params.n : NaN)] ?? v.other;
  return params ? v.replace(/\{(\w+)\}/g, (m, k) => k in params ? params[k] : m) : v;
}
// static texts from index.html: data-i18n (text), data-i18n-html (with <kbd> etc.), data-i18n-title, data-i18n-placeholder,
// data-i18n-aria (aria-label — screen-reader name for icon-only buttons, e.g. ✕)
function applyI18n(root = document) {
  if (root === document) document.documentElement.lang = LANG;
  for (const e of root.querySelectorAll("[data-i18n]")) e.textContent = t(e.dataset.i18n);
  for (const e of root.querySelectorAll("[data-i18n-html]")) e.innerHTML = t(e.dataset.i18nHtml);
  for (const e of root.querySelectorAll("[data-i18n-title]")) e.title = t(e.dataset.i18nTitle);
  for (const e of root.querySelectorAll("[data-i18n-placeholder]")) e.placeholder = t(e.dataset.i18nPlaceholder);
  for (const e of root.querySelectorAll("[data-i18n-aria]")) e.setAttribute("aria-label", t(e.dataset.i18nAria));
}
// available languages: [[code, native name from the file]] in file load order
const i18nLangs = () => Object.keys(window.I18N).map(l => [l, window.I18N[l]._name || l]);
function setLang(l) {   // switches and remembers; app.js rebuilds the rest of the UI (relabel)
  if (!Object.prototype.hasOwnProperty.call(window.I18N, l)) return;
  LANG = l;
  try { localStorage.setItem("log4wave-lang", l); } catch (e) { /* no localStorage */ }
  applyI18n(); i18nToBackend();
}
// window language → backend (tr.rs): its messages (errors, states) in the same language
function i18nToBackend() { try { window.__TAURI__?.core.invoke("set_ui_lang", { lang: LANG }).catch(() => {}); } catch (e) { /* no backend */ } }
i18nToBackend();
applyI18n();
