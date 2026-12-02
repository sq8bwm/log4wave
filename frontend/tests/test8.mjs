import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("log4wave-lang", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.setItem("log4wave-datetime", JSON.stringify({ preset: "iso" }))); await p.reload();
const f = () => p.$eval("#freq", e => e.textContent);
console.log("start:", await f());
// mouse wheel over the kHz digit (14.07[4].000) up 3x
const d = await p.$('#freq .d[data-step="1000"]'); const bb = await d.boundingBox();
await p.mouse.move(bb.x + 3, bb.y + 5); for (let i = 0; i < 3; i++) await p.mouse.wheel({ deltaY: -100 });
console.log("wheel over kHz digit ×3 up:", await f());
const d2 = await p.$('#freq .d[data-step="1000000"]'); const bb2 = await d2.boundingBox();
await p.mouse.move(bb2.x + 3, bb2.y + 5); await p.mouse.wheel({ deltaY: 100 });
console.log("wheel over MHz digit ×1 down:", await f(), "| band:", await p.$eval("#rband", e => e.textContent));
// knob: 1 kHz step, 5 notches up
await p.select("#kstep", "1000");
const k = await p.$("#knob"); const kb = await k.boundingBox();
await p.mouse.move(kb.x + 17, kb.y + 17); for (let i = 0; i < 5; i++) await p.mouse.wheel({ deltaY: -100 });
console.log("knob 1 kHz ×5:", await f(), "| rotation:", await p.$eval("#knob", e => e.style.transform));
// dragging the knob in a circle (half a turn clockwise = 12 notches)
await p.select("#kstep", "10");
const cx = kb.x + 17, cy = kb.y + 17; await p.mouse.move(cx + 14, cy); await p.mouse.down();
for (let a = 0; a <= 180; a += 10) await p.mouse.move(cx + 40 * Math.cos(a * Math.PI / 180), cy + 40 * Math.sin(a * Math.PI / 180));
await p.mouse.up();
console.log("dragging half a turn, 10 Hz step:", await f());
// manual time
console.log("Live: fields disabled", await p.$eval("#qtime", e => e.disabled), "| time:", await p.$eval("#qtime", e => e.value));
await p.click("#live");
await p.$eval("#qdate", e => e.value = "2026-11-01"); await p.$eval("#qtime", e => e.value = "18:30:00");
await new Promise(r => setTimeout(r, 1300));
console.log("manual (still after 1.3 s):", await p.$eval("#qdate", e => e.value), await p.$eval("#qtime", e => e.value), "| highlight:", await p.$eval("#timebox", e => e.classList.contains("manualtime")));
await p.click("#call"); await p.keyboard.type("SP2PAST"); await p.keyboard.press("Enter");
// save — wait until the QSO is in the log (on a busy machine a read right after Enter was sometimes too early)
await p.waitForFunction(() => log.some(q => q.callsign === "SP2PAST"), { timeout: 5000 });
const pos = await p.evaluate(() => { const i = log.findIndex(q => q.callsign === "SP2PAST"); return [i, log[i].start_time, log[i - 1]?.start_time, log[i + 1]?.start_time]; });
console.log("after-the-fact save: position", pos[0], "time", pos[1], "| neighbours", pos[2], pos[3]);
console.log("time stays manual after save:", await p.$eval("#qtime", e => e.value));
await p.click("#live"); console.log("Live again: disabled", await p.$eval("#qtime", e => e.disabled));
await p.screenshot({ path: out + "/knob.png", clip: { x: 0, y: 0, width: 1500, height: 330 } });
console.log("page errors:", errors.length ? errors : "none");
await b.close();
