import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
// stara skórka bez kolorów etykiet (jak zapisana przed zmianą)
await p.evaluate(() => { localStorage.setItem("makieta-skorki", JSON.stringify({ Stara: { bg:"#101010", topbar:"#000000", panel:"#202020", panel2:"#303030", input:"#000000", text:"#ffffff", dim:"#bbbbbb", line:"#555555", row2:"#181818", hover:"#334455", accent:"#3388ff", hit:"#ffcc00", ok:"#00ff00", warn:"#ffaa00", bad:"#ff3333" } })); localStorage.setItem("makieta-skorka", "Stara"); });
await p.reload();
await p.type("#ref", "PL-1320 SPFF-0123 SP/BZ-001 EU-001 LLOTA:PL-0012L PL-131");
for (const skin of ["Stara", "Ciemna", "Kontrast (jak QLog)", "Jasna"]) {
  await p.click("#skinbtn"); await p.select("#skinpick", skin); await p.click("#call");
  const r = await p.evaluate(() => {
    const lum = c => { const scale = c.startsWith("color(") ? 1 : 255; const [r, g, b] = c.match(/[\d.]+/g).slice(0, 3).map(Number).map(v => { v /= scale; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }); return .2126 * r + .7152 * g + .0722 * b; };
    return [...document.querySelectorAll("#reftags .tag")].map(t => { const s = getComputedStyle(t); const a = lum(s.color), b = lum(s.backgroundColor);
      return t.querySelector("i").textContent + " " + ((Math.max(a, b) + .05) / (Math.min(a, b) + .05)).toFixed(1); }).join(" · ");
  });
  console.log(skin.padEnd(20), "| kontrast etykiet:", r);
  await p.screenshot({ path: `${out}/etykiety-${skin.split(" ")[0]}.png`, clip: { x: 0, y: 190, width: 780, height: 70 } });
}
console.log("edytor ma pola etykiet:", await (async () => { await p.click("#skinbtn"); return p.$$eval('#skinmenu input[data-v^="t"]', e => e.length); })());
console.log("błędy strony:", errors.length ? errors : "brak");
await p.evaluate(() => localStorage.clear()); await b.close();
