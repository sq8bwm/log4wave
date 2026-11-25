// emisje ADIF: tabela ze specyfikacji (ta sama w interfejsie i w Rust), ustawienia z filtrem, edycja z listami
// emisja → podrodzaj, stare nazwy (PSK31 jako MODE), wartości spoza ADIF, zmiana masowa, zapis z paska radia
import { createRequire } from "module";
import fs from "fs";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(`file://${ROOT}/makieta/index.html`);
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

console.log("tabela:");
const js = JSON.parse(fs.readFileSync(`${ROOT}/makieta/adif/emisje.js`, "utf8").replace(/^[\s\S]*?window\.ADIF_MODES = /, "").replace(/;\s*$/, ""));
const rs = JSON.parse(fs.readFileSync(`${ROOT}/aplikacja/src-tauri/src/adif_modes.json`, "utf8"));
ok(JSON.stringify(js) === JSON.stringify(rs), `interfejs i Rust mają tę samą tabelę (ADIF ${js.version}, ${js.modes.length} emisji)`);
const pairs = await p.evaluate(() => ["LSB", "USB", "FT4", "FT8", "JS8", "PSK31", "DMR", "VARA HF", "CW", "SSB"].map(m => m + "→" + adifMode(m).filter(Boolean).join("/")).join(" "));
ok(pairs === "LSB→SSB/LSB USB→SSB/USB FT4→MFSK/FT4 FT8→FT8 JS8→MFSK/JS8 PSK31→PSK/PSK31 DMR→DIGITALVOICE/DMR VARA HF→DYNAMIC/VARA HF CW→CW SSB→SSB", pairs);

console.log("ustawienia:");
await p.click("#setbtn"); await p.click('#setnav button[data-sec="modes"]');
ok(await p.$$eval("#setmenu .mrow", r => r.length) === 49, "emisje pogrupowane: 49 grup");
await p.type("#modefilter", "vara"); await sleep(50);
ok(await p.$$eval("#setmenu .mrow:not([hidden])", r => r.map(x => x.dataset.m).join()) === "DYNAMIC", "filtr „vara” → tylko DYNAMIC");
ok(await p.evaluate(() => document.activeElement.id) === "modefilter", "kursor zostaje w polu filtra");
await p.$eval("#modefilter", e => { e.value = ""; e.dispatchEvent(new Event("input", { bubbles: true })); });
await p.click('#setmenu input[data-mode="JS8"]'); await p.click('#setmenu input[data-mode="DMR"]'); await sleep(50);
await p.click("#setclose");
await p.click("#catmode"); await sleep(100);
const radio = await p.$$eval("#mmode option", o => o.map(x => x.value));
ok(radio.includes("JS8") && radio.includes("DMR") && radio.includes("LSB"), "pasek radia: " + radio.join(","));

console.log("zapis z paska radia:");
await p.select("#mband", "20m"); await p.select("#mmode", "JS8");
await p.click("#call"); await p.type("#call", "TE5TJS"); await p.keyboard.press("Enter"); await sleep(200);
const saved = await p.evaluate(() => { const q = log.find(x => x.callsign === "TE5TJS"); return q.mode + "/" + q.submode; });
ok(saved === "MFSK/JS8", "JS8 zapisane jako " + saved);
ok(await p.$$eval("#rows tr:first-child td", t => t[4].textContent) === "MFSK/JS8", "w logu: MFSK/JS8");
await p.click("#catmode");

console.log("edycja:");
const edit = async (mode, submode) => { const id = await p.evaluate((m, s) => { const q = log.find(x => x.callsign === "TE5TJS"); q.mode = m; q.submode = s; return q._id; }, mode, submode);
  await p.evaluate(id => openEdit(id), id); await sleep(80); };
const sels = () => p.evaluate(() => [$("e_mode").value, $("e_submode").value, [...$("e_submode").options].map(o => o.value).join(","), $("e_note").textContent]);
await edit("SSB", "LSB");
let s = await sels();
ok(s[0] === "SSB" && s[1] === "LSB" && s[2] === ",LSB,USB", "SSB/LSB: emisja SSB, podrodzaje —,LSB,USB");
await p.select("#e_mode", "FT8"); s = await sels();
ok(s[0] === "FT8" && s[1] === "" && s[2] === "", "zmiana na FT8: podrodzaj tylko „—”");
await p.select("#e_mode", "MFSK"); await p.select("#e_submode", "FT4"); await p.click("#e_save"); await sleep(100);
ok(await p.evaluate(() => { const q = log.find(x => x.callsign === "TE5TJS"); return q.mode + "/" + q.submode; }) === "MFSK/FT4", "zapis MFSK/FT4");
await edit("PSK31", "");
s = await sels();
ok(s[0] === "PSK" && s[1] === "PSK31" && s[3].includes("PSK31") && s[3].includes("PSK/PSK31"), "stara nazwa PSK31: proponowane PSK/PSK31 — „" + s[3] + "”");
await p.keyboard.press("Escape");
ok(await p.evaluate(() => log.find(x => x.callsign === "TE5TJS").mode) === "PSK31", "bez „Zapisz” dane bez zmian");
await edit("XYZ", "ABC");
s = await sels();
const lab = await p.evaluate(() => [$("e_mode").selectedOptions[0].textContent, $("e_submode").selectedOptions[0].textContent].join(" | "));
ok(s[0] === "XYZ" && s[1] === "ABC" && lab.includes("⚠ spoza ADIF"), "wartość spoza ADIF zostaje, oznaczona: " + lab);
await p.click("#e_save"); await sleep(100);
ok(await p.evaluate(() => { const q = log.find(x => x.callsign === "TE5TJS"); return q.mode + "/" + q.submode; }) === "XYZ/ABC", "zapis bez zmiany zostawia XYZ/ABC");

console.log("zmiana masowa:");
await p.evaluate(() => { const ids = log.slice(0, 3).map(q => q._id); sel.clear(); ids.forEach(i => sel.add(i)); showSelBar(); openBulk(); });
await p.select("#b_field", "emis"); await sleep(50);
const opts = await p.$$eval("#b_val option", o => o.map(x => x.value));
ok(opts.includes("FT4") && opts.includes("LSB") && !opts.includes("PSK63"), "lista emisji w zmianie masowej = używane: " + opts.join(","));
await p.select("#b_val", "FT4"); await p.click("#b_apply"); await sleep(100);
const bulk = await p.evaluate(() => log.slice(0, 3).map(q => q.mode + "/" + q.submode).join(" "));
ok(bulk === "MFSK/FT4 MFSK/FT4 MFSK/FT4", "trzy łączności → " + bulk);

await p.evaluate(() => { localStorage.removeItem("makieta-emisje"); });
console.log(fails ? `NIEUDANE: ${fails}` : "wszystko zgodne");
console.log("błędy strony:", errors.length || fails ? [...errors, ...(fails ? [`nieudane sprawdzenia: ${fails}`] : [])] : "brak");
await b.close();
