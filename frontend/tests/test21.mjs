import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage();
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => { localStorage.setItem("makieta-skorka", "Jasna"); });
// record the background colour at the moment the parser adds #top (before the data and the main script)
await p.evaluateOnNewDocument(() => {
  new MutationObserver((_, obs) => {
    if (document.getElementById("top")) {
      window.__early = { bg: getComputedStyle(document.documentElement).getPropertyValue("--bg").trim(), mainScriptRan: typeof applySkin === "function" };
      obs.disconnect();
    }
  }).observe(document, { childList: true, subtree: true });
});
await p.reload();
console.log("when the bar appears:", JSON.stringify(await p.evaluate(() => window.__early)), "(Jasna = #eef0f3, Ciemna = #1e1f22)");
console.log("after load:", await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim()));
console.log("page errors:", errors.length ? errors : "none");
await p.evaluate(() => localStorage.clear()); await b.close();
