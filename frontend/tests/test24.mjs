// dwuklik przy wpisanym fragmencie znaku otwiera edycję (przeniesienie do formularza nie może go psuć)
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.type("#call", "SAN");
await p.click("#rows tr:nth-child(2) td:nth-child(5)", { clickCount: 2 });
await new Promise(r => setTimeout(r, 400));
console.log("dwuklik przy fragmencie → edycja:", await p.$eval("#editbg", e => !e.hidden), "| pole znaku nie zmienione:", await p.$eval("#call", e => e.value));
await p.keyboard.press("Escape");
await p.click("#rows tr:nth-child(1) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400));
console.log("pojedynczy klik przy fragmencie → formularz:", await p.$eval("#call", e => e.value), "/", await p.$eval("#name", e => e.value));
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
