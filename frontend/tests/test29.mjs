// ADIF modes: the table from the specification (the same in the UI and in Rust), settings with a filter, editing with
// mode → submode lists, old names (PSK31 as MODE), values outside ADIF, bulk change, saving from the radio bar
import { createRequire } from "module";
import fs from "fs";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(`file://${ROOT}/frontend/index.html`);
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

console.log("table:");
const js = JSON.parse(fs.readFileSync(`${ROOT}/frontend/adif/modes.js`, "utf8").replace(/^[\s\S]*?window\.ADIF_MODES = /, "").replace(/;\s*$/, ""));
const rs = JSON.parse(fs.readFileSync(`${ROOT}/app/src-tauri/src/adif_modes.json`, "utf8"));
ok(JSON.stringify(js) === JSON.stringify(rs), `the UI and Rust have the same table (ADIF ${js.version}, ${js.modes.length} modes)`);
const pairs = await p.evaluate(() => ["LSB", "USB", "FT4", "FT8", "JS8", "PSK31", "DMR", "VARA HF", "CW", "SSB"].map(m => m + "→" + adifMode(m).filter(Boolean).join("/")).join(" "));
ok(pairs === "LSB→SSB/LSB USB→SSB/USB FT4→MFSK/FT4 FT8→FT8 JS8→MFSK/JS8 PSK31→PSK/PSK31 DMR→DIGITALVOICE/DMR VARA HF→DYNAMIC/VARA HF CW→CW SSB→SSB", pairs);

console.log("settings:");
await p.click("#setbtn"); await p.click('#setnav button[data-sec="modes"]');
ok(await p.$$eval("#setmenu .mrow", r => r.length) === 49, "modes grouped: 49 groups");
await p.type("#modefilter", "vara"); await sleep(50);
ok(await p.$$eval("#setmenu .mrow:not([hidden])", r => r.map(x => x.dataset.m).join()) === "DYNAMIC", "filter \"vara\" → only DYNAMIC");
ok(await p.evaluate(() => document.activeElement.id) === "modefilter", "the cursor stays in the filter field");
await p.$eval("#modefilter", e => { e.value = ""; e.dispatchEvent(new Event("input", { bubbles: true })); });
await p.click('#setmenu input[data-mode="JS8"]'); await p.click('#setmenu input[data-mode="DMR"]'); await sleep(50);
await p.click("#setclose");
await p.click("#catmode"); await sleep(100);
const radio = await p.$$eval("#mmode option", o => o.map(x => x.value));
ok(radio.includes("JS8") && radio.includes("DMR") && radio.includes("LSB"), "radio bar: " + radio.join(","));

console.log("saving from the radio bar:");
await p.select("#mband", "20m"); await p.select("#mmode", "JS8");
await p.click("#call"); await p.type("#call", "TE5TJS"); await p.keyboard.press("Enter"); await sleep(200);
const saved = await p.evaluate(() => { const q = log.find(x => x.callsign === "TE5TJS"); return q.mode + "/" + q.submode; });
ok(saved === "MFSK/JS8", "JS8 saved as " + saved);
ok(await p.$$eval("#rows tr:first-child td", t => t[4].textContent) === "MFSK/JS8", "in the log: MFSK/JS8");
await p.click("#catmode");

console.log("edit:");
const edit = async (mode, submode) => { const id = await p.evaluate((m, s) => { const q = log.find(x => x.callsign === "TE5TJS"); q.mode = m; q.submode = s; return q._id; }, mode, submode);
  await p.evaluate(id => openEdit(id), id); await sleep(80); };
const sels = () => p.evaluate(() => [$("e_mode").value, $("e_submode").value, [...$("e_submode").options].map(o => o.value).join(","), $("e_note").textContent]);
await edit("SSB", "LSB");
let s = await sels();
ok(s[0] === "SSB" && s[1] === "LSB" && s[2] === ",LSB,USB", "SSB/LSB: mode SSB, submodes —,LSB,USB");
await p.select("#e_mode", "FT8"); s = await sels();
ok(s[0] === "FT8" && s[1] === "" && s[2] === "", "change to FT8: submode only \"—\"");
await p.select("#e_mode", "MFSK"); await p.select("#e_submode", "FT4"); await p.click("#e_save"); await sleep(100);
ok(await p.evaluate(() => { const q = log.find(x => x.callsign === "TE5TJS"); return q.mode + "/" + q.submode; }) === "MFSK/FT4", "saved MFSK/FT4");
await edit("PSK31", "");
s = await sels();
ok(s[0] === "PSK" && s[1] === "PSK31" && s[3].includes("PSK31") && s[3].includes("PSK/PSK31"), "old name PSK31: PSK/PSK31 suggested — \"" + s[3] + "\"");
await p.keyboard.press("Escape");
ok(await p.evaluate(() => log.find(x => x.callsign === "TE5TJS").mode) === "PSK31", "without \"Zapisz\" the data is unchanged");
await edit("XYZ", "ABC");
s = await sels();
const lab = await p.evaluate(() => [$("e_mode").selectedOptions[0].textContent, $("e_submode").selectedOptions[0].textContent].join(" | "));
ok(s[0] === "XYZ" && s[1] === "ABC" && lab.includes("⚠ spoza ADIF"), "a value outside ADIF stays, marked: " + lab);
await p.click("#e_save"); await sleep(100);
ok(await p.evaluate(() => { const q = log.find(x => x.callsign === "TE5TJS"); return q.mode + "/" + q.submode; }) === "XYZ/ABC", "saving without changes keeps XYZ/ABC");

console.log("bulk change:");
await p.evaluate(() => { const ids = log.slice(0, 3).map(q => q._id); sel.clear(); ids.forEach(i => sel.add(i)); showSelBar(); openBulk(); });
await p.select("#b_field", "emis"); await sleep(50);
const opts = await p.$$eval("#b_val option", o => o.map(x => x.value));
ok(opts.includes("FT4") && opts.includes("LSB") && !opts.includes("PSK63"), "mode list in the bulk change = used modes: " + opts.join(","));
await p.select("#b_val", "FT4"); await p.click("#b_apply"); await sleep(100);
const bulk = await p.evaluate(() => log.slice(0, 3).map(q => q.mode + "/" + q.submode).join(" "));
ok(bulk === "MFSK/FT4 MFSK/FT4 MFSK/FT4", "three QSOs → " + bulk);

await p.evaluate(() => { localStorage.removeItem("makieta-emisje"); });
console.log(fails ? `FAILED: ${fails}` : "all as expected");
console.log("page errors:", errors.length || fails ? [...errors, ...(fails ? [`failed checks: ${fails}`] : [])] : "none");
await b.close();
