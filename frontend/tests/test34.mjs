// Default reports by mode and band (5 / 59 / 599 / 595 follow the mode; "5" — repeaters, DIGITALVOICE on VHF/UHF).
// The report in the form follows the mode and band while it holds the default value or is empty; a manually typed one
// stays; after saving a QSO — the default for the current mode; the table in ⚙ → Modes changes the values at once.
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

console.log("modes and bands:");
ok(await rst() === "59/59", `start (USB, 14.074): ${await rst()}`);
await set("CW", 14025000); ok(await rst() === "599/599", `CW: ${await rst()}`);
await set("RTTY"); ok(await rst() === "599/599", `RTTY: ${await rst()}`);
await set("FT8", 14074000); ok(await rst() === "-1/-1", `FT8: ${await rst()}`);
await set("FT4"); ok(await rst() === "+00/+00", `FT4 (MFSK): ${await rst()}`);
await set("MSK144", 50260000); ok(await rst() === "0/0", `MSK144: ${await rst()}`);
await set("SSTV", 14230000); ok(await rst() === "595/595", `SSTV: ${await rst()}`);
await set("DIGITALVOICE", 145500000); ok(await rst() === "5/5", `DIGITALVOICE on 2 m (repeater): ${await rst()}`);
await set("DIGITALVOICE", 14236000); ok(await rst() === "59/59", `DIGITALVOICE on HF: ${await rst()}`);
await set("FM", 145500000); ok(await rst() === "59/59", `FM on 2 m: ${await rst()}`);
await set("OLIVIA", 14072000); ok(await rst() === "59/59", `other modes (OLIVIA) — 59: ${await rst()}`);
await set("LSB", 3700000); ok(await rst() === "59/59", `LSB: ${await rst()}`);

console.log("manually typed report:");
await p.click("#rs", { clickCount: 3 }); await p.type("#rs", "57");
await set("CW", 3530000);
ok(await rst() === "57/599", `typed 57 stays, received follows the mode: ${await rst()}`);
await set("USB", 14200000);
ok(await rst() === "57/59", `still 57, received 59: ${await rst()}`);

console.log("after saving a QSO:");
await set("CW", 7020000);
await p.click("#call"); await p.type("#call", "TE5RST"); await p.keyboard.press("Enter"); await sleep(150);
const saved = await p.evaluate(() => [log[0].callsign, log[0].rs, log[0].rr].join(" "));
ok(saved === "TE5RST 57 599", `saved: ${saved}`);
ok(await rst() === "599/599", `form after save — default for CW: ${await rst()}`);

console.log("\"Wyczyść\" (clear) button next to \"Live\":");
await p.type("#call", "TE5CLR"); await p.type("#name", "Jan"); await p.click("#rs", { clickCount: 3 }); await p.type("#rs", "55");
await p.click("#qclear"); await sleep(100);
ok(await p.evaluate(() => $("call").value === "" && $("name").value === "" && $("rs").value === rstDefault() && document.activeElement.id === "call"),
   `"Wyczyść" — fields empty, default report (${await rst()}), cursor in the callsign`);

// found on Windows: ✕ was inside the "Live" <label> → the screen reader called it "Live", and clicking the "Live" text cleared the form
await p.type("#call", "TE5LIV"); const live0 = await p.$eval("#live", e => e.checked);
await p.evaluate(() => [...document.querySelectorAll('[data-i18n="time.live"]')].find(e => e.closest("#timebox")).click()); await sleep(100);
ok(await p.evaluate(l => $("live").checked === !l && $("call").value === "TE5LIV", live0), "clicking the \"Live\" text toggles the mode, does not clear the form");
await p.evaluate(() => [...document.querySelectorAll('[data-i18n="time.live"]')].find(e => e.closest("#timebox")).click()); await sleep(100);
ok(await p.evaluate(l => $("live").checked === l, live0), "second click — mode back");
ok(await p.evaluate(() => !$("qclear").closest("label") && $("qclear").getAttribute("aria-label") === "Wyczyść formularz" && $("live").labels[0].textContent.trim() === "Live"),
   "✕ outside the \"Live\" label, accessible name: \"Wyczyść formularz\"");
ok(await p.evaluate(() => $("clrfilter").getAttribute("aria-label") === t("log.filter.clear.title")), "filters ✕ — accessible name");
await p.evaluate(() => clearForm()); await sleep(80);

