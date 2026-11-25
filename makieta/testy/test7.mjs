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

const dialogs = []; p.on("dialog", d => { dialogs.push(d.message().split("\n")[0]); d.accept(); });
await p.goto(new URL("../index.html", import.meta.url).href);
const txt = s => p.$eval(s, e => e.textContent.replace(/\s+/g, " ").trim());
const nsel = () => p.$$eval("#rows tr.sel", r => r.length);
const row = n => p.$(`#rows tr:nth-child(${n})`);
await (await row(2)).click(); await p.keyboard.down("Shift"); await (await row(6)).click(); await p.keyboard.up("Shift");
console.log("Shift: zaznaczone", await nsel(), "|", await txt("#selinfo"), "| przycisk:", await txt("#bulkbtn"));
await p.keyboard.down("Control"); await (await row(4)).click(); await (await row(10)).click(); await p.keyboard.up("Control");
console.log("Ctrl (−1 +1):", await nsel());
// filtr + zaznacz wszystkie
await p.type("#call", "SP8SAN"); await p.click("#selall");
console.log("filtr SP8SAN + Zaznacz wszystkie:", await nsel(), "/", await p.$$eval("#rows tr", r => r.length), "|", await txt("#selinfo"));
// masowa zmiana: komentarz dopisz
await p.keyboard.press("F2");
console.log("F2 przy wielu → okno:", await txt("#b_title"));
await p.select("#b_field", "comment"); await p.click('input[name="b_mode"][value="append"]');
await p.type("#b_val", "test-masowy");
console.log("podgląd:", await txt("#b_preview"));
await p.screenshot({ path: out + "/masowa.png" });
await p.click("#b_apply");
console.log("po zmianie:", await p.$$eval("#rows tr", r => r.map(x => x.cells[12].textContent + x.cells[13].textContent)));
// masowa zmiana referencji z błędem
await p.click("#selall"); await p.click("#bulkbtn"); await p.select("#b_field", "refs");
await p.type("#b_val", "PL-131"); console.log("ref błędna: przycisk wyłączony", await p.$eval("#b_apply", e => e.disabled), "|", await txt("#b_preview"));
await p.$eval("#b_val", e => { e.value = ""; }); await p.type("#b_val", "PL-1320"); await p.keyboard.press("Enter");
console.log("ref PL-1320:", await p.$$eval("#rows tr", r => r.map(x => x.cells[11].textContent)));
// Ctrl+A i usuwanie wielu
await p.click("body", { offset: { x: 5, y: 880 } });
await p.keyboard.down("Control"); await p.keyboard.press("a"); await p.keyboard.up("Control");
const n0 = await p.evaluate(() => log.length), ns = await nsel();
await p.keyboard.press("Delete");
await p.keyboard.press("Enter");   // Enter przy domyślnym „Anuluj” — nic nie usuwa
const n1 = await p.evaluate(() => log.length);
await p.keyboard.press("Delete");
const q7 = await uiDlg();
console.log(`Enter przy oknie usuwania: ${n0} → ${n1} (bez zmian) | usunięcie ${ns} zaznaczonych: ${n0} → ${await p.evaluate(() => log.length)} | pytanie: ${q7}`);
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
