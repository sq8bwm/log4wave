import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("log4wave-lang", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const form = () => p.evaluate(() => ["call", "name", "qth", "grid"].map(id => document.getElementById(id).value || "—").join(" | "));
await p.type("#call", "SAN");
const rows = await p.$$eval("#rows tr", r => r.map(x => x.cells[2].textContent + " " + x.cells[9].textContent));
console.log("fragment SAN, candidates:", rows.length, rows.slice(0, 3));
await p.click("#rows tr:nth-child(1) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400));
console.log("click on row 1 →", await form(), "| focus:", await p.evaluate(() => document.activeElement.id));
await p.keyboard.press("Enter");
console.log("Enter saves:", await p.$$eval("#rows tr", r => r.length ? "" : ""), await p.evaluate(() => log[0].callsign + " " + log[0].name + " " + log[0].qth));
// empty callsign: a click only selects
await p.click("#rows tr:nth-child(3) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400));
console.log("empty callsign, click → form:", await form(), "| selected:", await p.$$eval("#rows tr.sel", r => r.length));
// Ctrl+click with a fragment does not copy into the form
await p.type("#call", "LUN"); await p.keyboard.down("Control"); await p.click("#rows tr:nth-child(1) td:nth-child(5)"); await p.keyboard.up("Control"); await new Promise(r => setTimeout(r, 400));
console.log("Ctrl+click with a fragment → form:", await form());
// manual QTH not overwritten
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); }); await p.$eval("#qth", e => e.value = "Moje");
await p.click("#rows tr:nth-child(2) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400)); console.log("manual QTH stays:", await form());
console.log("page errors:", errors.length ? errors : "none");
await b.close();