console.log("💾 saving with the button:");
await p.evaluate(() => clearForm()); await sleep(80);
ok(await p.$eval("#qsave", e => e.style.visibility === "hidden"), "no callsign — the save button is not visible (no dead button)");
await p.type("#call", "TE5SAV"); await sleep(80);
ok(await p.$eval("#qsave", e => e.style.visibility === "" && e.getAttribute("aria-label") === "Zapisz łączność"), "callsign typed — 💾 visible, accessible name");
const n0 = await p.evaluate(() => log.length);
await p.click("#qsave"); await sleep(150);
ok(await p.evaluate(n => log.length === n + 1 && log[0].callsign === "TE5SAV" && $("call").value === "" && $("qsave").style.visibility === "hidden" && document.activeElement.id === "call", n0),
   "click 💾 → QSO saved as with Enter, form empty, cursor in the callsign");
await p.screenshot({ path: (process.argv[2] || "/tmp") + "/buttons-save-clear.png", clip: { x: 0, y: 0, width: 800, height: 330 } });

console.log("✕ clearing the log filters:");
ok(await p.$eval("#clrfilter", e => e.hidden), "no filter — no button");
const all0 = await p.evaluate(() => filtered.length);
await p.click("#call"); await p.type("#call", "SP"); await p.type("#search", "a"); await sleep(150);
const f1 = await p.evaluate(() => ({ n: filtered.length, shown: !$("clrfilter").hidden }));
ok(f1.shown && f1.n < all0, `callsign "SP" + search "a" — ${f1.n} of ${all0}, ✕ button visible`);
await p.click("#clrfilter"); await sleep(150);
ok(await p.evaluate(a => $("call").value === "SP" && $("search").value === "" && filtered.length === a && $("clrfilter").hidden && document.activeElement.id === "call", all0),
   "✕ — callsign stays in the form, search empty, whole log, button disappears, cursor in the callsign");
await p.type("#call", "9"); await sleep(150);
ok(await p.evaluate(a => filtered.length < a && !$("clrfilter").hidden, all0), "callsign change (\"SP9\") — the callsign filter is back");
await p.click("#clrfilter"); await p.evaluate(() => clearForm()); await p.type("#call", "SP"); await sleep(150);
ok(await p.evaluate(a => filtered.length < a, all0), "after clearing the form a new callsign filters again");
await p.evaluate(() => clearForm()); await sleep(80);

console.log("settings → Modes:");
await set("FM", 145500000);
await p.evaluate(() => { setSec = "modes"; openSettings(); }); await sleep(150);
const rows = await p.evaluate(() => [...document.querySelectorAll("#setmenu table.rst tr")].slice(1).map(tr => [tr.cells[0].textContent, ...[...tr.querySelectorAll("input")].map(i => i.value)].join(" ")));
ok(rows.includes("FM 59 59") && rows.includes("DIGITALVOICE 59 5") && rows.includes("CW 599 599") && rows.includes("SSTV 595 595") && rows.some(r => r.startsWith("MFSK")) && rows.at(-1) === "pozostałe emisje 59 59",
   `report table: ${JSON.stringify(rows)}`);
await p.$eval('input[data-rst="fm|1"]', e => { e.value = "5"; e.dispatchEvent(new Event("change", { bubbles: true })); }); await sleep(80);
ok(await rst() === "5/5", `FM on VHF changed to 5 — form at once: ${await rst()}`);
ok(await p.evaluate(() => localStorage.getItem("makieta-raporty")) === '{"fm":["59","5"]}', "only changed values stored");
await p.click("#rstreset"); await sleep(100);
ok(await rst() === "59/59" && await p.evaluate(() => localStorage.getItem("makieta-raporty")) === "{}", `"Przywróć domyślne" (restore defaults): ${await rst()}`);
console.log("manual mode — the app's own band and mode lists:");
await p.evaluate(() => { closeSettings(); manual = true; mode = "USB"; setFreqHz(14200000); showRadio(); }); await sleep(100);
await p.click("#mmode"); await sleep(100);
const pop = await p.evaluate(() => { const m = document.getElementById("selpop"); return m && { n: m.querySelectorAll(".opt").length, all: $("mmode").options.length,
  scroll: m.scrollHeight > m.clientHeight + 1, bg: getComputedStyle(m).backgroundColor }; });
