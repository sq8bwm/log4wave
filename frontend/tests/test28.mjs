// settings dialog (sections, Esc, click outside), used bands and modes in lists, minimum size and an opaque status bar
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("log4wave-lang", "pl"));
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const open = () => p.evaluate(() => !document.getElementById("setbg").hidden);

console.log("settings dialog:");
await p.click("#setbtn");
ok(await open(), "⚙ opens the dialog");
const secs = await p.$$eval("#setnav button", b => b.map(x => x.textContent));
ok(secs.length === 11 && secs.at(-2) === "DX Cluster" && secs.at(-1) === "O programie", "sections: " + secs.join(" | "));
await p.keyboard.press("Escape"); await sleep(100);
ok(!(await open()) && await p.evaluate(() => document.activeElement.id) === "call", "Esc closes, the cursor returns to the callsign");
await p.click("#setbtn"); await p.mouse.click(30, 880); await sleep(100);
ok(!(await open()), "click outside the dialog closes it");
await p.click("#setbtn"); await p.click("#setclose"); await sleep(100);
ok(!(await open()), "the Close button closes it");
await p.click("#setbtn"); await p.click('#setnav button[data-sec="cat"]');
// CAT works in the app (test32); in the browser mock-up the fields are disabled with an explanation
ok(await p.$eval("#setmenu", e => e.textContent.includes("W makiecie połączenia z radiem nie ma") && !!e.querySelector("fieldset[disabled] #cathost")), "Radio section in the mock-up: fields disabled, explanation");
await p.keyboard.type("SP"); await sleep(50);
ok(await p.$eval("#call", e => e.value) === "", "typing with the dialog open does not reach the callsign field");

console.log("station lookup sources:");
await p.click('#setnav button[data-sec="lookup"]');
const order = () => p.$$eval("#srclist tr[data-src]", r => r.map(x => x.dataset.src + (x.querySelector("input").checked ? "+" : "-")).join(","));
ok(await order() === "log+,wavelog+,hamqth-,qrz-", "default: " + await order());
ok(await p.$eval('#srclist tr[data-src="log"] input', e => e.disabled), "my log always enabled");
await p.click('#srclist tr[data-src="hamqth"] button[data-srcmv="-1"]'); await sleep(50);
await p.click('#srclist tr[data-src="hamqth"] input'); await sleep(50);
await p.click('#srclist tr[data-src="qrz"] input'); await sleep(50);
await p.click('#srclist tr[data-src="wavelog"] input'); await sleep(50);
ok(await order() === "log+,hamqth+,wavelog-,qrz+", "HamQTH up, QRZ enabled, Wavelog disabled: " + await order());
await p.reload(); await sleep(300); await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]');
ok(await order() === "log+,hamqth+,wavelog-,qrz+", "order survived the reload");
ok(await p.$eval('input[name="lookupwhen"]:checked', e => e.value) === "first", "default: ask the next one only when the previous one does not know the callsign");
await p.click('input[name="lookupwhen"][value="missing"]'); await p.reload(); await sleep(300); await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]');
ok(await p.$eval('input[name="lookupwhen"]:checked', e => e.value) === "missing", "the \"when fields are missing\" choice survived the reload");
const lk = () => p.$$eval("#lkfields input", i => i.map(x => x.dataset.lkfield + (x.checked ? "+" : "-") + (x.disabled ? "!" : "")).join(","));
ok(await lk() === "name+,grid+,qth-,photo-,address-,email-,zones-", "default fields: name and locator, enabled with \"when fields are missing\" — " + await lk());
await p.click('#lkfields input[data-lkfield="photo"]'); await p.click('#lkfields input[data-lkfield="name"]');
ok(await p.$eval("#lklogstops", e => e.checked) && await p.$eval("#lkskiplog", e => e.disabled), "default: callsign in the log → no services; the log-fields option is then disabled");
await p.click("#lklogstops"); await sleep(50);
ok(!(await p.$eval("#lkskiplog", e => e.disabled)), "after unchecking, the log-fields option is enabled");
await p.click("#lkskiplog"); await p.$eval("#lkcache", e => { e.value = "3"; e.dispatchEvent(new Event("change", { bubbles: true })); });
await p.reload(); await sleep(300); await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]');
ok(await lk() === "name-,grid+,qth-,photo+,address-,email-,zones-" && !(await p.$eval("#lklogstops", e => e.checked)) && !(await p.$eval("#lkskiplog", e => e.checked)) && await p.$eval("#lkcache", e => e.value) === "3",
   "fields, \"don't look up fields from the log\" and the 3-day cache survived the reload");
