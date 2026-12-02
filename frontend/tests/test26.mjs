// i18n: switching pl ↔ en without reload, default language, no Polish letters in the English UI
// (after opening help, settings, skins, edit, bulk change, confirmation dialogs), a complete key set in app.js,
// index.html, pl.js and en.js, and Polish plural forms. Last line: "page errors: none".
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

// ---------- (c) keys: language files, app.js, index.html ----------
console.log("keys:");
const ctx = vm.createContext({ window: {} });
for (const l of ["pl", "en"]) vm.runInContext(fs.readFileSync(`${DIR}/i18n/${l}.js`, "utf8"), ctx);
const { pl, en } = ctx.window.I18N;
const plKeys = Object.keys(pl), enKeys = Object.keys(en);
const onlyPl = plKeys.filter(k => !(k in en)), onlyEn = enKeys.filter(k => !(k in pl));
ok(!onlyPl.length && !onlyEn.length, `pl and en have the same keys (${plKeys.length}) — only pl: ${onlyPl.join(", ") || "—"}; only en: ${onlyEn.join(", ") || "—"}`);
const app = fs.readFileSync(`${DIR}/app.js`, "utf8"), html = fs.readFileSync(`${DIR}/index.html`, "utf8");
const groups = new Set(plKeys.filter(k => !k.startsWith("_")).map(k => k.split(".")[0]));
const tCalls = [...app.matchAll(/\bt\(\s*"([^"]+)"/g)].map(m => m[1]);
// keys kept in tables (COLS, FIELDS, SKIN_VARS, DT_PRESETS…) — strings starting with a known group
const tableKeys = [...app.matchAll(/["'`]([a-z][A-Za-z0-9]*(?:\.[A-Za-z0-9_]+)+)["'`]/g)].map(m => m[1]).filter(k => groups.has(k.split(".")[0]));
const htmlKeys = [...html.matchAll(/data-i18n(?:-html|-title|-placeholder|-aria)?="([^"]+)"/g)].map(m => m[1]);
// keys in index.html scripts (the loader replaces status bar texts in the app) — same rule as the app.js tables
const loaderKeys = [...html.matchAll(/["'`]([a-z][A-Za-z0-9]*(?:\.[A-Za-z0-9_]+)+)["'`]/g)].map(m => m[1]).filter(k => groups.has(k.split(".")[0]) && !/\.js$/.test(k));
const used = new Set([...tCalls, ...tableKeys, ...htmlKeys, ...loaderKeys]);
const missing = [...used].filter(k => !(k in pl) || !(k in en));
ok(tCalls.length > 50 && !missing.length, `t("…") in app.js: ${tCalls.length} calls, from tables ${new Set(tableKeys).size}, from index.html ${htmlKeys.length} — missing: ${missing.join(", ") || "0"}`);
ok(!/\bt\(\s*["`][^"`]*["`]\s*\+/.test(app), "no key concatenated in t(\"…\" + …) (it could not be checked)");
const unused = plKeys.filter(k => !k.startsWith("_") && !used.has(k));
ok(!unused.length, `every key from the language files is used — unused: ${unused.join(", ") || "0"}`);
const forms = v => typeof v === "object" ? Object.values(v) : [v];
const params = v => forms(v).flatMap(s => s.match(/\{\w+\}/g) || []).sort().filter((x, i, a) => a.indexOf(x) === i).join();
const badParams = plKeys.filter(k => k in en && params(pl[k]) !== params(en[k]));
ok(!badParams.length, `the same {…} placeholders in pl and en — different: ${badParams.join(", ") || "0"}`);
const plurals = plKeys.filter(k => typeof pl[k] === "object" || typeof en[k] === "object");
const badPl = plurals.filter(k => typeof pl[k] === "object" && !["one", "few", "many", "other"].every(c => typeof pl[k][c] === "string"));
const badEn = plurals.filter(k => typeof en[k] === "object" && !["one", "other"].every(c => typeof en[k][c] === "string"));
ok(!badPl.length && !badEn.length, `plural forms (${plurals.length}): pl one/few/many/other, en one/other — bad: ${[...badPl, ...badEn].join(", ") || "0"}`);
const htmlMisuse = [...html.matchAll(/data-i18n(-html)?="([^"]+)"/g)].filter(m => !!m[1] !== m[2].endsWith("_html")).map(m => m[2]);
ok(!htmlMisuse.length, `data-i18n-html only with *_html keys and vice versa — bad: ${htmlMisuse.join(", ") || "0"}`);

// ---------- browser ----------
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

// ---------- (a) default language and switching ----------
console.log("language:");
await p.goto(URL); await p.evaluate(() => localStorage.clear()); await p.reload();
const langs = await p.evaluate(() => navigator.languages.join(","));
let x = await texts();
ok(x.lang === (/(^|,)pl\b/.test(langs) ? "pl" : "en"), `nothing stored: browser language (${langs}) → ${x.lang}`);
await p.evaluate(() => localStorage.setItem("log4wave-lang", "xx")); await p.reload();
ok((await texts()).lang === x.lang, "unknown stored language → as if nothing stored");
await p.evaluate(() => localStorage.setItem("log4wave-lang", "pl")); await p.reload();
x = await texts();
console.log("  pl:", JSON.stringify(x));
ok(x.lang === "pl" && x.htmlLang === "pl" && x.title === "Log4Wave — makieta" && x.call === "Znak" && x.search === "Szukaj w logu…" &&
   /^\d+ QSO w logu$/.test(x.count) && x.th === "Znak" && x.selall === "Wszystkie" && x.fieldbtn === "Pola ▾" &&
   x.info.startsWith("Wpisz znak — tu pojawi się informacja"), "Polish: texts as before the translation");
await p.click("#setbtn"); await p.select("#langsel", "en");
x = await texts();
console.log("  en:", JSON.stringify(x));
ok(x.lang === "en" && x.htmlLang === "en" && x.title === "Log4Wave — mock-up" && x.call === "Callsign" && x.search === "Search the log…" &&
   /^\d+ QSOs in the log$/.test(x.count) && x.th === "Callsign" && x.selall === "All" && x.fieldbtn === "Fields ▾" &&
   x.info.startsWith("Enter a callsign"), "switching in ⚙ without reload: texts in English");
ok(await p.evaluate(() => !$("setbg").hidden && $("langsel").value === "en" && localStorage.getItem("log4wave-lang") === "en"),
   "settings menu stays open, choice stored");
await p.reload();
ok((await texts()).lang === "en", "still English after reload");

// ---------- (a2) settings saved under the old keys (makieta-…) move to log4wave-… once ----------
console.log("old settings keys:");
const store = () => p.evaluate(() => Object.fromEntries(Object.keys(localStorage).sort().map(k => [k, localStorage.getItem(k)])));
const mine = JSON.stringify({ Moja: { bg: "#102030", text: "#ffffff" } });
await p.evaluate(m => { localStorage.clear();
  Object.entries({ "makieta-jezyk": "pl", "makieta-skorka": "Jasna", "makieta-skorki": m, "makieta-kolumny": '{"call":123}',
    "makieta-zrodla-pola": '["name"]', "makieta-operator": "SP8X", "makieta-mapa": "old", "log4wave-map": "new" })
    .forEach(([k, v]) => localStorage.setItem(k, v)); }, mine);
await p.reload();
let s1 = await store();
ok(s1["log4wave-lang"] === "pl" && s1["log4wave-skins"] === mine && s1["log4wave-columns"] === '{"call":123}' &&
   s1["log4wave-lookup-fields"] === '["name"]' && s1["log4wave-operator"] === "SP8X" && s1["log4wave-migrated"] === "1",
   `values under the new keys: ${JSON.stringify(s1)}`);
ok(!["makieta-jezyk", "makieta-skorka", "makieta-skorki", "makieta-kolumny", "makieta-zrodla-pola", "makieta-operator"].some(k => k in s1),
   "old keys removed after copying");
ok(s1["log4wave-map"] === "new" && s1["makieta-mapa"] === "old", "new key already set: neither value overwritten nor removed");
ok(s1["log4wave-skin"] === "light" && (await texts()).lang === "pl" &&
   await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim()) === "#eef0f3",
   "built-in skin \"Jasna\" → \"light\", applied; language from the old key");
await p.reload();
ok(JSON.stringify(await store()) === JSON.stringify(s1), "second load changes nothing");
await p.evaluate(() => { localStorage.clear(); localStorage.setItem("makieta-skorka", "Ciemna");
  localStorage.setItem("makieta-skorki", JSON.stringify({ Ciemna: { bg: "#123456", text: "#ffffff" } })); });
await p.reload();
s1 = await store();
ok(s1["log4wave-skin"] === "Ciemna" && JSON.parse(s1["log4wave-skins"]).Ciemna.bg === "#123456" &&
   await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim()) === "#123456",
   "own skin named like an old built-in one: kept and still chosen");
await p.evaluate(() => { localStorage.clear(); localStorage.setItem("log4wave-lang", "en"); }); await p.reload();

// ---------- (b) no Polish letters in English ----------
console.log("Polish letters in the English UI:");
// the log data (data.js) has Polish names and QTHs: skip the text of log rows and the station fields in the info panel
// (callsign, name/QTH/country under it, table values); tooltips (title) in log rows are checked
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
  if (hits.length) errors.push(`${label}: ${hits.length} Polish texts`);
};
const esc = () => p.keyboard.press("Escape");
await scan("after start");
await p.click("#helpbtn"); await scan("help (F1)"); await esc();
await p.click("#setbtn"); await scan("settings");
for (const sec of await p.$$eval("#setnav button", b => b.map(x => x.dataset.sec).filter(k => k !== "general"))) {
  await p.click(`#setnav button[data-sec="${sec}"]`); await scan("settings: " + sec);
}
await p.click('#setnav button[data-sec="general"]');
await p.select("#dtpreset", "custom"); await scan("settings: custom pattern (legend)");
await p.select("#dtpreset", "system"); await p.click("#call");
await p.click("#skinbtn"); await scan("skins");
await p.click("#skinsave"); await scan("save skin dialog");
ok(await p.$eval("#uidlg-input", e => e.value) === "Dark (mine)", "new skin name in English: \"Dark (mine)\"");
await esc(); await p.click("#call");
await p.click("#extrabtn"); await scan("extra callsigns menu");
await p.click("#call"); await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
ok(/^Also logging to: /.test(await p.$eval("#extrabtn", e => e.title)), "extra callsigns button tooltip");
await scan("extra callsign on");
await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
await p.click("#fieldbtn"); /* not all selected by default: first click selects all, second selects none */ await p.click('#fieldmenu input[data-f="__all"]'); await p.click('#fieldmenu input[data-f="__all"]'); await scan("search fields menu (none)");
await p.click('#fieldmenu input[data-f="__all"]'); await p.click("#call");
await p.click("#catdot"); await scan("CAT disconnected (warning, manual mode)");
ok(await p.$eval("#catmode", e => e.textContent) === "Manual", "mode button: \"Manual\"");
await p.click("#catdot");
const call = await p.evaluate(() => QSOS.find(q => /\d/.test(q.callsign) && !q.callsign.includes("/")).callsign);
const setCall = v => p.$eval("#call", (e, v) => { e.value = v; e.dispatchEvent(new Event("input")); }, v);
await setCall(call); await scan(`info panel: ${call}`);
ok((await p.$$eval("#info td:first-child", t => t.map(x => x.textContent))).slice(0, 3).join() === "QSOs,Last,Bands", "info panel labels");
await setCall(call + "/P"); await scan(`callsign variant ${call}/P`);
ok((await p.$eval("#info .new", e => e.textContent)) === "First QSO with this callsign variant", "first QSO with the variant");
await setCall("ZZ9ZZZ"); await scan("new station");
await setCall(call.slice(0, 3));
const sim = await p.$eval("#info .sub", e => e.textContent);
ok(/^partial match: \d+ callsigns? \(log below\)$/.test(sim) && /^filter: \d+ of \d+$/.test(await p.$eval("#filterinfo", e => e.textContent)), `partial match: "${sim}"`);
await setCall("");
await p.$eval("#ref", e => { e.value = "XXX LLOTA:PL-1 GMA:G-1"; e.dispatchEvent(new Event("input")); });
await scan("invalid references in the form");
// a second programme for SIG: not an error, only a warning in the tag tooltip — it goes to the comment
ok(/unrecognized format/.test(await p.$eval("#reftags", e => e.textContent)) && await p.evaluate(() => [...document.querySelectorAll("#reftags .tag.warn")].some(g => /single SIG \/ SIG_INFO pair/.test(g.title))), "reference error description");
await p.$eval("#ref", e => { e.value = ""; e.dispatchEvent(new Event("input")); });
// select all → bulk change → delete
await p.evaluate(() => document.activeElement.blur());
await p.keyboard.down("Control"); await p.keyboard.press("a"); await p.keyboard.up("Control");
await scan("all selected (selection bar)");
await p.keyboard.press("F2"); await scan("bulk change");
await p.select("#b_field", "refs"); await p.$eval("#b_val", e => { e.value = "XX"; e.dispatchEvent(new Event("input")); });
await scan("bulk change: invalid references");
await p.$eval("#b_val", e => { e.value = "SP-0001"; e.dispatchEvent(new Event("input")); }); await p.click('input[name="b_mode"][value="append"]');
const prev = await p.$eval("#b_preview", e => e.textContent);
ok(/^\d+ entries will change: References ← appended “SP-0001”/.test(prev), `bulk change preview: "${prev.slice(0, 70)}…"`);
await scan("bulk change: append");
await esc();
await p.evaluate(() => document.activeElement.blur()); await p.keyboard.press("Delete");
await scan("confirm deleting selected");
ok(/^Delete \d+ selected QSOs\?$/.test(await p.$eval("#uidlg h3", e => e.textContent)), "confirmation title in English");
await esc(); await p.evaluate(() => document.activeElement.blur()); await esc();
// editing an entry
await p.$eval("#rows tr", tr => tr.dispatchEvent(new MouseEvent("dblclick", { bubbles: true })));
await scan("edit dialog");
await p.$eval("#e_ref", e => { e.value = "XXX"; e.dispatchEvent(new Event("input")); }); await p.click("#e_save");
ok(await p.$eval("#e_note", e => e.textContent) === "fix the references (in red)", "edit: invalid references");
await scan("edit dialog: invalid references");
await p.$eval("#e_ref", e => { e.value = ""; e.dispatchEvent(new Event("input")); }); await p.$eval("#e_time", e => e.value = "99:99"); await p.click("#e_save");
ok(/^time does not match the format: /.test(await p.$eval("#e_note", e => e.textContent)), "edit: bad time");
await scan("edit dialog: bad time");
await p.click("#e_del"); await scan("confirm deleting the entry");
ok(await p.$eval("#uidlg h3", e => e.textContent) === "Delete this QSO?", "title of the delete-entry confirmation");
await esc(); await p.click("#e_cancel");
await p.select("#location", "new"); await scan("new location dialog"); await esc();
await p.screenshot({ path: out + "/i18n-en.png" });

// ---------- (d) Polish plural forms ----------
console.log("plurals:");
await p.click("#setbtn"); await p.select("#langsel", "pl"); await p.click("#call");
const ctl = (await findPolish()).length;
ok(ctl > 50, `scanner control: in Polish the same scanner finds ${ctl} Polish texts`);
const forms_ = await p.evaluate(() => [1, 2, 5, 12, 22, 25].map(n => t("qso.delete.selected.title", { n })));
const want = ["Usunąć 1 zaznaczoną łączność?", "Usunąć 2 zaznaczone łączności?", "Usunąć 5 zaznaczonych łączności?",
              "Usunąć 12 zaznaczonych łączności?", "Usunąć 22 zaznaczone łączności?", "Usunąć 25 zaznaczonych łączności?"];
forms_.forEach((f, i) => ok(f === want[i], `pl ${[1, 2, 5, 12, 22, 25][i]}: "${f}"`));
// sync report examples from the backend (key + arguments, sync.rs: ex) — in the window language
const exs = await p.evaluate(() => { const l = LANG, m = "\x1flinked\x1f„Dom” #5\x1f16", c = "\x1fchanged_here_deleted_remote\x1f2026-11-30 12:00 SP9X 20m SSB [SQ8BWM]";
  setLang("pl"); const pl = [exText(m), exText(c), exText("plain")]; setLang("en"); const en = [exText(m), exText(c)]; setLang(l); return { pl, en }; });
ok(exs.pl[0] === "„Dom” #5 → lokalizacja 16" && exs.en[0] === "„Dom” #5 → location 16" && /changed here, but deleted in Wavelog$/.test(exs.en[1])
   && /zmieniona tutaj, a w Wavelogu usunięta$/.test(exs.pl[1]) && exs.pl[2] === "plain", `report examples in the window language: ${JSON.stringify(exs)}`);
const enForms = await p.evaluate(() => { const l = LANG; setLang("en"); const r = [1, 2].map(n => t("qso.delete.selected.title", { n })); setLang(l); return r; });
ok(enForms.join(" | ") === "Delete 1 selected QSO? | Delete 2 selected QSOs?", `en 1/2: "${enForms.join(" | ")}"`);
// through the UI: select 2 and 5 rows (Ctrl+click) and Delete
for (const n of [2, 5]) {
  await p.evaluate(n => { clearSel(); [...$("rows").querySelectorAll("tr")].slice(0, n).forEach(tr => tr.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true, detail: 1 }))); document.activeElement.blur(); }, n);
  await p.keyboard.press("Delete");
  const title = await p.$eval("#uidlg h3", e => e.textContent);
  ok(title === want[n === 2 ? 1 : 2], `delete dialog for ${n} selected: "${title}"`);
  await esc();
}
ok(await p.evaluate(() => $("bulkbtn").textContent === "Zmień (5)" && $("bulkbtn").title === "Zmień zaznaczone (5)…"), "bulk change button in Polish (short, full description in the tooltip)");
const simPl = await p.evaluate(() => [1, 2, 5].map(n => t("info.similar", { n })).join(" | "));
ok(simPl === "pasuje fragmentem: 1 znak (log poniżej) | pasuje fragmentem: 2 znaki (log poniżej) | pasuje fragmentem: 5 znaków (log poniżej)", `partial match: "${simPl}"`);

// ---------- fallback: key missing in the language → en → the key itself (one warning per key) ----------
console.log("fallback:");
const fb = await p.evaluate(() => { const v = I18N.pl["info.tab.map"]; delete I18N.pl["info.tab.map"]; const r = t("info.tab.map"); I18N.pl["info.tab.map"] = v; return r; });
ok(fb === "Map", `missing in pl → en: "${fb}"`);
const before = warnings.length;
const miss = await p.evaluate(() => [t("no.such.key"), t("no.such.key")]);
await sleep(100);
const newWarn = warnings.slice(before);
ok(miss.join() === "no.such.key,no.such.key" && newWarn.length === 1 && newWarn[0].includes("no.such.key"), `missing everywhere → key, warnings: ${newWarn.length}`);
const otherWarn = warnings.filter(w => w.startsWith("i18n:") && !w.includes("no.such.key"));
ok(!otherWarn.length, `no other i18n warnings in the whole test${otherWarn.length ? ": " + otherWarn.join(" | ") : ""}`);
await p.evaluate(() => localStorage.clear()); await b.close();

// ---------- Polish browser: Polish by default ----------
const b2 = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox", "--lang=pl-PL", "--accept-lang=pl-PL,pl,en-US,en"] });
const p2 = await b2.newPage(); p2.on("pageerror", e => errors.push(String(e)));
await p2.goto(URL); await p2.evaluate(() => localStorage.clear()); await p2.reload();
const d2 = await p2.evaluate(() => [navigator.languages.join(","), LANG, document.querySelector('#form [data-i18n="field.call"]').textContent]);
ok(d2[1] === "pl" && d2[2] === "Znak", `browser ${d2[0]}, nothing stored → ${d2[1]}`);
await p2.evaluate(() => localStorage.clear()); await b2.close();

console.log("page errors:", errors.length ? errors : "none");
