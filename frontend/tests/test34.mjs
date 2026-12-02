// Domyślne raporty według emisji i pasma (27.11, Marek: „5 59 599 595 mogłyby się dostosowywać do emisji”; „5” — przemienniki,
// DIGITALVOICE na UKF). Raport w formularzu idzie za emisją i pasmem, dopóki ma wartość domyślną albo jest pusty; wpisany ręcznie
// zostaje; po zapisie łączności — domyślny dla bieżącej emisji; tabela w ⚙ → Emisje zmienia wartości od razu.
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => { localStorage.setItem("makieta-jezyk", "pl"); localStorage.removeItem("makieta-raporty"); });
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(`file://${ROOT}/frontend/index.html`); await sleep(400);
const rst = () => p.evaluate(() => [$("rs").value, $("rr").value].join("/"));
const set = (m, hz) => p.evaluate((m, hz) => { mode = m; if (hz) setFreqHz(hz); showRadio(); }, m, hz);

console.log("emisje i pasma:");
ok(await rst() === "59/59", `start (USB, 14.074): ${await rst()}`);
await set("CW", 14025000); ok(await rst() === "599/599", `CW: ${await rst()}`);
await set("RTTY"); ok(await rst() === "599/599", `RTTY: ${await rst()}`);
await set("FT8", 14074000); ok(await rst() === "-1/-1", `FT8: ${await rst()}`);
await set("FT4"); ok(await rst() === "+00/+00", `FT4 (MFSK): ${await rst()}`);
await set("MSK144", 50260000); ok(await rst() === "0/0", `MSK144: ${await rst()}`);
await set("SSTV", 14230000); ok(await rst() === "595/595", `SSTV: ${await rst()}`);
await set("DIGITALVOICE", 145500000); ok(await rst() === "5/5", `DIGITALVOICE na 2 m (przemiennik): ${await rst()}`);
await set("DIGITALVOICE", 14236000); ok(await rst() === "59/59", `DIGITALVOICE na KF: ${await rst()}`);
await set("FM", 145500000); ok(await rst() === "59/59", `FM na 2 m: ${await rst()}`);
await set("OLIVIA", 14072000); ok(await rst() === "59/59", `pozostałe emisje (OLIVIA) — 59: ${await rst()}`);
await set("LSB", 3700000); ok(await rst() === "59/59", `LSB: ${await rst()}`);

console.log("raport wpisany ręcznie:");
await p.click("#rs", { clickCount: 3 }); await p.type("#rs", "57");
await set("CW", 3530000);
ok(await rst() === "57/599", `wpisany 57 zostaje, odebrany za emisją: ${await rst()}`);
await set("USB", 14200000);
ok(await rst() === "57/59", `dalej 57, odebrany 59: ${await rst()}`);

console.log("po zapisie łączności:");
await set("CW", 7020000);
await p.click("#call"); await p.type("#call", "TE5RST"); await p.keyboard.press("Enter"); await sleep(150);
const saved = await p.evaluate(() => [log[0].callsign, log[0].rs, log[0].rr].join(" "));
ok(saved === "TE5RST 57 599", `zapisana: ${saved}`);
ok(await rst() === "599/599", `formularz po zapisie — domyślny dla CW: ${await rst()}`);

console.log("przycisk „Wyczyść” obok „Live”:");
await p.type("#call", "TE5CLR"); await p.type("#name", "Jan"); await p.click("#rs", { clickCount: 3 }); await p.type("#rs", "55");
await p.click("#qclear"); await sleep(100);
ok(await p.evaluate(() => $("call").value === "" && $("name").value === "" && $("rs").value === rstDefault() && document.activeElement.id === "call"),
   `„Wyczyść” — pola puste, raport domyślny (${await rst()}), kursor w znaku`);

// próba na Windows 29.11: ✕ był wewnątrz <label> „Live” → czytnik ekranu nazywał go „Live”, a klik w napis „Live” czyścił formularz
await p.type("#call", "TE5LIV"); const live0 = await p.$eval("#live", e => e.checked);
await p.evaluate(() => [...document.querySelectorAll('[data-i18n="time.live"]')].find(e => e.closest("#timebox")).click()); await sleep(100);
ok(await p.evaluate(l => $("live").checked === !l && $("call").value === "TE5LIV", live0), "klik w napis „Live” przełącza tryb, formularza nie czyści");
await p.evaluate(() => [...document.querySelectorAll('[data-i18n="time.live"]')].find(e => e.closest("#timebox")).click()); await sleep(100);
ok(await p.evaluate(l => $("live").checked === l, live0), "drugi klik — tryb z powrotem");
ok(await p.evaluate(() => !$("qclear").closest("label") && $("qclear").getAttribute("aria-label") === "Wyczyść formularz" && $("live").labels[0].textContent.trim() === "Live"),
   "✕ poza etykietą „Live”, nazwa dla czytników: „Wyczyść formularz”");
