import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // the tests check Polish UI texts
await p.goto(new URL("../index.html", import.meta.url).href);
await p.type("#ref", "PL-1320 SPFF-0123 SP/BZ-001 EU-001 LLOTA:PL-0012L PL-131");
const files = [];
for (const skin of ["Ciemna", "Kontrast (jak QLog)", "Jasna"]) {
  await p.click("#skinbtn"); await p.select("#skinpick", skin); await p.click("#ref");
  const el = await p.$("#form"); const bb = await (await p.$("#reftags")).boundingBox();
  const f = `${out}/ref-tags-${skin.split(" ")[0]}.png`; await p.screenshot({ path: f, clip: { x: bb.x - 8, y: bb.y - 6, width: 760, height: bb.height + 12 } }); files.push(f);
}
console.log(files.join(" "));
await p.evaluate(() => localStorage.clear()); await b.close();
