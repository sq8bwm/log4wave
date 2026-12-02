// appearance: fonts (CSS variables, saving, detecting a missing font) and whether at the minimum 1200 × 600 window nothing
// overflows the fields or the window — for the default and several wider system fonts
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1200, height: 600 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

// fill the form with the longest typical values and list the overflows
const fill = () => p.evaluate(() => {
  const set = (id, v) => { const e = document.getElementById(id); e.value = v; };
  set("call", "SP9ABC/QRP"); set("rs", "599"); set("rr", "599"); set("name", "Krzysztof"); set("qth", "Kędzierzyn-Koźle"); set("grid", "KO11BB44");
  set("ref", "PL-1320 SPFF-0123"); set("comment", "test"); render(); showInfo();
});
const overflow = () => p.evaluate(() => {
  const W = innerWidth, bad = [];
  if (document.documentElement.scrollWidth > W) bad.push(`page wider than the window (${document.documentElement.scrollWidth})`);
  if (document.documentElement.scrollHeight > innerHeight) bad.push(`page taller than the window (${document.documentElement.scrollHeight})`);
  for (const e of document.querySelectorAll("#top *, #middle *, #searchbar *, #status *")) {
    if (!e.offsetParent || e.closest("datalist, select option, .menu")) continue;
    const r = e.getBoundingClientRect(); if (r.width === 0) continue;
    if (r.right > W + 1) bad.push(`${e.id || e.tagName.toLowerCase()} outside the window (${Math.round(r.right)})`);
    if ((e.tagName === "INPUT" && e.type !== "checkbox") && e.value && e.scrollWidth > e.clientWidth + 1) bad.push(`${e.id}: value clipped ("${e.value}")`);
  }
  const top = document.getElementById("top").getBoundingClientRect().height, st = document.getElementById("status").getBoundingClientRect(),
        lw = document.getElementById("logwrap").getBoundingClientRect();
  if (st.top < lw.bottom - 1) bad.push("status bar overlaps the log");
  return { bad: [...new Set(bad)], top: Math.round(top) };
});

console.log("fonts:");
const def = await p.evaluate(() => { const c = getComputedStyle(document.getElementById("call")), f = getComputedStyle(document.getElementById("freq"));
  return { body: getComputedStyle(document.body).fontFamily, call: c.fontFamily, callSize: c.fontSize, callW: c.fontWeight, freq: f.fontFamily, freqSize: f.fontSize,
           mono: getComputedStyle(document.documentElement).getPropertyValue("--font-mono").trim() }; });
ok(def.body.startsWith('"Noto Sans"'), "default text: " + def.body);
ok(def.call.startsWith('"DejaVu Sans Mono"') && def.callSize === "30px" && def.callW === "600" && def.freq.startsWith('"DejaVu Sans Mono"') && def.freqSize === "22px",
   `default callsign and frequency: ${def.call} ${def.callSize} ${def.callW}, ${def.freq} ${def.freqSize} (--font-mono = ${def.mono})`);
ok(await p.evaluate(() => fontAvailable("DejaVu Sans") && !fontAvailable("Nonexistent Font XYZ")), "detection: DejaVu Sans present, the made-up one absent");
await p.click("#setbtn");
await p.$eval("#fontui", e => { e.value = "Nonexistent Font XYZ"; e.dispatchEvent(new Event("change", { bubbles: true })); });
ok((await p.$eval("#fontnote", e => e.textContent)).includes("Nie ma w systemie"), "missing font reported: " + await p.$eval("#fontnote", e => e.textContent));
await p.$eval("#fontui", e => { e.value = "DejaVu Sans"; e.dispatchEvent(new Event("change", { bubbles: true })); });
await p.$eval("#fontmono", e => { e.value = "Liberation Mono"; e.dispatchEvent(new Event("change", { bubbles: true })); });
await p.click("#setclose"); await p.reload(); await sleep(300);
const ff = await p.evaluate(() => [getComputedStyle(document.body).fontFamily, getComputedStyle(document.getElementById("call")).fontFamily]);
ok(ff[0].startsWith('"DejaVu Sans"') && ff[1].startsWith('"Liberation Mono"'), "after reload: " + ff.join(" | "));

console.log("minimum window 1200 × 600:");
const combos = [[null, null], ["DejaVu Sans", null], ["Liberation Sans", null], ["FreeSans", null], [null, "Liberation Mono"],
  [null, "FreeMono"], [null, "JetBrains Mono"], [null, "Courier New"], ["DejaVu Sans", "JetBrains Mono"]];
for (const [ui, mono] of combos) {
  await p.evaluate((ui, mono) => { fonts = { ui: ui || "", mono: mono || "" }; applyFonts(); }, ui, mono);
  await fill(); await sleep(100);
  const o = await overflow();
  const label = `${ui || "Noto Sans"} + ${mono || "DejaVu Sans Mono"}`;
  ok(o.bad.length === 0, `${label}: ${o.bad.length ? o.bad.join("; ") : "fits"} (top bar ${o.top} px)`);
}
// detector control: text enlarged to 22 px must overflow (otherwise "fits" means nothing);
// the top bar wraps, so wrapping is turned off in the control to make sure the overflow happens
await p.evaluate(() => { fonts = {}; applyFonts(); document.body.style.fontSize = "22px"; $("top").style.flexWrap = "nowrap"; }); await fill(); await sleep(100);
const ctl = await overflow();
ok(ctl.bad.length > 0, `control: at 22 px the detector reports ${ctl.bad.length} problems, e.g. ${ctl.bad.slice(0, 2).join("; ")}`);
await p.evaluate(() => { document.body.style.fontSize = ""; localStorage.removeItem("makieta-czcionki"); });

console.log(fails ? `FAILED: ${fails}` : "all as expected");
console.log("page errors:", errors.length || fails ? [...errors, ...(fails ? [`failed checks: ${fails}`] : [])] : "none");
await b.close();
