import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const sleep = ms => new Promise(r => setTimeout(r, ms));
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("log4wave-lang", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
// click at the row position (like a real mouse) — an element handle can go stale because the virtual list redraws rows
const clickRow = async (call, count = 1) => {
  const pt = await p.evaluate(c => { const tr = [...document.querySelectorAll("#rows tr")].find(x => x.cells[2].textContent === c);
    if (!tr) return null; tr.scrollIntoView({ block: "nearest" }); const b = tr.cells[4].getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; }, call);
  if (!pt) throw new Error("no row " + call);
  await p.mouse.click(pt.x, pt.y, { clickCount: count });
};
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.setItem("log4wave-datetime", JSON.stringify({ preset: "iso" }))); await p.reload();
const t = () => p.evaluate(() => ["qtime", "qtimeoff", "qdur"].map(id => document.getElementById(id).value).join(" / "));
await p.type("#call", "SP9TIM"); await sleep(1500);
console.log("while typing (clock stopped):", await t());
await p.keyboard.press("Tab"); const t0 = await t(); await sleep(2300);
console.log("after Tab:", t0, "→ after 2.3 s:", await t());
await p.click("#call"); await p.keyboard.type("X"); await p.keyboard.press("Tab"); await sleep(1100);
console.log("correcting the callsign does not reset the clock:", await t());
await p.click("#call"); await p.keyboard.press("Enter");
const q = await p.evaluate(() => { const q = log[0]; return [q.callsign, q.start_time, q.end_time, (new Date(q.end_time) - new Date(q.start_time)) / 1000]; });
console.log("saved:", q[0], "from", q[1].slice(11, 19), "to", q[2].slice(11, 19), "| duration", q[3].toFixed(1), "s");
console.log("clock reset after save:", await t());
console.log("tooltip in the log:", await p.$eval("#rows tr:first-child td:nth-child(2)", e => e.title));
// Esc resets
await p.type("#call", "SP9ESC"); await p.keyboard.press("Tab"); await sleep(1100); await p.click("#call"); await p.keyboard.press("Escape");
console.log("Esc resets:", await t());
// manual, across midnight
await p.click("#live");
await p.$eval("#qdate", e => e.value = "2026-11-01"); await p.$eval("#qtime", e => { e.value = "23:58:00"; e.dispatchEvent(new Event("input")); });
await p.$eval("#qtimeoff", e => { e.value = "00:03:30"; e.dispatchEvent(new Event("input")); });
console.log("manual 23:58 → 00:03:30:", await t());
await p.click("#call"); await p.keyboard.type("SP9MID"); await p.keyboard.press("Enter");
const m = await p.evaluate(() => { const q = log.find(x => x.callsign === "SP9MID"); return [q.start_time, q.end_time]; });
console.log("saved:", m[0], "→", m[1]);
await p.$eval("#qtimeoff", e => { e.value = ""; e.dispatchEvent(new Event("input")); }); console.log("empty To:", await t());
// the edit dialog shows and saves the end time
await p.click("#live");
await clickRow("SP9MID", 2);
console.log("edit from/to:", await p.$eval("#e_time", e => e.value), "/", await p.$eval("#e_timeoff", e => e.value));
await p.$eval("#e_timeoff", e => e.value = "00:10:00"); await p.click("#e_save");
console.log("end after edit:", await p.evaluate(() => log.find(x => x.callsign === "SP9MID").end_time));
await p.screenshot({ path: out + "/time.png", clip: { x: 0, y: 50, width: 790, height: 300 } });
console.log("page errors:", errors.length ? errors : "none");
await b.close();
