import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const out = (process.argv[2] || "/tmp");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
for (const skin of ["Jasna", "Kontrast (jak QLog)", "Ciemna"]) {
  await p.click("#skinbtn"); await p.select("#skinpick", skin); await p.click("#call");
  await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
  await p.keyboard.type("SP8SAN"); await p.keyboard.press("Enter");
  // kontrast: tekst klawisza vs jego tło, tekst przycisku vs tło
  const c = await p.evaluate(() => {
    const lum = c => { const [r, g, b] = c.match(/\d+/g).map(Number).map(v => { v /= 255; return v <= .03928 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4; }); return .2126 * r + .7152 * g + .0722 * b; };
    const ratio = el => { const s = getComputedStyle(el); const a = lum(s.color), b = lum(s.backgroundColor); return ((Math.max(a, b) + .05) / (Math.min(a, b) + .05)).toFixed(1); };
    return { kbd: ratio(document.querySelector("#helpbox kbd")), plus: ratio(document.querySelector("#extrabtn")) };
  });
  console.log(skin, "| kontrast klawisza:", c.kbd, "| przycisku z liczbą:", c.plus);
  await p.screenshot({ path: `${out}/skorka-${skin.split(" ")[0]}.png`, clip: { x: 0, y: 0, width: 1500, height: 520 } });
  await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control");
}
console.log("błędy strony:", errors.length ? errors : "brak");
await p.evaluate(() => localStorage.clear()); await b.close();