ok(pop && pop.n === pop.all && !pop.scroll, `mode: own list ${pop && pop.n} items, scrolling ${pop && pop.scroll}, background ${pop && pop.bg}`);
await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent === "CW").click()); await sleep(100);
ok(await p.evaluate(() => mode === "CW" && !document.getElementById("selpop")) && await rst() === "599/599", `CW picked from the list — mode CW, report ${await rst()}`);
await p.click("#mband"); await sleep(100);
await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent === "40m").click()); await sleep(100);
ok(await p.evaluate(() => bandOf(freq) === "40m"), `band from the own list: ${await p.evaluate(() => bandOf(freq))}`);
console.log("other lists — knob step, edit dialog:");
await p.evaluate(() => { manual = false; showRadio(); });
await p.click("#kstep"); await sleep(100);
ok(await p.evaluate(() => document.getElementById("selpop")?.querySelectorAll(".opt").length === $("kstep").options.length), "knob step — own list");
// the list does not close by itself (it used to close after a few seconds — scrolling another list, rebuilding the callsign bar)
await p.evaluate(() => { const l = document.createElement("div"); l.id = "scrolltest"; l.style.cssText = "position:fixed;left:0;top:0;width:50px;height:50px;overflow:auto";
  l.innerHTML = "<div style='height:500px'></div>"; document.body.appendChild(l); l.scrollTop = 100; l.dispatchEvent(new Event("scroll")); showProfiles(); showRadio(); });
await sleep(150);
ok(await p.evaluate(() => !!document.getElementById("selpop")), "scrolling another list and rebuilding the bars — the list stays open");
await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent === "1 kHz").click()); await sleep(80);
ok(await p.evaluate(() => $("kstep").value === "1000" && !document.getElementById("selpop")), `picked 1 kHz: ${await p.evaluate(() => $("kstep").value)}`);
await p.evaluate(() => [...document.querySelectorAll("#rows tr")][0].dispatchEvent(new MouseEvent("dblclick", { bubbles: true }))); await sleep(200);
const editOpen = await p.evaluate(() => !$("editbg").hidden);
await p.click("#e_mode"); await sleep(100);
const ep = await p.evaluate(() => { const m = document.getElementById("selpop"); const r = m && m.getBoundingClientRect();
  return m && { n: m.querySelectorAll(".opt").length, all: $("e_mode").options.length, z: getComputedStyle(m).zIndex,
    top: document.elementFromPoint(r.left + 5, r.top + 5)?.closest("#selpop") === m }; });
ok(editOpen && ep && ep.n === ep.all && ep.top, `edit dialog — mode: own list above the dialog (${JSON.stringify(ep)})`);
await p.keyboard.press("Escape"); await sleep(100);
ok(await p.evaluate(() => !document.getElementById("selpop") && !$("editbg").hidden), "Esc closes only the list, the edit dialog stays");
await p.keyboard.press("Escape"); await sleep(100);

console.log("search — new fields (My callsign, date, time, band, mode):");
const srch = await p.evaluate(() => {
  const q0 = log[0], n = (fs, s) => { fields = new Set(fs); $("search").value = s; render(); return filtered.length; };
  const o = { st: n(["st"], q0.st), band: n(["band"], q0.band), emis: n(["emis"], q0.submode || q0.mode), date: n(["date"], dispDate(q0)),
    stDef: n(FIELDS_DEFAULT, q0.st), marks: (n(["band"], q0.band), document.querySelectorAll("#rows mark").length) };
  fields = new Set(FIELDS_DEFAULT); $("search").value = ""; render(); showFieldMenu();
  return { ...o, label: $("fieldbtn").textContent, menu: [...$("fieldmenu").querySelectorAll("input[data-f]")].map(i => i.dataset.f).join() };
});
ok(srch.st > 0 && srch.band > 0 && srch.emis > 0 && srch.date > 0 && srch.marks > 0, `hits: ${JSON.stringify(srch)}`);
ok(srch.stDef === 0, "default fields — without \"My callsign\" (otherwise e.g. \"SQ8\" would match almost the whole log)");
ok(srch.label === "Pola ▾" && /st,date,time,band,emis/.test(srch.menu), `menu: ${srch.menu}, button with defaults: ${srch.label}`);
ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);

await b.close();
console.log(fails ? `FAILED: ${fails}` : "all OK");
process.exit(fails ? 1 : 0);
