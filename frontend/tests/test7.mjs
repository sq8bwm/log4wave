import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
const uiDlg = async (click = "#uidlg-ok", text = null) => {   // the app's own dialog (instead of confirm/prompt)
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
console.log("Shift: selected", await nsel(), "|", await txt("#selinfo"), "| button:", await txt("#bulkbtn"));
await p.keyboard.down("Control"); await (await row(4)).click(); await (await row(10)).click(); await p.keyboard.up("Control");
console.log("Ctrl (−1 +1):", await nsel());
// filter + select all
await p.type("#call", "SP8SAN"); await p.click("#selall");
console.log("filter SP8SAN + Select all:", await nsel(), "/", await p.$$eval("#rows tr", r => r.length), "|", await txt("#selinfo"));
// bulk change: append to comment
await p.keyboard.press("F2");
console.log("F2 with many → dialog:", await txt("#b_title"));
await p.select("#b_field", "comment"); await p.click('input[name="b_mode"][value="append"]');
await p.type("#b_val", "test-masowy");
console.log("preview:", await txt("#b_preview"));
await p.screenshot({ path: out + "/bulk.png" });
await p.click("#b_apply");
console.log("after change:", await p.$$eval("#rows tr", r => r.map(x => x.cells[12].textContent + x.cells[13].textContent)));
// bulk change of references with an error
await p.click("#selall"); await p.click("#bulkbtn"); await p.select("#b_field", "refs");
await p.type("#b_val", "PL-131"); console.log("invalid ref: button disabled", await p.$eval("#b_apply", e => e.disabled), "|", await txt("#b_preview"));
await p.$eval("#b_val", e => { e.value = ""; }); await p.type("#b_val", "PL-1320"); await p.keyboard.press("Enter");
console.log("ref PL-1320:", await p.$$eval("#rows tr", r => r.map(x => x.cells[11].textContent)));
// Ctrl+A and deleting many
await p.click("body", { offset: { x: 5, y: 880 } });
await p.keyboard.down("Control"); await p.keyboard.press("a"); await p.keyboard.up("Control");
const n0 = await p.evaluate(() => log.length), ns = await nsel();
await p.keyboard.press("Delete");
await p.keyboard.press("Enter");   // Enter with the default "Cancel" — deletes nothing
const n1 = await p.evaluate(() => log.length);
await p.keyboard.press("Delete");
const q7 = await uiDlg();
console.log(`Enter in the delete dialog: ${n0} → ${n1} (unchanged) | deleting ${ns} selected: ${n0} → ${await p.evaluate(() => log.length)} | question: ${q7}`);
console.log("page errors:", errors.length ? errors : "none");
await b.close();