ok(await p.evaluate(() => $("clrfilter").getAttribute("aria-label") === t("log.filter.clear.title")), "✕ filtrów — nazwa dla czytników");
await p.evaluate(() => clearForm()); await sleep(80);

console.log("💾 zapis przyciskiem (1.12):");
await p.evaluate(() => clearForm()); await sleep(80);
ok(await p.$eval("#qsave", e => e.style.visibility === "hidden"), "bez znaku — przycisku zapisu nie widać (bez martwego przycisku)");
await p.type("#call", "TE5SAV"); await sleep(80);
ok(await p.$eval("#qsave", e => e.style.visibility === "" && e.getAttribute("aria-label") === "Zapisz łączność"), "znak wpisany — 💾 widoczny, nazwa dla czytników");
const n0 = await p.evaluate(() => log.length);
await p.click("#qsave"); await sleep(150);
ok(await p.evaluate(n => log.length === n + 1 && log[0].callsign === "TE5SAV" && $("call").value === "" && $("qsave").style.visibility === "hidden" && document.activeElement.id === "call", n0),
   "klik 💾 → łączność zapisana jak Enterem, formularz pusty, kursor w znaku");
await p.screenshot({ path: (process.argv[2] || "/tmp") + "/przyciski-zapis-czysc.png", clip: { x: 0, y: 0, width: 800, height: 330 } });

console.log("✕ czyszczenie filtrów logu:");
ok(await p.$eval("#clrfilter", e => e.hidden), "bez filtra — przycisku nie ma");
const all0 = await p.evaluate(() => filtered.length);
await p.click("#call"); await p.type("#call", "SP"); await p.type("#search", "a"); await sleep(150);
const f1 = await p.evaluate(() => ({ n: filtered.length, shown: !$("clrfilter").hidden }));
ok(f1.shown && f1.n < all0, `znak „SP” + szukanie „a” — ${f1.n} z ${all0}, przycisk ✕ widoczny`);
await p.click("#clrfilter"); await sleep(150);
ok(await p.evaluate(a => $("call").value === "SP" && $("search").value === "" && filtered.length === a && $("clrfilter").hidden && document.activeElement.id === "call", all0),
   "✕ — znak zostaje w formularzu, szukanie puste, cały log, przycisk znika, kursor w znaku");
await p.type("#call", "9"); await sleep(150);
ok(await p.evaluate(a => filtered.length < a && !$("clrfilter").hidden, all0), "zmiana znaku („SP9”) — filtr po znaku wraca");
await p.click("#clrfilter"); await p.evaluate(() => clearForm()); await p.type("#call", "SP"); await sleep(150);
ok(await p.evaluate(a => filtered.length < a, all0), "po wyczyszczeniu formularza nowy znak znów filtruje");
await p.evaluate(() => clearForm()); await sleep(80);

console.log("ustawienia → Emisje:");
await set("FM", 145500000);
await p.evaluate(() => { setSec = "modes"; openSettings(); }); await sleep(150);
const rows = await p.evaluate(() => [...document.querySelectorAll("#setmenu table.rst tr")].slice(1).map(tr => [tr.cells[0].textContent, ...[...tr.querySelectorAll("input")].map(i => i.value)].join(" ")));
ok(rows.includes("FM 59 59") && rows.includes("DIGITALVOICE 59 5") && rows.includes("CW 599 599") && rows.includes("SSTV 595 595") && rows.some(r => r.startsWith("MFSK")) && rows.at(-1) === "pozostałe emisje 59 59",
   `tabela raportów: ${JSON.stringify(rows)}`);
await p.$eval('input[data-rst="fm|1"]', e => { e.value = "5"; e.dispatchEvent(new Event("change", { bubbles: true })); }); await sleep(80);
ok(await rst() === "5/5", `FM na UKF zmienione na 5 — formularz od razu: ${await rst()}`);
ok(await p.evaluate(() => localStorage.getItem("makieta-raporty")) === '{"fm":["59","5"]}', "zapamiętane tylko zmienione");
await p.click("#rstreset"); await sleep(100);
ok(await rst() === "59/59" && await p.evaluate(() => localStorage.getItem("makieta-raporty")) === "{}", `„Przywróć domyślne”: ${await rst()}`);
console.log("tryb ręczny — listy pasma i emisji okna:");
await p.evaluate(() => { closeSettings(); manual = true; mode = "USB"; setFreqHz(14200000); showRadio(); }); await sleep(100);
await p.click("#mmode"); await sleep(100);
const pop = await p.evaluate(() => { const m = document.getElementById("selpop"); return m && { n: m.querySelectorAll(".opt").length, all: $("mmode").options.length,
  scroll: m.scrollHeight > m.clientHeight + 1, bg: getComputedStyle(m).backgroundColor }; });
