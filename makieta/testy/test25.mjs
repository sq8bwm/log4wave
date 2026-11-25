// filtr przyrostowy: wynik zgodny z pełnym filtrowaniem przy dopisywaniu, kasowaniu liter, zmianie logu i wyszukiwaniu
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // testy sprawdzają polskie teksty
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const check = async label => {
  const r = await p.evaluate(() => {
    const frag = $("call").value.trim().toUpperCase(), s = $("search").value.trim().toUpperCase();
    const val = (q, f) => f === "call" ? q.callsign : f === "refs" ? refsText(q) : q[f];
    const full = log.filter(q => (!frag || q.callsign.toUpperCase().includes(frag)) && (!s || [...fields].some(f => String(val(q, f) ?? "").toUpperCase().includes(s))));
    return [filtered.length, full.length, filtered.every((q, i) => q === full[i])];
  });
  console.log(label.padEnd(34), "przyrostowy", r[0], "| pełny", r[1], r[2] && r[0] === r[1] ? "✓" : "✗ RÓŻNICA");
};
for (const ch of "SP8SA") { await p.type("#call", ch); await check(`dopisywanie „${await p.$eval("#call", e => e.value)}”`); }
await p.keyboard.press("Backspace"); await p.keyboard.press("Backspace"); await check("kasowanie → „" + await p.$eval("#call", e => e.value) + "”");
await p.keyboard.press("Home"); await p.type("#call", "X"); await check("wstawienie na początku → „" + await p.$eval("#call", e => e.value) + "”");
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); }); await check("SP8 od nowa");
await p.click("#search"); for (const ch of "KRA") { await p.keyboard.type(ch); } await check("SP8 + szukaj „KRA”");
await p.keyboard.press("Backspace"); await check("szukaj → „KR”");
// zmiana logu: zapis łączności pasującej do filtra musi się pojawić
await p.$eval("#search", e => { e.value = ""; e.dispatchEvent(new Event("input")); });
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); });
await p.$eval("#call", e => { e.value = "SP8ZZZ"; e.dispatchEvent(new Event("input")); });
await p.focus("#call"); await p.keyboard.press("Enter");
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); }); await check("po zapisie SP8ZZZ, filtr „SP8”");
console.log("SP8ZZZ widoczna:", await p.evaluate(() => filtered.some(q => q.callsign === "SP8ZZZ")));
console.log("błędy strony:", errors.length ? errors : "brak");
await b.close();
