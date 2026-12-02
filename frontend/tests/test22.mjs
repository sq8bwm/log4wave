// szerokość kolumn daty i czasu dopasowana do formatu; ręczna szerokość ma pierwszeństwo
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.clear()); await p.reload();
const cut = () => p.$$eval("#rows tr:first-child td", t => [0, 1].map(i => t[i].scrollWidth > t[i].clientWidth ? "UCIĘTE" : "ok").join("/"));
for (const k of ["iso", "pl", "adif", "us", "unix", "system"]) {
  await p.click("#setbtn"); await p.select("#dtpreset", k); await p.click("#call");
  console.log(k.padEnd(6), "| szer. data/czas:", await p.$eval('th[data-k="date"]', e => e.offsetWidth), "/", await p.$eval('th[data-k="time"]', e => e.offsetWidth),
              "| tekst:", await p.$$eval("#rows tr:first-child td", t => t[0].textContent + " " + t[1].textContent), "|", await cut());
}
// ręczna szerokość zostaje po zmianie formatu
const g = await (await p.$('th[data-k="time"] .grip')).boundingBox();
await p.mouse.move(g.x + 2, g.y + 5); await p.mouse.down(); await p.mouse.move(g.x + 62, g.y + 5, { steps: 4 }); await p.mouse.up();
const w = await p.$eval('th[data-k="time"]', e => e.offsetWidth);
await p.click("#setbtn"); await p.select("#dtpreset", "iso"); await p.click("#call");
console.log("ręczna szerokość czasu po zmianie formatu:", w, "→", await p.$eval('th[data-k="time"]', e => e.offsetWidth));
await p.click('#head th[data-k="date"]', { button: "right" }); await p.click("#colswidths"); console.log("po „Szerokości ↺”:", await p.$eval('th[data-k="time"]', e => e.offsetWidth));
console.log("błędy strony:", errors.length ? errors : "brak");
await p.evaluate(() => localStorage.clear()); await b.close();
