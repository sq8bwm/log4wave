import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
const uiDlg = async (click = "#uidlg-ok", text = null) => {   // własne okno programu (zamiast confirm/prompt)
  await p.waitForSelector("#uidlg", { timeout: 3000 });
  const msg = await p.$eval("#uidlg", e => e.innerText.replace(/\s+/g, " ").trim());
  if (text !== null) { await p.$eval("#uidlg-input", (e, t) => e.value = t, text); }
  await p.click(click); await new Promise(r => setTimeout(r, 150)); return msg;
};

p.on("dialog", d => d.accept(d.type() === "prompt" ? "Moja kontrastowa" : undefined));
const url = new URL("../index.html", import.meta.url).href;
await p.goto(url); await p.evaluate(() => localStorage.clear()); await p.reload();
const bg = () => p.evaluate(() => getComputedStyle(document.body).backgroundColor);
console.log("start tło:", await bg());
await p.click("#skinbtn"); await p.select("#skinpick", "Kontrast (jak QLog)");
console.log("Kontrast tło:", await bg());
await p.type("#call", "SP8"); 
await p.click("#skinbtn"); await p.click("#call");
await p.screenshot({ path: out + "/kontrast.png" });
await p.click("#skinbtn");
await p.$eval('#skinmenu input[data-v="accent"]', e => { e.value = "#ff00aa"; e.dispatchEvent(new Event("input", { bubbles: true })); });
console.log("akcent po edycji:", await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--accent")));
await p.screenshot({ path: out + "/edytor.png", clip: { x: 1000, y: 0, width: 500, height: 560 } });
await p.click("#skinsave"); await uiDlg("#uidlg-ok", "Moja kontrastowa");
console.log("lista skórek:", await p.$$eval("#skinpick option", o => o.map(x => x.textContent)));
await p.click("#skinexp"); const json = await p.$eval("#skinjson", e => e.value);
console.log("eksport:", json.slice(0, 60).replace(/\s+/g, " "), "…");
await p.reload();
console.log("po przeładowaniu: skórka", await p.evaluate(() => localStorage.getItem("makieta-skorka")), "| akcent", await p.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--accent")));
await p.click("#skinbtn"); await p.select("#skinpick", "Jasna"); await p.click("#call");
await p.screenshot({ path: out + "/jasna.png" });
await p.click("#skinbtn"); await p.click("#skinimp");
await p.$eval("#skinjson", (e, j) => { e.value = j.replace("Moja kontrastowa", "Importowana"); }, json); await p.click("#skinimp");
console.log("po imporcie:", await p.evaluate(() => localStorage.getItem("makieta-skorka")), await p.$$eval("#skinpick option", o => o.map(x => x.textContent)));
console.log("błędy strony:", errors.length ? errors : "brak");
await p.evaluate(() => localStorage.clear());
await b.close();
