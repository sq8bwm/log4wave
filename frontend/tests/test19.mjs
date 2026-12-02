import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const sleep = ms => new Promise(r => setTimeout(r, ms));
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox", "--lang=pl-PL"], env: { ...process.env, LANG: "pl_PL.UTF-8", LANGUAGE: "pl_PL:pl", LC_ALL: "pl_PL.UTF-8" } });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
// klik w miejsce wiersza (jak prawdziwa mysz) — uchwyt do elementu bywa nieaktualny, bo wirtualna lista przerysowuje wiersze
const clickRow = async (call, count = 1) => {
  const pt = await p.evaluate(c => { const tr = [...document.querySelectorAll("#rows tr")].find(x => x.cells[2].textContent === c);
    if (!tr) return null; tr.scrollIntoView({ block: "nearest" }); const b = tr.cells[4].getBoundingClientRect(); return { x: b.x + b.width / 2, y: b.y + b.height / 2 }; }, call);
  if (!pt) throw new Error("brak wiersza " + call);
  await p.mouse.click(pt.x, pt.y, { clickCount: count });
};
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.clear()); await p.reload();
const row1 = () => p.$$eval("#rows tr:first-child td", t => t[0].textContent + " | " + t[1].textContent);
const fields = () => p.evaluate(() => ["qdate", "qtime", "qtimeoff"].map(id => document.getElementById(id).value).join(" | "));
console.log("system (pl-PL):", await p.evaluate(() => JSON.stringify(systemPatterns())), "| log:", await row1(), "| pola:", await fields());
for (const k of ["iso", "pl", "adif", "us", "unix"]) {
  await p.click("#setbtn"); await p.select("#dtpreset", k); await p.click("#call");
  console.log(k.padEnd(5), "| log:", await row1(), "| pola:", await fields(), "| pole Data ukryte:", await p.$eval("#qdatelbl", e => e.hidden));
}
// własny wzorzec
await p.click("#setbtn"); await p.select("#dtpreset", "custom");
await p.$eval("#dtdate", e => { e.value = ""; }); await p.type("#dtdate", "%d/%m/%y (%j)");
await p.$eval("#dttime", e => { e.value = ""; }); await p.type("#dttime", "%Hh%Mm");
console.log("własny | podgląd:", await p.$eval("#setmenu .pv", e => e.textContent), "| log:", await row1());
await p.screenshot({ path: out + "/ustawienia.png", clip: { x: 900, y: 0, width: 600, height: 330 } });
await p.click("#call");
// wpis ręczny w formacie amerykańskim z przejściem przez północ
await p.click("#setbtn"); await p.select("#dtpreset", "us"); await p.click("#call");
await p.click("#live");
await p.$eval("#qdate", e => e.value = "11/01/2026"); await p.$eval("#qtime", e => e.value = "11:58:00 PM");
await p.$eval("#qtimeoff", e => { e.value = "12:03:30 AM"; e.dispatchEvent(new Event("input")); });
console.log("US ręcznie 11:58 PM → 12:03:30 AM | trwanie:", await p.$eval("#qdur", e => e.value));
await p.click("#call"); await p.keyboard.type("SP9FMT"); await p.keyboard.press("Enter");
console.log("zapisana:", await p.evaluate(() => { const q = log.find(x => x.callsign === "SP9FMT"); return q.start_time + " → " + q.end_time; }));
// błędny format blokuje zapis
await p.$eval("#qtime", e => { e.value = "25:99"; e.dispatchEvent(new Event("input")); });
await p.click("#call"); await p.keyboard.type("SP9BAD"); await p.keyboard.press("Enter");
console.log("błędny czas: zapisano?", await p.evaluate(() => log.some(x => x.callsign === "SP9BAD")), "| pole na czerwono:", await p.$eval("#qtime", e => e.classList.contains("badval")));
// przełączenie formatu przy czasie ręcznym przeformatowuje pola
await p.$eval("#qtime", e => { e.value = "07:15:00 AM"; e.dispatchEvent(new Event("input")); });
await p.click("#setbtn"); await p.select("#dtpreset", "adif"); await p.click("#call");
console.log("US → ADIF, pola:", await fields());
// edycja w formacie Unix
await p.click("#call"); await p.keyboard.press("Escape");
await p.click("#setbtn"); await p.select("#dtpreset", "unix"); await p.click("#call");
await clickRow("SP9FMT", 2);
console.log("edycja Unix od/do:", await p.$eval("#e_time", e => e.value), "/", await p.$eval("#e_timeoff", e => e.value), "| data ukryta:", await p.$eval("#e_datelbl", e => e.hidden));
await p.$eval("#e_timeoff", e => e.value = String(1793577600 + 600)); await p.click("#e_save");
console.log("po edycji:", await p.evaluate(() => { const q = log.find(x => x.callsign === "SP9FMT"); return q.start_time + " → " + q.end_time; }));
console.log("błędy strony:", errors.length ? errors : "brak");
await p.evaluate(() => localStorage.clear()); await b.close();
