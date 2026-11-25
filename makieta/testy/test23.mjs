// wirtualna lista: duży log (QSOS ×20), czas rysowania, przewijanie, zaznaczanie i edycja na dole listy
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
// powiększ dane: dane.js podany w locie z dopisanym powieleniem łączności ×20 (czas przesunięty)
const fs = await import("fs");
await p.setRequestInterception(true);
p.on("request", r => {
  if (r.url().endsWith("/dane.js")) {
    const orig = fs.readFileSync(new URL(fs.existsSync(new URL("../dane.js", import.meta.url)) ? "../dane.js" : "../dane-przyklad.js", import.meta.url), "utf8");
    const add = ";(function(){const base=QSOS.slice();for(let k=1;k<20;k++)for(const q of base)QSOS.push({...q,start_time:new Date(new Date(q.start_time)-k*864e5*400).toISOString()});QSOS.sort((a,b)=>b.start_time.localeCompare(a.start_time));})();";
    r.respond({ status: 200, contentType: "application/javascript", body: orig + add });
  } else r.continue();
});
const t0 = Date.now();
await p.goto(new URL("../index.html", import.meta.url).href);
await p.waitForFunction(() => typeof log !== "undefined" && log.length > 1000);
console.log("łączności:", await p.evaluate(() => log.length), "| wczytanie i rysowanie:", Date.now() - t0, "ms | wierszy w tabeli:", await p.$$eval("#rows tr", r => r.length));
await p.$eval("#tablewrap", e => e.scrollTop = e.scrollHeight); await new Promise(r => setTimeout(r, 300));
const last = await p.evaluate(() => { const rows = [...document.querySelectorAll("#rows tr")]; const id = Number(rows.at(-1).dataset.id); return [rows.length, id, filtered.at(-1)._id, filtered.at(-1).callsign]; });
console.log("na dole: wierszy", last[0], "| ostatni w tabeli id", last[1], "= ostatni w logu id", last[2], last[1] === last[2] ? "✓" : "✗");
const lastRow = await p.$("#rows tr:last-child"); const bb = await lastRow.boundingBox(); const wb = await (await p.$("#tablewrap")).boundingBox();
console.log("ostatni wiersz widoczny w obszarze listy:", bb.y + bb.height <= wb.y + wb.height + 1 && bb.y >= wb.y ? "tak" : `nie (${bb.y} ${wb.y} ${wb.height})`);
// klik i dwuklik na dole
await lastRow.click({ clickCount: 2 }); console.log("edycja ostatniego:", await p.$eval("#e_call", e => e.value), "| okno:", await p.$eval("#editbg", e => !e.hidden));
await p.keyboard.press("Escape");
// filtr na dużym logu
const t1 = Date.now(); await p.type("#call", "SP8"); console.log("filtr SP8:", await p.$eval("#filterinfo", e => e.textContent), "|", Date.now() - t1, "ms (3 znaki)");
// Shift-zakres przez przewinięcie
await p.$eval("#call", e => { e.value = ""; e.dispatchEvent(new Event("input")); });
await p.$eval("#tablewrap", e => e.scrollTop = 0); await new Promise(r => setTimeout(r, 200));
await p.click("#rows tr:nth-child(2) td:nth-child(5)");
await p.$eval("#tablewrap", e => e.scrollTop = 3000); await new Promise(r => setTimeout(r, 300));
await p.keyboard.down("Shift"); await p.click("#rows tr:nth-child(5) td:nth-child(5)"); await p.keyboard.up("Shift");
console.log("Shift-zakres przez przewinięcie: zaznaczonych", await p.evaluate(() => sel.size));
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
