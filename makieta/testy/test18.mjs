import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const sleep = ms => new Promise(r => setTimeout(r, ms));
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const dur = () => p.$eval("#qdur", e => e.value);
await p.type("#call", "SP9KLK"); await p.click("#name"); await sleep(2200);
console.log("pierwszy start kliknięciem obok:", await dur());
await p.click("#call"); await p.click("#name"); await sleep(100);
console.log("zajrzenie do pola znaku i klik obok — NIE zeruje:", await dur());
await p.click("#call"); await p.keyboard.press("Tab"); await sleep(100);
console.log("Tab bez zmian — zeruje:", await dur());
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
