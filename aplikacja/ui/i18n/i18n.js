"use strict";
// Rdzeń tłumaczeń interfejsu. Pliki języków (i18n/pl.js, i18n/en.js, …) wczytują się wcześniej i dopisują się
// do window.I18N; ten plik wybiera język i nakłada teksty statyczne, zanim app.js zbuduje resztę interfejsu.
// Język: zapisany w ustawieniach (localStorage „makieta-jezyk”) → pierwszy z języków przeglądarki
// (navigator.languages, liczy się część przed „-”), dla którego jest plik → angielski.
window.I18N ||= {};
let LANG = (() => {
  const has = l => !!l && Object.prototype.hasOwnProperty.call(window.I18N, l);
  let saved = null; try { saved = localStorage.getItem("makieta-jezyk"); } catch (e) { /* bez localStorage */ }
  if (has(saved)) return saved;
  for (const x of navigator.languages || [navigator.language]) { const p = String(x).split("-")[0].toLowerCase(); if (has(p)) return p; }
  return has("en") ? "en" : Object.keys(window.I18N)[0];
})();
const i18nRules = {}, i18nWarned = new Set();   // Intl.PluralRules na język (tworzenie kosztowne w WebKicie); zgłoszone braki
// t("klucz", { n: 5, call: "SP8X" }): tekst w bieżącym języku, {nazwa} podmienione; wartość-obiekt = odmiana przez liczbę n.
// Brak klucza: angielski, a na końcu sam klucz (z jednym ostrzeżeniem w konsoli na klucz).
function t(key, params) {
  const L = window.I18N;
  let v = L[LANG] && L[LANG][key], lang = LANG;
  if (v === undefined && L.en) { v = L.en[key]; lang = "en"; }
  if (v === undefined) {
    if (!i18nWarned.has(key)) { i18nWarned.add(key); console.warn("i18n: brak tłumaczenia klucza", key); }
    return key;
  }
  if (typeof v === "object") v = v[(i18nRules[lang] ||= new Intl.PluralRules(lang)).select(params ? params.n : NaN)] ?? v.other;
  return params ? v.replace(/\{(\w+)\}/g, (m, k) => k in params ? params[k] : m) : v;
}
// teksty statyczne z index.html: data-i18n (tekst), data-i18n-html (z <kbd> itp.), data-i18n-title, data-i18n-placeholder,
// data-i18n-aria (aria-label — nazwa dla czytników ekranu przycisków z samą ikoną, np. ✕)
function applyI18n(root = document) {
  if (root === document) document.documentElement.lang = LANG;
  for (const e of root.querySelectorAll("[data-i18n]")) e.textContent = t(e.dataset.i18n);
  for (const e of root.querySelectorAll("[data-i18n-html]")) e.innerHTML = t(e.dataset.i18nHtml);
  for (const e of root.querySelectorAll("[data-i18n-title]")) e.title = t(e.dataset.i18nTitle);
  for (const e of root.querySelectorAll("[data-i18n-placeholder]")) e.placeholder = t(e.dataset.i18nPlaceholder);
  for (const e of root.querySelectorAll("[data-i18n-aria]")) e.setAttribute("aria-label", t(e.dataset.i18nAria));
}
// dostępne języki: [[kod, nazwa własna z pliku]] w kolejności wczytania plików
const i18nLangs = () => Object.keys(window.I18N).map(l => [l, window.I18N[l]._name || l]);
function setLang(l) {   // przełącza i zapamiętuje; resztę interfejsu przebudowuje app.js (relabel)
  if (!Object.prototype.hasOwnProperty.call(window.I18N, l)) return;
  LANG = l;
  try { localStorage.setItem("makieta-jezyk", l); } catch (e) { /* bez localStorage */ }
  applyI18n();
}
applyI18n();
