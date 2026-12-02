// empty database (first run): no locations = no profile. The UI must not crash (there was a TypeError on
// LOCATIONS[profile].find); saving a QSO must explain where to get a profile from and must not lose the form.
// Two variants: A — a completely empty database (0 QSOs, 0 locations), B — QSOs without locations.
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

async function open(emptyLog, lang = "pl") {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(l => { localStorage.setItem("makieta-jezyk", l); window.LOCS = []; }, lang);   // like list_locations on an empty database
  if (emptyLog) {   // data.js replaced with an empty log (like list_qsos on an empty database)
    await p.setRequestInterception(true);
    p.on("request", r => r.url().endsWith("/data.js") ? r.respond({ status: 200, contentType: "text/javascript", body: "const QSOS = [];" }) : r.continue());
  }
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/frontend/index.html`); await sleep(300);
  return { p, errors };
}

for (const [name, emptyLog] of [["A: empty database", true], ["B: QSOs without locations", false]]) {
  console.log(name + ":");
  const { p, errors } = await open(emptyLog);
  const n = await p.evaluate(() => log.length);
  ok(emptyLog ? n === 0 : n > 0, `QSOs in the log: ${n}`);
  ok(await p.evaluate(() => typeof render === "function" && profile === null && PROFILES.length === 0), "app.js loaded completely, profile = none");
  const bar = await p.evaluate(() => ({ prof: $("profile").value, pd: $("profile").disabled, ld: $("location").disabled, xd: $("extrabtn").disabled,
    border: getComputedStyle($("profile")).borderColor, warn: getComputedStyle(document.documentElement).getPropertyValue("--warn").trim() }));
  ok(bar.prof === "brak znaku" && bar.pd && bar.ld && bar.xd, `bar: "${bar.prof}", profile/location/+ disabled`);
  ok(await p.evaluate(() => /Brak znaku/.test($("map").innerText)), "map panel: no profile (not \"location without a locator\")");
  ok(bar.border !== "" && bar.border.replace(/\s/g, "") !== "rgb(0,0,0)", `profile border highlighted (${bar.border}, --warn ${bar.warn})`);

  // typing and Enter → dialog with an explanation, nothing saved, the form stays
  await p.click("#call"); await p.type("#call", "TE5TPU"); await p.type("#name", "Test"); await p.keyboard.press("Enter"); await sleep(150);
  const dlg = await p.evaluate(() => document.getElementById("uidlg")?.innerText || "");
  ok(/Brak znaku/.test(dlg) && /--import-qlog/.test(dlg) && /--add-account/.test(dlg), "Enter → \"no profile\" dialog with the way to a profile");
  ok(await p.evaluate(n0 => log.length === n0 && !log.some(q => q.callsign === "TE5TPU"), n), "nothing saved");
  await p.keyboard.press("Escape"); await sleep(100);
  ok(await p.evaluate(() => !document.getElementById("uidlg") && $("call").value === "TE5TPU" && $("name").value === "Test"), "Esc closes the dialog, the form stays filled in");

  // second time → "Ustawienia → Profile" opens the right section with a description
  await p.click("#call"); await p.keyboard.press("Enter"); await sleep(150);
  await p.click("#uidlg-ok"); await sleep(150);
  const set = await p.evaluate(() => ({ open: !$("setbg").hidden, sec: setSec, txt: $("setmenu").innerText }));
  ok(set.open && set.sec === "profiles" && /Brak znaków/.test(set.txt), `the button opens Settings → Profiles (${set.sec}) with a description`);
  await p.keyboard.press("Escape"); await sleep(100);

  // shortcuts and switching that touch the profile
  await p.click("#call"); await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control"); await sleep(50);
  ok(await p.evaluate(() => $("extrabtn").textContent === "+"), "Ctrl+1 without profiles does nothing");
  if (!emptyLog) {   // click on a row (panel, distance from my locator — none) and editing an entry
    await p.evaluate(() => { $("call").value = ""; render(); });
    const box = await (await p.$("#rows tr")).boundingBox();
    await p.mouse.click(box.x + 60, box.y + box.height / 2, { clickCount: 1 }); await sleep(50);
    await p.mouse.click(box.x + 60, box.y + box.height / 2, { clickCount: 2 }); await sleep(200);
    ok(await p.evaluate(() => !$("editbg").hidden && $("e_st").options.length > 0), "double click opens the edit dialog (station callsign from the entry)");
    await p.keyboard.press("Escape");
  }
  ok(errors.length === 0, "no JS errors" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("in English:");
{
  const { p, errors } = await open(true, "en");
  ok(await p.evaluate(() => $("profile").value) === "no callsign", "bar: \"no callsign\"");
  await p.click("#call"); await p.type("#call", "TE5TPU"); await p.keyboard.press("Enter"); await sleep(150);
  const dlg = await p.evaluate(() => document.getElementById("uidlg")?.innerText || "");
  ok(/No station callsign/.test(dlg) && !/[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/.test(dlg), "dialog in English, no Polish letters");
  ok(errors.length === 0, "no JS errors" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}
await b.close();
console.log(fails ? `FAILED: ${fails}` : "all OK");
process.exit(fails ? 1 : 0);
