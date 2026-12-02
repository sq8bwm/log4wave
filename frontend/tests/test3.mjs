import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("log4wave-lang", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const txt = s => p.$eval(s, e => e.textContent.replace(/\s+/g, " ").trim());
console.log("start:", await txt("#count"), "| tags in the log:", await p.$$eval("#rows .tag", t => t.length));
// references
await p.type("#ref", "PL-1320 SPFF-0123 SP/BZ-001 EU-001 LLOTA:PL-0012L WCA:SP-00123 PL-131");
console.log("field tags:", await p.$$eval("#reftags .tag", t => t.map(x => x.textContent + (x.classList.contains("t-BAD") ? "(!)" : ""))));
await p.type("#call", "SP9ZZZ"); await p.focus("#call"); await p.keyboard.press("Enter");
console.log("save with an invalid reference blocked:", await txt("#count"));
await p.$eval("#ref", e => { e.value = e.value.replace(" WCA:SP-00123 PL-131", ""); e.dispatchEvent(new Event("input")); });
// activation location + extra callsign
await p.select("#location", "19");
await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
console.log("target:", await p.$eval("#extrabtn", e => e.title));
await p.focus("#call"); await p.keyboard.press("Enter");
console.log("after save:", await txt("#count"));
console.log("new rows:", await p.$$eval("#rows tr", r => r.slice(0, 2).map(x => x.cells[2].textContent + " " + x.cells[7].textContent + " | " + x.cells[11].textContent)));
await p.screenshot({ path: out + "/v3.png" });
// extra callsign list
await p.click("#extrabtn"); await p.screenshot({ path: out + "/v3-list.png", clip: { x: 700, y: 0, width: 800, height: 220 } });
await p.click("#call");
// column width
const th = await p.$('th[data-k="name"] .grip'); const bb = await th.boundingBox();
const w0 = await p.$eval('th[data-k="name"]', e => e.offsetWidth);
await p.mouse.move(bb.x + 2, bb.y + 5); await p.mouse.down(); await p.mouse.move(bb.x + 102, bb.y + 5, { steps: 5 }); await p.mouse.up();
console.log("Name column:", w0, "→", await p.$eval('th[data-k="name"]', e => e.offsetWidth), "| stored:", await p.evaluate(() => JSON.parse(localStorage.getItem("log4wave-columns")).name));
// search by references
await p.click("#fieldbtn"); /* not all selected by default: first click selects all, second selects none */ await p.click('#fieldmenu input[data-f="__all"]'); await p.click('#fieldmenu input[data-f="__all"]'); await p.click('#fieldmenu input[data-f="refs"]'); await p.click("#search");
await p.keyboard.type("SPFF"); console.log('search "SPFF" in References:', await txt("#filterinfo"));
console.log("page errors:", errors.length ? errors : "none");
await b.close();
