import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
// as on the owner's machine: English system UI (LANG=en_US), preferred page languages pl-PL
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox", "--lang=en-US", "--accept-lang=pl-PL,pl,en-US,en"], env: { ...process.env, LANG: "en_US.UTF-8", LC_TIME: "pl_PL.UTF-8" } });
const p = await b.newPage();
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // the tests check Polish UI texts
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.clear()); await p.reload();
console.log("navigator.language:", await p.evaluate(() => navigator.language), "| languages:", await p.evaluate(() => navigator.languages.join(",")));
console.log("default Intl:", await p.evaluate(() => new Intl.DateTimeFormat(undefined, { timeZone: "UTC", dateStyle: "short", timeStyle: "medium" }).format(new Date(Date.UTC(2026,10,19,17,4,5)))));
console.log("\"From system\" in the UI:", await p.evaluate(() => JSON.stringify(systemPatterns())), "| fields:", await p.evaluate(() => $("qdate").value + " " + $("qtime").value));
await b.close();
