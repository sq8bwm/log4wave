// i18n: przełączanie pl ↔ en bez przeładowania, domyślny język, brak polskich liter w interfejsie po angielsku
// (po otwarciu pomocy, ustawień, skórek, edycji, zmiany masowej, okien potwierdzeń), komplet kluczy w app.js,
// index.html, pl.js i en.js oraz polska odmiana przez liczbę. Ostatnia linia: „błędy strony: brak”.
import { createRequire } from "module";
import fs from "fs";
import vm from "vm";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const DIR = new globalThis.URL("..", import.meta.url).pathname.replace(/\/$/, "");
const URL = "file://" + DIR + "/index.html";
const errors = [];
const ok = (cond, what) => { console.log(cond ? "  ✓" : "  ✗", what); if (!cond) errors.push(what); };

// ---------- (c) klucze: pliki języków, app.js, index.html ----------
console.log("klucze:");
const ctx = vm.createContext({ window: {} });
for (const l of ["pl", "en"]) vm.runInContext(fs.readFileSync(`${DIR}/i18n/${l}.js`, "utf8"), ctx);
const { pl, en } = ctx.window.I18N;
const plKeys = Object.keys(pl), enKeys = Object.keys(en);
const onlyPl = plKeys.filter(k => !(k in en)), onlyEn = enKeys.filter(k => !(k in pl));
ok(!onlyPl.length && !onlyEn.length, `pl i en mają te same klucze (${plKeys.length}) — tylko pl: ${onlyPl.join(", ") || "—"}; tylko en: ${onlyEn.join(", ") || "—"}`);
const app = fs.readFileSync(`${DIR}/app.js`, "utf8"), html = fs.readFileSync(`${DIR}/index.html`, "utf8");
const groups = new Set(plKeys.filter(k => !k.startsWith("_")).map(k => k.split(".")[0]));
const tCalls = [...app.matchAll(/\bt\(\s*"([^"]+)"/g)].map(m => m[1]);
// klucze trzymane w tabelach (COLS, FIELDS, SKIN_VARS, DT_PRESETS…) — napisy zaczynające się od znanej grupy
const tableKeys = [...app.matchAll(/["'`]([a-z][A-Za-z0-9]*(?:\.[A-Za-z0-9_]+)+)["'`]/g)].map(m => m[1]).filter(k => groups.has(k.split(".")[0]));
const htmlKeys = [...html.matchAll(/data-i18n(?:-html|-title|-placeholder|-aria)?="([^"]+)"/g)].map(m => m[1]);
// klucze w skryptach index.html (ładowacz podmienia teksty paska stanu w aplikacji) — ta sama reguła co tabele app.js
const loaderKeys = [...html.matchAll(/["'`]([a-z][A-Za-z0-9]*(?:\.[A-Za-z0-9_]+)+)["'`]/g)].map(m => m[1]).filter(k => groups.has(k.split(".")[0]) && !/\.js$/.test(k));
const used = new Set([...tCalls, ...tableKeys, ...htmlKeys, ...loaderKeys]);
const missing = [...used].filter(k => !(k in pl) || !(k in en));
ok(tCalls.length > 50 && !missing.length, `t("…") w app.js: ${tCalls.length} wywołań, z tabel ${new Set(tableKeys).size}, z index.html ${htmlKeys.length} — brakujących: ${missing.join(", ") || "0"}`);
ok(!/\bt\(\s*["`][^"`]*["`]\s*\+/.test(app), "żadnego klucza sklejanego w t(\"…\" + …) (nie dałoby się go sprawdzić)");
const unused = plKeys.filter(k => !k.startsWith("_") && !used.has(k));
ok(!unused.length, `każdy klucz z plików języków jest użyty — nieużyte: ${unused.join(", ") || "0"}`);
const forms = v => typeof v === "object" ? Object.values(v) : [v];
const params = v => forms(v).flatMap(s => s.match(/\{\w+\}/g) || []).sort().filter((x, i, a) => a.indexOf(x) === i).join();
const badParams = plKeys.filter(k => k in en && params(pl[k]) !== params(en[k]));
ok(!badParams.length, `te same wstawki {…} w pl i en — różne: ${badParams.join(", ") || "0"}`);
const plurals = plKeys.filter(k => typeof pl[k] === "object" || typeof en[k] === "object");
const badPl = plurals.filter(k => typeof pl[k] === "object" && !["one", "few", "many", "other"].every(c => typeof pl[k][c] === "string"));
const badEn = plurals.filter(k => typeof en[k] === "object" && !["one", "other"].every(c => typeof en[k][c] === "string"));
ok(!badPl.length && !badEn.length, `odmiany (${plurals.length}): pl one/few/many/other, en one/other — złe: ${[...badPl, ...badEn].join(", ") || "0"}`);
const htmlMisuse = [...html.matchAll(/data-i18n(-html)?="([^"]+)"/g)].filter(m => !!m[1] !== m[2].endsWith("_html")).map(m => m[2]);
ok(!htmlMisuse.length, `data-i18n-html tylko z kluczami *_html i odwrotnie — złe: ${htmlMisuse.join(", ") || "0"}`);

// ---------- przeglądarka ----------
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
const warnings = [];
p.on("pageerror", e => errors.push(String(e)));
p.on("console", m => { if (m.type() === "error") errors.push(m.text()); if (m.type() === "warn" || m.type() === "warning") warnings.push(m.text()); });
const sleep = ms => new Promise(r => setTimeout(r, ms));
const texts = () => p.evaluate(() => ({
  lang: LANG, htmlLang: document.documentElement.lang, title: document.title,
  call: document.querySelector('#form [data-i18n="field.call"]').textContent, search: $("search").placeholder,
  count: $("count").textContent, th: document.querySelector('th[data-k="call"]').textContent.trim(), selall: $("selall").textContent,
  info: $("info").textContent.trim(), catwarn: $("catwarn").textContent, fieldbtn: $("fieldbtn").textContent,
}));

// ---------- (a) domyślny język i przełączanie ----------
console.log("język:");
await p.goto(URL); await p.evaluate(() => localStorage.clear()); await p.reload();
const langs = await p.evaluate(() => navigator.languages.join(","));
let x = await texts();
ok(x.lang === (/(^|,)pl\b/.test(langs) ? "pl" : "en"), `bez zapisu: język przeglądarki (${langs}) → ${x.lang}`);
await p.evaluate(() => localStorage.setItem("makieta-jezyk", "xx")); await p.reload();
ok((await texts()).lang === x.lang, "nieznany zapisany język → jak bez zapisu");
await p.evaluate(() => localStorage.setItem("makieta-jezyk", "pl")); await p.reload();
x = await texts();
console.log("  pl:", JSON.stringify(x));
ok(x.lang === "pl" && x.htmlLang === "pl" && x.title === "Log4Wave — makieta" && x.call === "Znak" && x.search === "Szukaj w logu…" &&
   /^\d+ QSO w logu$/.test(x.count) && x.th === "Znak" && x.selall === "Wszystkie" && x.fieldbtn === "Pola ▾" &&
   x.info.startsWith("Wpisz znak — tu pojawi się informacja"), "polski: teksty jak przed tłumaczeniem");
await p.click("#setbtn"); await p.select("#langsel", "en");
x = await texts();
console.log("  en:", JSON.stringify(x));
ok(x.lang === "en" && x.htmlLang === "en" && x.title === "Log4Wave — mock-up" && x.call === "Callsign" && x.search === "Search the log…" &&
   /^\d+ QSOs in the log$/.test(x.count) && x.th === "Callsign" && x.selall === "All" && x.fieldbtn === "Fields ▾" &&
   x.info.startsWith("Enter a callsign"), "przełączenie w ⚙ bez przeładowania: teksty po angielsku");
ok(await p.evaluate(() => !$("setbg").hidden && $("langsel").value === "en" && localStorage.getItem("makieta-jezyk") === "en"),
   "menu ustawień zostaje otwarte, wybór zapamiętany");
await p.reload();
ok((await texts()).lang === "en", "po przeładowaniu dalej angielski");

// ---------- (b) brak polskich liter po angielsku ----------
console.log("polskie litery w interfejsie po angielsku:");
// dane z logu (dane.js) mają polskie imiona i QTH: pomijamy tekst wierszy logu i pola korespondenta w panelu informacji
// (znak, imię/QTH/kraj pod nim, wartości w tabeli); podpowiedzi (title) w wierszach logu są sprawdzane
const findPolish = () => p.evaluate(() => {
  const rx = /[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/, DATA = "#rows, #info h2, #info h2 + .sub, #info td:nth-child(2), script, style";
  const hits = [];
  const w = document.createTreeWalker(document.documentElement, NodeFilter.SHOW_TEXT);
  for (let n; (n = w.nextNode());) if (rx.test(n.nodeValue) && !n.parentElement.closest(DATA)) hits.push(n.nodeValue.trim().slice(0, 90));
  for (const e of document.querySelectorAll("[title], [placeholder]")) for (const a of ["title", "placeholder"]) {
    const v = e.getAttribute(a); if (v && rx.test(v)) hits.push(`${a}="${v.slice(0, 90)}"`);
  }
  if (rx.test(document.title)) hits.push("<title> " + document.title);
  return hits;
});
const scan = async label => {
  const hits = await findPolish();
  console.log(`  ${hits.length ? "✗" : "✓"} ${label}${hits.length ? ": " + hits.join(" | ") : ""}`);
  if (hits.length) errors.push(`${label}: ${hits.length} polskich tekstów`);
};
const esc = () => p.keyboard.press("Escape");
await scan("po starcie");
await p.click("#helpbtn"); await scan("pomoc (F1)"); await esc();
await p.click("#setbtn"); await scan("ustawienia");
for (const sec of await p.$$eval("#setnav button", b => b.map(x => x.dataset.sec).filter(k => k !== "general"))) {
  await p.click(`#setnav button[data-sec="${sec}"]`); await scan("ustawienia: " + sec);
}
await p.click('#setnav button[data-sec="general"]');
await p.select("#dtpreset", "custom"); await scan("ustawienia: własny wzorzec (legenda)");
await p.select("#dtpreset", "system"); await p.click("#call");
await p.click("#skinbtn"); await scan("skórki");
await p.click("#skinsave"); await scan("okno zapisu skórki");
ok(await p.$eval("#uidlg-input", e => e.value) === "Dark (mine)", "nazwa nowej skórki po angielsku: „Dark (mine)”");
await esc(); await p.click("#call");
await p.click("#extrabtn"); await scan("menu dodatkowych znaków");
await p.click("#call"); await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
ok(/^Also logging to: /.test(await p.$eval("#extrabtn", e => e.title)), "podpowiedź przycisku dodatkowych znaków");
await scan("dodatkowy znak włączony");
await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
await p.click("#fieldbtn"); /* domyślnie nie wszystkie (27.11): pierwsze kliknięcie — wszystkie, drugie — żadne */ await p.click('#fieldmenu input[data-f="__all"]'); await p.click('#fieldmenu input[data-f="__all"]'); await scan("menu pól wyszukiwania (żadne)");
await p.click('#fieldmenu input[data-f="__all"]'); await p.click("#call");
await p.click("#catdot"); await scan("CAT rozłączony (ostrzeżenie, tryb ręczny)");
ok(await p.$eval("#catmode", e => e.textContent) === "Manual", "przycisk trybu: „Manual”");
await p.click("#catdot");
const call = await p.evaluate(() => QSOS.find(q => /\d/.test(q.callsign) && !q.callsign.includes("/")).callsign);
const setCall = v => p.$eval("#call", (e, v) => { e.value = v; e.dispatchEvent(new Event("input")); }, v);
await setCall(call); await scan(`panel informacji: ${call}`);
ok((await p.$$eval("#info td:first-child", t => t.map(x => x.textContent))).slice(0, 3).join() === "QSOs,Last,Bands", "etykiety panelu informacji");
await setCall(call + "/P"); await scan(`wariant znaku ${call}/P`);
ok((await p.$eval("#info .new", e => e.textContent)) === "First QSO with this callsign variant", "pierwsza łączność z wariantem");
await setCall("ZZ9ZZZ"); await scan("nowy korespondent");
await setCall(call.slice(0, 3));
const sim = await p.$eval("#info .sub", e => e.textContent);
ok(/^partial match: \d+ callsigns? \(log below\)$/.test(sim) && /^filter: \d+ of \d+$/.test(await p.$eval("#filterinfo", e => e.textContent)), `dopasowanie fragmentem: „${sim}”`);
await setCall("");
await p.$eval("#ref", e => { e.value = "XXX LLOTA:PL-1 GMA:G-1"; e.dispatchEvent(new Event("input")); });
await scan("błędne referencje w formularzu");
// drugi program do SIG (1.12, wariant b): nie błąd, tylko ostrzeżenie w dymku znacznika — pójdzie do komentarza
ok(/unrecognized format/.test(await p.$eval("#reftags", e => e.textContent)) && await p.evaluate(() => [...document.querySelectorAll("#reftags .tag.warn")].some(g => /single SIG \/ SIG_INFO pair/.test(g.title))), "opis błędów referencji");
await p.$eval("#ref", e => { e.value = ""; e.dispatchEvent(new Event("input")); });
// zaznaczenie wszystkich → zmiana masowa → usuwanie
await p.evaluate(() => document.activeElement.blur());
await p.keyboard.down("Control"); await p.keyboard.press("a"); await p.keyboard.up("Control");
await scan("zaznaczone wszystkie (pasek zaznaczenia)");
await p.keyboard.press("F2"); await scan("zmiana masowa");
await p.select("#b_field", "refs"); await p.$eval("#b_val", e => { e.value = "XX"; e.dispatchEvent(new Event("input")); });
await scan("zmiana masowa: błędne referencje");
await p.$eval("#b_val", e => { e.value = "SP-0001"; e.dispatchEvent(new Event("input")); }); await p.click('input[name="b_mode"][value="append"]');
const prev = await p.$eval("#b_preview", e => e.textContent);
ok(/^\d+ entries will change: References ← appended “SP-0001”/.test(prev), `podgląd zmiany masowej: „${prev.slice(0, 70)}…”`);
await scan("zmiana masowa: dopisanie");
await esc();
await p.evaluate(() => document.activeElement.blur()); await p.keyboard.press("Delete");
await scan("potwierdzenie usunięcia zaznaczonych");
ok(/^Delete \d+ selected QSOs\?$/.test(await p.$eval("#uidlg h3", e => e.textContent)), "tytuł potwierdzenia po angielsku");
await esc(); await p.evaluate(() => document.activeElement.blur()); await esc();
// edycja wpisu
await p.$eval("#rows tr", tr => tr.dispatchEvent(new MouseEvent("dblclick", { bubbles: true })));
await scan("okno edycji");
await p.$eval("#e_ref", e => { e.value = "XXX"; e.dispatchEvent(new Event("input")); }); await p.click("#e_save");
ok(await p.$eval("#e_note", e => e.textContent) === "fix the references (in red)", "edycja: błędne referencje");
await scan("okno edycji: błędne referencje");
await p.$eval("#e_ref", e => { e.value = ""; e.dispatchEvent(new Event("input")); }); await p.$eval("#e_time", e => e.value = "99:99"); await p.click("#e_save");
ok(/^time does not match the format: /.test(await p.$eval("#e_note", e => e.textContent)), "edycja: zły czas");
await scan("okno edycji: zły czas");
await p.click("#e_del"); await scan("potwierdzenie usunięcia wpisu");
ok(await p.$eval("#uidlg h3", e => e.textContent) === "Delete this QSO?", "tytuł potwierdzenia usunięcia wpisu");
await esc(); await p.click("#e_cancel");
await p.select("#location", "new"); await scan("okno nowej lokalizacji"); await esc();
await p.screenshot({ path: out + "/i18n-en.png" });

// ---------- (d) polska odmiana ----------
console.log("odmiana:");
await p.click("#setbtn"); await p.select("#langsel", "pl"); await p.click("#call");
const ctl = (await findPolish()).length;
ok(ctl > 50, `kontrola skanera: po polsku ten sam skaner znajduje ${ctl} polskich tekstów`);
const forms_ = await p.evaluate(() => [1, 2, 5, 12, 22, 25].map(n => t("qso.delete.selected.title", { n })));
const want = ["Usunąć 1 zaznaczoną łączność?", "Usunąć 2 zaznaczone łączności?", "Usunąć 5 zaznaczonych łączności?",
              "Usunąć 12 zaznaczonych łączności?", "Usunąć 22 zaznaczone łączności?", "Usunąć 25 zaznaczonych łączności?"];
forms_.forEach((f, i) => ok(f === want[i], `pl ${[1, 2, 5, 12, 22, 25][i]}: „${f}”`));
// przykłady raportu synchronizacji z części systemowej (klucz + argumenty, sync.rs: ex) — w języku okna (30.11)
const exs = await p.evaluate(() => { const l = LANG, m = "\x1flinked\x1f„Dom” #5\x1f16", c = "\x1fchanged_here_deleted_remote\x1f2026-11-30 12:00 SP9X 20m SSB [SQ8BWM]";
  setLang("pl"); const pl = [exText(m), exText(c), exText("zwykły")]; setLang("en"); const en = [exText(m), exText(c)]; setLang(l); return { pl, en }; });
ok(exs.pl[0] === "„Dom” #5 → lokalizacja 16" && exs.en[0] === "„Dom” #5 → location 16" && /changed here, but deleted in Wavelog$/.test(exs.en[1])
   && /zmieniona tutaj, a w Wavelogu usunięta$/.test(exs.pl[1]) && exs.pl[2] === "zwykły", `przykłady raportu w języku okna: ${JSON.stringify(exs)}`);
const enForms = await p.evaluate(() => { const l = LANG; setLang("en"); const r = [1, 2].map(n => t("qso.delete.selected.title", { n })); setLang(l); return r; });
ok(enForms.join(" | ") === "Delete 1 selected QSO? | Delete 2 selected QSOs?", `en 1/2: „${enForms.join(" | ")}”`);
// przez interfejs: zaznaczenie 2 i 5 wierszy (Ctrl+klik) i Delete
for (const n of [2, 5]) {
  await p.evaluate(n => { clearSel(); [...$("rows").querySelectorAll("tr")].slice(0, n).forEach(tr => tr.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true, detail: 1 }))); document.activeElement.blur(); }, n);
  await p.keyboard.press("Delete");
  const title = await p.$eval("#uidlg h3", e => e.textContent);
  ok(title === want[n === 2 ? 1 : 2], `okno usuwania ${n} zaznaczonych: „${title}”`);
  await esc();
}
ok(await p.evaluate(() => $("bulkbtn").textContent === "Zmień (5)" && $("bulkbtn").title === "Zmień zaznaczone (5)…"), "przycisk zmiany masowej po polsku (krótko, pełny opis w podpowiedzi)");
const simPl = await p.evaluate(() => [1, 2, 5].map(n => t("info.similar", { n })).join(" | "));
ok(simPl === "pasuje fragmentem: 1 znak (log poniżej) | pasuje fragmentem: 2 znaki (log poniżej) | pasuje fragmentem: 5 znaków (log poniżej)", `dopasowanie fragmentem: „${simPl}”`);

// ---------- zapasowe: brak klucza w języku → en → sam klucz (jedno ostrzeżenie na klucz) ----------
console.log("zapasowe:");
const fb = await p.evaluate(() => { const v = I18N.pl["info.tab.map"]; delete I18N.pl["info.tab.map"]; const r = t("info.tab.map"); I18N.pl["info.tab.map"] = v; return r; });
ok(fb === "Map", `brak w pl → en: „${fb}”`);
const before = warnings.length;
const miss = await p.evaluate(() => [t("nie.ma.takiego"), t("nie.ma.takiego")]);
await sleep(100);
const newWarn = warnings.slice(before);
ok(miss.join() === "nie.ma.takiego,nie.ma.takiego" && newWarn.length === 1 && newWarn[0].includes("nie.ma.takiego"), `brak wszędzie → klucz, ostrzeżeń: ${newWarn.length}`);
const otherWarn = warnings.filter(w => w.startsWith("i18n:") && !w.includes("nie.ma.takiego"));
ok(!otherWarn.length, `brak innych ostrzeżeń i18n w całym teście${otherWarn.length ? ": " + otherWarn.join(" | ") : ""}`);
await p.evaluate(() => localStorage.clear()); await b.close();

// ---------- przeglądarka po polsku: domyślnie polski ----------
const b2 = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox", "--lang=pl-PL", "--accept-lang=pl-PL,pl,en-US,en"] });
const p2 = await b2.newPage(); p2.on("pageerror", e => errors.push(String(e)));
await p2.goto(URL); await p2.evaluate(() => localStorage.clear()); await p2.reload();
const d2 = await p2.evaluate(() => [navigator.languages.join(","), LANG, document.querySelector('#form [data-i18n="field.call"]').textContent]);
ok(d2[1] === "pl" && d2[2] === "Znak", `przeglądarka ${d2[0]}, bez zapisu → ${d2[1]}`);
await p2.evaluate(() => localStorage.clear()); await b2.close();

console.log("błędy strony:", errors.length ? errors : "brak");