await p.click('input[name="lookupwhen"][value="first"]'); await sleep(50);
ok(await p.$$eval("#lkfields input", i => i.every(x => x.disabled)), "with \"when the callsign is unknown\" the field list is disabled");
await p.evaluate(() => { for (const k of ["log4wave-lookup-fields", "log4wave-lookup-options"]) localStorage.removeItem(k); });
await p.evaluate(() => { localStorage.removeItem("log4wave-lookup-sources"); localStorage.removeItem("log4wave-lookup-when"); }); await p.click("#setclose");
await p.click("#setbtn");

console.log("bands and modes:");
await p.click('#setnav button[data-sec="bands"]');
const chk = async (attr, k) => { await p.click(`#setmenu input[data-${attr}="${k}"]`); await sleep(50); };
await chk("band", "60m"); await chk("band", "4m");
await p.click('#setnav button[data-sec="modes"]'); await chk("mode", "AM"); await chk("mode", "JS8");
await p.click("#setclose");
await p.click("#catmode"); await sleep(100);   // manual: band and mode lists in the radio bar
const bands = await p.$$eval("#mband option", o => o.map(x => x.value)), modes = await p.$$eval("#mmode option", o => o.map(x => x.value));
ok(!bands.includes("60m") && bands.includes("4m"), "radio bar: no 60m, with 4m — " + bands.join(","));
ok(!modes.includes("AM") && modes.includes("JS8"), "radio bar: no AM, with JS8 — " + modes.join(","));
await p.click("#catmode");
// editing a QSO on a disabled band: the band stays in the list and is selected
await p.evaluate(() => { usedBands.delete("40m"); localStorage.setItem("log4wave-bands", JSON.stringify([...usedBands])); });
const id = await p.evaluate(() => log.find(q => q.band === "40m")._id);
await p.evaluate(id => openEdit(id), id); await sleep(100);
ok(await p.$eval("#e_band", e => e.value) === "40m", "editing a 40m QSO with 40m disabled: selected \"" + await p.$eval("#e_band", e => e.value) + "\"");
await p.keyboard.press("Escape");
await p.reload(); await sleep(300);
ok(await p.evaluate(() => !usedBands.has("60m") && usedBands.has("4m") && !usedModes.has("AM") && usedModes.has("JS8")), "the choice survived the reload");
// it is not possible to disable all of them
await p.click("#setbtn"); await p.click('#setnav button[data-sec="modes"]');
for (const m of await p.$$eval("#setmenu input[data-mode]:checked", i => i.map(x => x.dataset.mode))) await chk("mode", m);
ok(await p.evaluate(() => usedModes.size) === 1, "at least one mode stays enabled: " + await p.evaluate(() => [...usedModes].join()));
await p.click("#setclose");
await p.evaluate(() => { localStorage.removeItem("log4wave-bands"); localStorage.removeItem("log4wave-modes"); });

console.log("minimum size:");
await p.setViewport({ width: 900, height: 450 }); await p.reload(); await sleep(300);
const m = await p.evaluate(() => {
  const r = id => document.getElementById(id).getBoundingClientRect();
  return { bodyW: document.body.scrollWidth, bodyH: document.body.scrollHeight, status: r("status").top, log: r("logwrap").bottom,
           bg: getComputedStyle(document.getElementById("status")).backgroundColor };
});
ok(m.bodyW >= 1200 && m.bodyH >= 600, `window too small: the page is at least 1200 × 600 (${m.bodyW} × ${m.bodyH}), it scrolls instead of overlapping`);
ok(m.status >= m.log - 1, `status bar below the log (${Math.round(m.status)} ≥ ${Math.round(m.log)})`);
ok(!/rgba\(.*, 0\)|transparent/.test(m.bg), "status bar opaque: " + m.bg);
await p.setViewport({ width: 1200, height: 600 }); await sleep(200);
const n = await p.evaluate(() => ({ w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight,
  rows: [...document.querySelectorAll("#rows tr")].filter(r => { const b = r.getBoundingClientRect(), w = document.getElementById("tablewrap").getBoundingClientRect(); return b.top >= w.top && b.bottom <= w.bottom; }).length }));
ok(n.w <= 1200 && n.h <= 600 && n.rows >= 3, `1200 × 600 fits without scrolling, ${n.rows} log rows visible`);

console.log(fails ? `FAILED: ${fails}` : "all as expected");
console.log("page errors:", errors.length || fails ? [...errors, ...(fails ? [`failed checks: ${fails}`] : [])] : "none");
await b.close();
