import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const form = () => p.evaluate(() => ["call", "name", "qth", "grid"].map(id => document.getElementById(id).value || "—").join(" | "));
await p.type("#call", "SAN");
const rows = await p.$$eval("#rows tr", r => r.map(x => x.cells[2].textContent + " " + x.cells[9].textContent));
console.log("fragment SAN, kandydaci:", rows.length, rows.slice(0, 3));
await p.click("#rows tr:nth-child(1) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400));
console.log("klik w wiersz 1 →", await form(), "| fokus:", await p.evaluate(() => document.activeElement.id));
await p.keyboard.press("Enter");
console.log("Enter zapisuje:", await p.$$eval("#rows tr", r => r.length ? "" : ""), await p.evaluate(() => log[0].callsign + " " + log[0].name + " " + log[0].qth));
// pusty znak: klik tylko zaznacza
await p.click("#rows tr:nth-child(3) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400));
console.log("pusty znak, klik → formularz:", await form(), "| zaznaczone:", await p.$$eval("#rows tr.sel", r => r.length));
// Ctrl+klik przy fragmencie nie przenosi
await p.type("#call", "LUN"); await p.keyboard.down("Control"); await p.click("#rows tr:nth-child(1) td:nth-child(5)"); await p.keyboard.up("Control"); await new Promise(r => setTimeout(r, 400));
console.log("Ctrl+klik przy fragmencie → formularz:", await form());
// ręczne QTH nie nadpisane
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); }); await p.$eval("#qth", e => e.value = "Moje");
await p.click("#rows tr:nth-child(2) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400)); console.log("ręczne QTH zostaje:", await form());
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
