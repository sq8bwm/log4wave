// incremental filter: result matches full filtering when appending and deleting letters, changing the log and searching
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));   // the tests check Polish UI texts
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
const check = async label => {
  const r = await p.evaluate(() => {
    const frag = $("call").value.trim().toUpperCase(), s = $("search").value.trim().toUpperCase();
    const val = (q, f) => f === "call" ? q.callsign : f === "refs" ? refsText(q) : q[f];
    const full = log.filter(q => (!frag || q.callsign.toUpperCase().includes(frag)) && (!s || [...fields].some(f => String(val(q, f) ?? "").toUpperCase().includes(s))));
    return [filtered.length, full.length, filtered.every((q, i) => q === full[i])];
  });
  console.log(label.padEnd(34), "incremental", r[0], "| full", r[1], r[2] && r[0] === r[1] ? "✓" : "✗ MISMATCH");
};
for (const ch of "SP8SA") { await p.type("#call", ch); await check(`appending "${await p.$eval("#call", e => e.value)}"`); }
await p.keyboard.press("Backspace"); await p.keyboard.press("Backspace"); await check("deleting → \"" + await p.$eval("#call", e => e.value) + "\"");
await p.keyboard.press("Home"); await p.type("#call", "X"); await check("inserting at the start → \"" + await p.$eval("#call", e => e.value) + "\"");
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); }); await check("SP8 from scratch");
await p.click("#search"); for (const ch of "KRA") { await p.keyboard.type(ch); } await check("SP8 + search \"KRA\"");
await p.keyboard.press("Backspace"); await check("search → \"KR\"");
// log change: a saved QSO matching the filter must appear
await p.$eval("#search", e => { e.value = ""; e.dispatchEvent(new Event("input")); });
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); });
await p.$eval("#call", e => { e.value = "SP8ZZZ"; e.dispatchEvent(new Event("input")); });
await p.focus("#call"); await p.keyboard.press("Enter");
await p.$eval("#call", e => { e.value = "SP8"; e.dispatchEvent(new Event("input")); }); await check("after saving SP8ZZZ, filter \"SP8\"");
console.log("SP8ZZZ visible:", await p.evaluate(() => filtered.some(q => q.callsign === "SP8ZZZ")));
console.log("page errors:", errors.length ? errors : "none");
await b.close();
