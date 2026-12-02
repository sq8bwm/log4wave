import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage();
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => { localStorage.setItem("makieta-skorka", "Jasna"); });
// zanotuj kolor tła w chwili, gdy parser doda #top (przed danymi i głównym skryptem)
await p.evaluateOnNewDocument(() => {
  new MutationObserver((_, obs) => {
    if (document.getElementById("top")) {
      window.__early = { bg: getComputedStyle(document.documentElement).getPropertyValue("--bg").trim(), mainScriptRan: typeof applySkin === "function" };
      obs.disconnect();
    }
  }).observe(document, { childList: true, subtree: true });
});
await p.reload();
console.log("w chwili pojawienia się paska:", JSON.stringify(await p.evaluate(() => window.__early)), "(Jasna = #eef0f3, Ciemna = #1e1f22)");
console.log("po wczytaniu:", await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim()));
console.log("błędy strony:", errors.length ? errors : "brak");
await p.evaluate(() => localStorage.clear()); await b.close();
