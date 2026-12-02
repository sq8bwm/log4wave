import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.setItem("makieta-czas", JSON.stringify({ preset: "iso" }))); await p.reload();
const f = () => p.$eval("#freq", e => e.textContent);
console.log("start:", await f());
// kółko nad cyfrą kHz (14.07[4].000) w górę 3x
const d = await p.$('#freq .d[data-step="1000"]'); const bb = await d.boundingBox();
await p.mouse.move(bb.x + 3, bb.y + 5); for (let i = 0; i < 3; i++) await p.mouse.wheel({ deltaY: -100 });
console.log("kółko nad cyfrą kHz ×3 w górę:", await f());
const d2 = await p.$('#freq .d[data-step="1000000"]'); const bb2 = await d2.boundingBox();
await p.mouse.move(bb2.x + 3, bb2.y + 5); await p.mouse.wheel({ deltaY: 100 });
console.log("kółko nad cyfrą MHz ×1 w dół:", await f(), "| pasmo:", await p.$eval("#rband", e => e.textContent));
// pokrętło: krok 1 kHz, 5 ząbków w górę
await p.select("#kstep", "1000");
const k = await p.$("#knob"); const kb = await k.boundingBox();
await p.mouse.move(kb.x + 17, kb.y + 17); for (let i = 0; i < 5; i++) await p.mouse.wheel({ deltaY: -100 });
console.log("pokrętło 1 kHz ×5:", await f(), "| obrót:", await p.$eval("#knob", e => e.style.transform));
// przeciąganie pokrętła w kółko (pół obrotu zgodnie z zegarem = 12 ząbków)
await p.select("#kstep", "10");
const cx = kb.x + 17, cy = kb.y + 17; await p.mouse.move(cx + 14, cy); await p.mouse.down();
for (let a = 0; a <= 180; a += 10) await p.mouse.move(cx + 40 * Math.cos(a * Math.PI / 180), cy + 40 * Math.sin(a * Math.PI / 180));
await p.mouse.up();
console.log("przeciąganie pół obrotu, krok 10 Hz:", await f());
// czas ręczny
console.log("Live: pola wyłączone", await p.$eval("#qtime", e => e.disabled), "| czas:", await p.$eval("#qtime", e => e.value));
await p.click("#live");
await p.$eval("#qdate", e => e.value = "2026-11-01"); await p.$eval("#qtime", e => e.value = "18:30:00");
await new Promise(r => setTimeout(r, 1300));
console.log("ręcznie (po 1,3 s nadal):", await p.$eval("#qdate", e => e.value), await p.$eval("#qtime", e => e.value), "| wyróżnienie:", await p.$eval("#timebox", e => e.classList.contains("manualtime")));
await p.click("#call"); await p.keyboard.type("SP2PAST"); await p.keyboard.press("Enter");
// zapis — poczekać, aż łączność jest w logu (1.12: przy obciążonym komputerze odczyt zaraz po Enterze bywał za wcześnie)
await p.waitForFunction(() => log.some(q => q.callsign === "SP2PAST"), { timeout: 5000 });
const pos = await p.evaluate(() => { const i = log.findIndex(q => q.callsign === "SP2PAST"); return [i, log[i].start_time, log[i - 1]?.start_time, log[i + 1]?.start_time]; });
console.log("zapis po fakcie: pozycja", pos[0], "czas", pos[1], "| sąsiedzi", pos[2], pos[3]);
console.log("czas po zapisie zostaje ręczny:", await p.$eval("#qtime", e => e.value));
await p.click("#live"); console.log("Live z powrotem: wyłączone", await p.$eval("#qtime", e => e.disabled));
await p.screenshot({ path: out + "/pokretlo.png", clip: { x: 0, y: 0, width: 1500, height: 330 } });
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
