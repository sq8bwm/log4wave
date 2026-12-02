import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("log4wave-lang", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
const uiDlg = async (click = "#uidlg-ok", text = null) => {   // the app's own dialog (instead of confirm/prompt)
  await p.waitForSelector("#uidlg", { timeout: 3000 });
  const msg = await p.$eval("#uidlg", e => e.innerText.replace(/\s+/g, " ").trim());
  if (text !== null) { await p.$eval("#uidlg-input", (e, t) => e.value = t, text); }
  await p.click(click); await new Promise(r => setTimeout(r, 150)); return msg;
};

const dialogs = []; p.on("dialog", d => { dialogs.push(d.message().split("\n")[0]); d.accept(); });
await p.goto(new URL("../index.html", import.meta.url).href);
await p.evaluate(() => localStorage.clear()); await p.reload();
const txt = s => p.$eval(s, e => e.textContent.replace(/\s+/g, " ").trim());
const vis = s => p.$eval(s, e => !e.hidden);
// CAT lost
await p.click("#catdot");
console.log("after CAT lost: warning", await vis("#catwarn"), "| manual fields", await vis("#radioedit"), "| button", await txt("#catmode"));
await p.screenshot({ path: out + "/manual.png", clip: { x: 0, y: 0, width: 1500, height: 60 } });
await p.select("#mband", "40m"); await p.select("#mmode", "CW");
await p.$eval("#mpwr", e => { e.value = "5"; e.dispatchEvent(new Event("change")); });
console.log("manual:", await p.$eval("#freq", e => e.textContent), await p.$eval("#mband", e => e.value), await p.$eval("#mmode", e => e.value), await p.$eval("#mpwr", e => e.value));
await p.click("#call"); await p.keyboard.type("SP1TEST"); await p.keyboard.press("Enter");
const r0 = await p.$$eval("#rows tr", r => [r[0].cells[2].textContent, r[0].cells[3].textContent, r[0].cells[4].textContent, r[0].cells[5].textContent]);
console.log("saved in manual mode:", r0.join(" "), "| power:", await p.evaluate(() => log[0].tx_pwr));
// CAT back
await p.click("#catdot");
console.log("after CAT back: warning", await vis("#catwarn"), "| mode", await txt("#catmode"));
// edit by double click
const row = await p.$("#rows tr:nth-child(2)"); const before = await row.evaluate(r => r.cells[2].textContent + " " + r.cells[8].textContent);
await row.click({ clickCount: 2 });
console.log("edit open:", await vis("#editbg"), "| entry:", before, "| ref:", await p.$eval("#e_ref", e => e.value));
await p.$eval("#e_name", e => e.value = ""); await p.type("#e_name", "Zmienione Imię");
await p.$eval("#e_ref", e => { e.value = "PL-131"; e.dispatchEvent(new Event("input")); });
await p.click("#e_save"); console.log("save with invalid ref.:", await txt("#e_note"), "| dialog still open:", await vis("#editbg"));
await p.$eval("#e_ref", e => { e.value = "PL-1320"; e.dispatchEvent(new Event("input")); });
await p.focus("#e_name"); await p.keyboard.press("Enter");
console.log("after save: dialog", await vis("#editbg"), "| row:", await p.$$eval("#rows tr.sel", r => r.map(x => x.cells[2].textContent + " " + x.cells[8].textContent + " " + x.cells[11].textContent + " " + x.cells[13].textContent)));
await p.screenshot({ path: out + "/after-edit.png" });
// F2 and Escape
await p.click("#search"); await p.click("body", { offset: { x: 5, y: 880 } });
await p.keyboard.press("F2"); console.log("F2 opens:", await vis("#editbg"));
await p.screenshot({ path: out + "/edit-dialog.png" });
await p.keyboard.press("Escape"); console.log("Esc closes:", !(await vis("#editbg")));
// deleting
const n0 = await p.evaluate(() => log.length);
await p.click("#rows tr:nth-child(3)");
const victim = await p.$eval("#rows tr:nth-child(3)", r => r.cells[2].textContent);
await p.keyboard.press("Delete");
const cancelFocus = await p.evaluate(() => document.activeElement.id);
const q5 = await uiDlg();
console.log("delete", victim, ":", n0, "→", await p.evaluate(() => log.length), "| question:", q5, "| default focus on:", cancelFocus);
console.log("page errors:", errors.length ? errors : "none");
await b.close();
