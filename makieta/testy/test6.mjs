import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox", "--lang=pl-PL"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
await p.goto(new URL("../index.html", import.meta.url).href);
const shown = s => p.$eval(s, e => getComputedStyle(e).display !== "none");
console.log("CAT: odczyt", await shown("#radioview"), "| pola ręczne", await shown("#radioedit"), "| ostrzeżenie", await shown("#catwarn"));
await p.click("#catdot");
console.log("utrata: odczyt", await shown("#radioview"), "| pola ręczne", await shown("#radioedit"), "| ostrzeżenie", await shown("#catwarn"));
await p.click("#catdot");
console.log("powrót: odczyt", await shown("#radioview"), "| pola ręczne", await shown("#radioedit"), "| ostrzeżenie", await shown("#catwarn"));
await p.click("#catmode");
console.log("ręcznie z wyboru: odczyt", await shown("#radioview"), "| pola ręczne", await shown("#radioedit"), "| ostrzeżenie", await shown("#catwarn"));
await p.screenshot({ path: out + "/pasek-cat.png", clip: { x: 0, y: 0, width: 1500, height: 60 } });
await b.close();
