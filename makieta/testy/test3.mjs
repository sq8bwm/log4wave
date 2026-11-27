import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const txt = s => p.$eval(s, e => e.textContent.replace(/\s+/g, " ").trim());
console.log("start:", await txt("#count"), "| tagi w logu:", await p.$$eval("#rows .tag", t => t.length));
// referencje
await p.type("#ref", "PL-1320 SPFF-0123 SP/BZ-001 EU-001 LLOTA:PL-0012L WCA:SP-00123 PL-131");
console.log("tagi pola:", await p.$$eval("#reftags .tag", t => t.map(x => x.textContent + (x.classList.contains("t-BAD") ? "(!)" : ""))));
await p.type("#call", "SP9ZZZ"); await p.focus("#call"); await p.keyboard.press("Enter");
console.log("zapis z błędną referencją zablokowany:", await txt("#count"));
await p.$eval("#ref", e => { e.value = e.value.replace(" WCA:SP-00123 PL-131", ""); e.dispatchEvent(new Event("input")); });
// lokalizacja aktywacji + dodatkowy znak
await p.select("#location", "19");
await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
console.log("cel:", await p.$eval("#extrabtn", e => e.title));
await p.focus("#call"); await p.keyboard.press("Enter");
console.log("po zapisie:", await txt("#count"));
console.log("nowe wiersze:", await p.$$eval("#rows tr", r => r.slice(0, 2).map(x => x.cells[2].textContent + " " + x.cells[7].textContent + " | " + x.cells[11].textContent)));
await p.screenshot({ path: out + "/v3.png" });
// lista dodatkowych znaków
await p.click("#extrabtn"); await p.screenshot({ path: out + "/v3-lista.png", clip: { x: 700, y: 0, width: 800, height: 220 } });
await p.click("#call");
// szerokość kolumny
const th = await p.$('th[data-k="name"] .grip'); const bb = await th.boundingBox();
const w0 = await p.$eval('th[data-k="name"]', e => e.offsetWidth);
await p.mouse.move(bb.x + 2, bb.y + 5); await p.mouse.down(); await p.mouse.move(bb.x + 102, bb.y + 5, { steps: 5 }); await p.mouse.up();
console.log("kolumna Imię:", w0, "→", await p.$eval('th[data-k="name"]', e => e.offsetWidth), "| zapamiętane:", await p.evaluate(() => JSON.parse(localStorage.getItem("makieta-kolumny")).name));
// wyszukiwanie po referencjach
await p.click("#fieldbtn"); /* domyślnie nie wszystkie (27.11): pierwsze kliknięcie — wszystkie, drugie — żadne */ await p.click('#fieldmenu input[data-f="__all"]'); await p.click('#fieldmenu input[data-f="__all"]'); await p.click('#fieldmenu input[data-f="refs"]'); await p.click("#search");
await p.keyboard.type("SPFF"); console.log('szukaj "SPFF" w Referencjach:', await txt("#filterinfo"));
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