ok(pop && pop.n === pop.all && !pop.scroll, `emisja: lista okna ${pop && pop.n} pozycji, przewijanie ${pop && pop.scroll}, tło ${pop && pop.bg}`);
await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent === "CW").click()); await sleep(100);
ok(await p.evaluate(() => mode === "CW" && !document.getElementById("selpop")) && await rst() === "599/599", `wybór CW z listy — emisja CW, raport ${await rst()}`);
await p.click("#mband"); await sleep(100);
await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent === "40m").click()); await sleep(100);
ok(await p.evaluate(() => bandOf(freq) === "40m"), `pasmo z listy okna: ${await p.evaluate(() => bandOf(freq))}`);
console.log("pozostałe listy — krok pokrętła, okno edycji:");
await p.evaluate(() => { manual = false; showRadio(); });
await p.click("#kstep"); await sleep(100);
ok(await p.evaluate(() => document.getElementById("selpop")?.querySelectorAll(".opt").length === $("kstep").options.length), "krok pokrętła — lista okna");
// lista nie zamyka się sama (28.11: zamykała się po paru sekundach — przewinięcie innej listy, przebudowa paska znaków)
await p.evaluate(() => { const l = document.createElement("div"); l.id = "scrolltest"; l.style.cssText = "position:fixed;left:0;top:0;width:50px;height:50px;overflow:auto";
  l.innerHTML = "<div style='height:500px'></div>"; document.body.appendChild(l); l.scrollTop = 100; l.dispatchEvent(new Event("scroll")); showProfiles(); showRadio(); });
await sleep(150);
ok(await p.evaluate(() => !!document.getElementById("selpop")), "przewinięcie innej listy i przebudowa pasków — lista zostaje otwarta");
await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent === "1 kHz").click()); await sleep(80);
ok(await p.evaluate(() => $("kstep").value === "1000" && !document.getElementById("selpop")), `wybór 1 kHz: ${await p.evaluate(() => $("kstep").value)}`);
await p.evaluate(() => [...document.querySelectorAll("#rows tr")][0].dispatchEvent(new MouseEvent("dblclick", { bubbles: true }))); await sleep(200);
const editOpen = await p.evaluate(() => !$("editbg").hidden);
await p.click("#e_mode"); await sleep(100);
const ep = await p.evaluate(() => { const m = document.getElementById("selpop"); const r = m && m.getBoundingClientRect();
  return m && { n: m.querySelectorAll(".opt").length, all: $("e_mode").options.length, z: getComputedStyle(m).zIndex,
    top: document.elementFromPoint(r.left + 5, r.top + 5)?.closest("#selpop") === m }; });
ok(editOpen && ep && ep.n === ep.all && ep.top, `okno edycji — emisja: lista okna nad oknem (${JSON.stringify(ep)})`);
await p.keyboard.press("Escape"); await sleep(100);
ok(await p.evaluate(() => !document.getElementById("selpop") && !$("editbg").hidden), "Esc zamyka samą listę, okno edycji zostaje");
await p.keyboard.press("Escape"); await sleep(100);

console.log("wyszukiwanie — nowe pola (Mój znak, data, czas, pasmo, emisja):");
const srch = await p.evaluate(() => {
  const q0 = log[0], n = (fs, s) => { fields = new Set(fs); $("search").value = s; render(); return filtered.length; };
  const o = { st: n(["st"], q0.st), band: n(["band"], q0.band), emis: n(["emis"], q0.submode || q0.mode), date: n(["date"], dispDate(q0)),
    stDef: n(FIELDS_DEFAULT, q0.st), marks: (n(["band"], q0.band), document.querySelectorAll("#rows mark").length) };
  fields = new Set(FIELDS_DEFAULT); $("search").value = ""; render(); showFieldMenu();
  return { ...o, label: $("fieldbtn").textContent, menu: [...$("fieldmenu").querySelectorAll("input[data-f]")].map(i => i.dataset.f).join() };
});
ok(srch.st > 0 && srch.band > 0 && srch.emis > 0 && srch.date > 0 && srch.marks > 0, `trafienia: ${JSON.stringify(srch)}`);
ok(srch.stDef === 0, "domyślne pola — bez „Mój znak” (inaczej np. „SQ8” pasowałoby do prawie całego logu)");
ok(srch.label === "Pola ▾" && /st,date,time,band,emis/.test(srch.menu), `menu: ${srch.menu}, przycisk przy domyślnych: ${srch.label}`);
ok(errors.length === 0, `błędy strony: ${errors.join(" | ") || "brak"}`);

await b.close();
console.log(fails ? `NIEUDANE: ${fails}` : "wszystko OK");
process.exit(fails ? 1 : 0);
