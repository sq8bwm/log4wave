// a double click with a callsign fragment typed opens the edit dialog (copying into the form must not break it)
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.type("#call", "SAN");
await p.click("#rows tr:nth-child(2) td:nth-child(5)", { clickCount: 2 });
await new Promise(r => setTimeout(r, 400));
console.log("double click with a fragment → edit:", await p.$eval("#editbg", e => !e.hidden), "| callsign field unchanged:", await p.$eval("#call", e => e.value));
await p.keyboard.press("Escape");
await p.click("#rows tr:nth-child(1) td:nth-child(5)"); await new Promise(r => setTimeout(r, 400));
console.log("single click with a fragment → form:", await p.$eval("#call", e => e.value), "/", await p.$eval("#name", e => e.value));
console.log("page errors:", errors.length ? errors : "none");
await b.close();
