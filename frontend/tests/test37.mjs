// Radio bar menu (right-click on the radio bar) — fake backend (window.__TAURI__): only what works right now
// (reconnect, disconnect for a while / connect, radio power), copying the frequency, a spot on the radio's frequency,
// recent frequencies (places where the radio stayed ≥ 10 s, with the radio's mode), knob step, CAT / manual, settings;
// the browser mock-up without a backend. The CAT thread (Reconnect) is tested in Rust and in the app with rigctld.
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

function fake(cfg) {
  localStorage.setItem("log4wave-lang", cfg.lang || "pl");
  localStorage.removeItem("log4wave-qsy");
  if (cfg.mockup) return;
  const F = window.FAKE = { calls: [], listeners: {} };
  const h = {
    system_locale: () => "pl-PL", list_fonts: () => ({ all: [], mono: [] }), js_log: () => null, set_ui_zoom: () => null, set_ui_lang: () => null,
    list_locations: () => [{ id: 5, callsign: "SQ8BWM", name: "Dom", grid: "KO11BB", active: true, refs: [], qsos: 1 }],
    list_qsos: () => [], list_accounts: () => [], sync_running: () => false, list_pending: () => [],
    backup_list: () => ({ dir: "/k", db: "/k/log.sqlite", items: [] }), open_url: () => null, knob_config: () => null, cached_grids: () => ({}),
    cat_config: () => null, cat_reconnect: () => null, cat_set_freq: () => null, cat_set_mode: () => null, cat_set_power: () => null,
    cat_set_powerstat: () => null, cat_set_ptt: a => { setTimeout(() => F.emit("cat", { type: "ptt", on: a.on, ok: true }), 10); return null; }, cat_models: () => [], cat_ports: () => [],
    udp_config: () => null, udp_out_config: () => null, dxc_config: () => null, dxc_send: () => null, lookup_call: () => null,
    map_tile: () => Promise.reject("no tiles"), sync_start: () => null,
  };
  F.emit = (name, p) => (F.listeners[name] || []).forEach(cb => cb({ payload: p }));
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => { F.calls.push([cmd, JSON.parse(JSON.stringify(args || {}))]); return h[cmd] ? Promise.resolve(h[cmd](args || {})) : Promise.reject("no such command " + cmd); } },
    event: { listen: (name, cb) => { (F.listeners[name] ??= []).push(cb); return Promise.resolve(() => {}); } },
  };
}

async function open(cfg = {}) {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(fake, cfg);
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/frontend/index.html`); await sleep(500);
  return { p, errors };
}
const calls = (p, cmd) => p.evaluate(c => window.FAKE.calls.filter(x => x[0] === c).map(x => x[1]), cmd);
const state = (p, hz, mode) => p.evaluate((hz, mode) => window.FAKE.emit("cat", { type: "state", connected: true, freq_hz: hz, mode, passband: 2400, power_w: 50, rig: "Icom IC-7300" }), hz, mode);
// opens the menu with a right-click on an element of the radio bar; returns the rows (text, heading?)
async function menu(p, sel = "#knob") {
  await p.evaluate(() => document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true })));   // closes an open menu
  await p.click(sel, { button: "right" }); await sleep(100);
  return p.evaluate(() => [...document.querySelectorAll("#ctxmenu > *")].map(d => d.tagName === "HR" ? "-" : (d.classList.contains("hdr") ? "# " : "") + d.textContent.trim()));
}
const pick = (p, re) => p.evaluate(src => { const d = [...document.querySelectorAll("#ctxmenu div")].find(x => new RegExp(src).test(x.textContent)); if (d) d.click(); return !!d; }, re.source);

console.log("radio bar menu (Polish):");
{
  const { p, errors } = await open();
  await state(p, 14074000, "PKTUSB"); await sleep(100);
  let m = await menu(p);
  ok(m[0] === "Połącz ponownie z radiem" && m[1] === "Rozłącz radio na chwilę (dla innego programu)" && m[2] === "-", `connection first: ${m.slice(0, 3).join(" | ")}`);
  ok(m.includes("Kopiuj częstotliwość 14.074") && !m.some(x => /Zgłoś spot/.test(x)), "copy the frequency; no spot without the cluster");
  ok(!m.some(x => /Ostatnie/.test(x)), "no recent frequencies yet — no heading");
  ok(m.includes("# Krok pokrętła") && m.includes("✓ 100 Hz") && m.includes("1 kHz") && m.at(-2) === "Wpisuj ręcznie (bez CAT)" && m.at(-1) === "Ustawienia radia…",
     `knob step with the current one ticked, CAT / manual, settings (${m.slice(-7).join(" | ")})`);
  ok(!m.some(x => /radio…$|Włącz radio/.test(x) && /Wyłącz|Włącz/.test(x)), "no power item while the radio's power state is unknown");
  ok(m[0] !== "-" && m.at(-1) !== "-" && !m.some((x, i) => x === "-" && m[i + 1] === "-"), "no separators at the ends or doubled");
  // the menu also opens on the frequency, the dial and the knob step
  ok((await menu(p, "#freq")).includes("Kopiuj częstotliwość 14.074") && (await menu(p, "#rband")).length === m.length, "the same menu on the frequency and the band");

  // copy
  await p.evaluate(() => { window.__copied = []; window.copyText = s => window.__copied.push(s); });
  await menu(p); await pick(p, /^Kopiuj częstotliwość/); await sleep(50);
  ok(JSON.stringify(await p.evaluate(() => window.__copied)) === '["14.074"]' && !(await p.$("#ctxmenu")), "copied 14.074, menu closed");

  // reconnect
  await menu(p); await pick(p, /^Połącz ponownie/); await sleep(100);
  ok((await calls(p, "cat_reconnect")).length === 1, "Połącz ponownie → cat_reconnect");
  ok(await p.evaluate(() => manual && $("catdot").className === "dot lost"), "until the next read: no connection, values entered manually (no stale frequency)");
  await state(p, 14074000, "PKTUSB"); await sleep(100);
  ok(await p.evaluate(() => !manual && $("catdot").className === "dot"), "after a read — from the radio again");

  // disconnect for a while
  const n0 = (await calls(p, "cat_config")).length;
  await menu(p); await pick(p, /^Rozłącz radio/); await sleep(100);
  const c1 = (await calls(p, "cat_config")).slice(n0);
  ok(c1.length === 1 && c1[0].cfg.enabled === false && JSON.parse(await p.evaluate(() => localStorage.getItem("log4wave-cat") || "{}")).enabled !== false,
     "Rozłącz → cat_config with CAT off, the saved settings unchanged");
  ok(await p.evaluate(() => $("rrig").textContent === "radio rozłączone" && /rozłączony na chwilę/.test($("catdot").title)), "bar: \"radio rozłączone\", the dot says how to connect");
  m = await menu(p);
  ok(m[0] === "Połącz z radiem" && !m.includes("Połącz ponownie z radiem") && !m.includes("Wpisuj ręcznie (bez CAT)") && !m.includes("Dane z radia (CAT)"), `disconnected: only "Połącz z radiem" (${m.join(" | ")})`);
  await pick(p, /^Połącz z radiem/); await sleep(100);
  ok((await calls(p, "cat_config")).at(-1).cfg.enabled === true && await p.evaluate(() => !catPaused), "Połącz z radiem → cat_config with CAT on");
  await state(p, 14074000, "PKTUSB"); await sleep(100);

  // radio power — like the ⏻ button (switching off asks first)
  await p.evaluate(() => window.FAKE.emit("cat", { type: "power", on: true })); await sleep(50);
  m = await menu(p);
  ok(m.includes("Wyłącz radio…") && m.indexOf("Wyłącz radio…") < m.indexOf("-"), "radio on → \"Wyłącz radio…\" next to the connection items");
  await pick(p, /^Wyłącz radio/); await sleep(100);
  ok(await p.evaluate(() => !!document.querySelector(".dlg, #uidlg, [role=dialog]") || /Wyłączyć radio/.test(document.body.innerText)), "switching off asks first (the ⏻ dialog)");
  await p.keyboard.press("Escape"); await sleep(100);
  ok((await calls(p, "cat_set_powerstat")).length === 0, "cancelled — nothing sent");
  await p.evaluate(() => window.FAKE.emit("cat", { type: "power", on: false })); await sleep(50);
  await menu(p); await pick(p, /^Włącz radio/); await sleep(100);
  ok((await calls(p, "cat_set_powerstat")).at(-1)?.on === true, "radio off → \"Włącz radio\" → cat_set_powerstat on");

  // radio off (wfweb: \get_powerstat 0, the frequency from its memory): no changes go to the radio, only a hint
  ok(await p.evaluate(() => !$("pwroff").hidden && $("freq").classList.contains("off")), "radio off: frequency dimmed, \"radio wyłączone\" on the bar");
  const off0 = { f: (await calls(p, "cat_set_freq")).length, m: (await calls(p, "cat_set_mode")).length, w: (await calls(p, "cat_set_power")).length };
  await p.hover("#knob"); await p.mouse.wheel({ deltaY: -100 }); await sleep(100);
  ok((await calls(p, "cat_set_freq")).length === off0.f && await p.evaluate(() => Math.round(freq * 1e6) === 14074000), "knob turned — nothing sent, the frequency stays");
  ok(await p.evaluate(() => !$("offtip").hidden && /Radio wyłączone — zmiana nie pójdzie do radia/.test($("offtip").textContent)), "hint under the frequency");
  await p.evaluate(() => turnKnob(3)); await p.hover("#freq .d:nth-child(3)"); await p.mouse.wheel({ deltaY: -100 }); await sleep(50);
  await p.click("#rband"); await sleep(50); await p.click("#rmode"); await sleep(50); await p.click("#rpwrw"); await sleep(50);
  ok(!(await p.$("#radiomenu")), "band, mode and power lists do not open");
  await p.click("#freq"); await sleep(50);
  ok(!(await p.$("#freq input")), "clicking the frequency does not open typing");
  await p.evaluate(() => useSpot({ call: "SP9OFF", freq_khz: 7012.5, mode: "CW", comment: "" })); await sleep(100);
  ok(await p.$eval("#call", e => e.value) === "SP9OFF", "a spot clicked: the callsign goes into the form");
  const off1 = { f: (await calls(p, "cat_set_freq")).length, m: (await calls(p, "cat_set_mode")).length, w: (await calls(p, "cat_set_power")).length };
  ok(JSON.stringify(off1) === JSON.stringify(off0), `nothing sent to the radio: ${JSON.stringify(off0)} → ${JSON.stringify(off1)}`);
  await p.evaluate(() => { $("call").value = ""; $("call").dispatchEvent(new Event("input", { bubbles: true })); });
  // transmitting: a click on the dial (when set so) and a knob press — not with the radio off
  await p.evaluate(() => { knobCfg.barClick = "ptt"; knobCfg.press = "ptt"; showTx(); });
  await p.click("#knob"); await sleep(100);
  await p.evaluate(() => knobPress()); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).length === 0 && /Radio wyłączone — nie nadaję/.test(await p.$eval("#offtip", e => e.textContent)) && await p.evaluate(() => !pttOn),
     "radio off: click on the dial and knob press — no transmitting, a hint");
  await p.evaluate(() => window.FAKE.emit("cat", { type: "power", on: true })); await sleep(50);
  // right button on the dial: the menu, never transmitting
  await p.click("#knob", { button: "right" }); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).length === 0 && !!(await p.$("#ctxmenu")), "right-click on the dial: the menu, no transmitting");
  await p.evaluate(() => document.body.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }))); await sleep(50);
  await p.click("#knob"); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).at(-1)?.on === true && await p.evaluate(() => pttOn), "radio on: left click on the dial transmits");
  await p.click("#knob"); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).at(-1)?.on === false && await p.evaluate(() => !pttOn), "second click — receive");
  await p.evaluate(() => { knobCfg.barClick = "none"; knobCfg.press = "none"; showTx(); });
  ok(await p.evaluate(() => $("pwroff").hidden && !$("freq").classList.contains("off") && $("offtip").hidden), "radio on — normal again, hint gone");
  await p.hover("#knob"); await p.mouse.wheel({ deltaY: -100 }); await sleep(100);
  ok((await calls(p, "cat_set_freq")).at(-1)?.hz === 14074100, "radio on — the knob tunes (14.0741)");
  await sleep(800); await state(p, 14074000, "PKTUSB"); await sleep(100);   // a read after the tuning pause

  // spot on the radio's frequency (cluster connected)
  await p.evaluate(() => { dxc.connected = true; dxc.server = "hamqth.com:7300"; });
  m = await menu(p);
  ok(m.includes("Zgłoś spot na 14074.0 kHz…"), "cluster connected → \"Zgłoś spot na 14074.0 kHz…\"");
  await pick(p, /^Zgłoś spot/); await sleep(100);
  ok(await p.$eval("#spcmd", e => e.value) === "DX 14074.0 ", "empty form → \"DX 14074.0 \" — the callsign comes next");
  await p.keyboard.press("Escape"); await sleep(50);
  await p.type("#call", "sp9abc"); await state(p, 7123500, "LSB"); await sleep(100);
  await menu(p); await pick(p, /^Zgłoś spot/); await sleep(100);
  ok(await p.$eval("#spcmd", e => e.value) === "DX 7123.5 SP9ABC SSB", `callsign from the form, LSB → SSB (${await p.$eval("#spcmd", e => e.value)})`);
  await p.keyboard.press("Escape"); await sleep(50);
  await state(p, 14074000, "PKTUSB"); await sleep(100);
  await menu(p); await pick(p, /^Zgłoś spot/); await sleep(100);
  ok(await p.$eval("#spcmd", e => e.value) === "DX 14074.0 SP9ABC", "radio in a data mode (PKTUSB) — no mode in the spot");
  await p.keyboard.press("Escape"); await sleep(50);

  // recent frequencies: ≥ 10 s in one place; the radio's mode; newest first; the current one not offered
  await p.evaluate(() => { qsyDwell = null; qsyTrack(0); qsyTrack(9000); });
  ok(await p.evaluate(() => qsyRecent.length === 0), "9 s on 14.074 — not yet");
  await p.evaluate(() => qsyTrack(11000));
  ok(await p.evaluate(() => qsyRecent.length === 1 && qsyRecent[0].hz === 14074000 && qsyRecent[0].mode === "PKTUSB"
     && JSON.parse(localStorage.getItem("log4wave-qsy"))[0].hz === 14074000), "11 s on 14.074 PKTUSB — remembered and saved");
  m = await menu(p);
  ok(!m.some(x => /Ostatnie/.test(x)), "the radio is still there — nothing to go back to");
  await state(p, 7074300, "USB"); await sleep(100);
  await p.evaluate(() => { qsyDwell = null; qsyTrack(20000); qsyTrack(25000); qsyTrack(30100); });
  await state(p, 7074600, "USB"); await sleep(100);   // 300 Hz further — the same place
  await p.evaluate(() => { qsyTrack(31000); qsyTrack(42000); });
  ok(await p.evaluate(() => qsyRecent.length === 2 && qsyRecent[0].hz === 7074600), `a few hundred Hz further is the same place (${await p.evaluate(() => JSON.stringify(qsyRecent))})`);
  await state(p, 3700000, "LSB"); await sleep(100);
  m = await menu(p);
  const hi = m.indexOf("# Ostatnie częstotliwości");
  ok(hi > 0 && m[hi + 1] === "7.0746 · USB · 40m" && m[hi + 2] === "14.074 · USB-D · 20m", `recent, newest first, with the mode (${m.slice(hi, hi + 3).join(" | ")})`);
  const f0 = (await calls(p, "cat_set_freq")).length, m0 = (await calls(p, "cat_set_mode")).length;
  await pick(p, /14\.074 · USB-D/); await sleep(100);
  const sf = (await calls(p, "cat_set_freq")).slice(f0), sm = (await calls(p, "cat_set_mode")).slice(m0);
  ok(sf.at(-1)?.hz === 14074000 && sm.length === 1 && sm[0].mode === "PKTUSB", `back to 14.074 with the mode: freq ${sf.at(-1)?.hz}, modes ${JSON.stringify(sm)}`);
  ok(await p.evaluate(() => rigModeRaw === "PKTUSB" && Math.round(freq * 1e6) === 14074000), "bar shows 14.074 USB-D at once");

  // knob step
  await menu(p); await pick(p, /^\s*1 kHz$/); await sleep(50);
  ok(await p.$eval("#kstep", e => e.value) === "1000" && (await menu(p)).includes("✓ 1 kHz"), "knob step 1 kHz chosen from the menu, ticked");
  // a heading is not clickable — the menu stays open
  await p.evaluate(() => document.querySelector("#ctxmenu div.hdr").click()); await sleep(50);
  ok(!!(await p.$("#ctxmenu")), "clicking a heading does nothing");

  // CAT / manual
  await menu(p); await pick(p, /^Wpisuj ręcznie/); await sleep(50);
  ok(await p.evaluate(() => manual) && (await menu(p)).at(-2) === "Dane z radia (CAT)", "manual → item \"Dane z radia (CAT)\"");
  ok(!(await menu(p)).some(x => /Ostatnie/.test(x)), "manual — no recent frequencies (they would tune the radio)");
  await pick(p, /^Dane z radia/); await sleep(50);
  ok(await p.evaluate(() => !manual), "back to CAT");

  // settings
  await menu(p); await pick(p, /^Ustawienia radia/); await sleep(200);
  ok(await p.evaluate(() => !$("setbg").hidden && setSec === "cat"), "Ustawienia radia… → ⚙ → Radio");
  // "Zastosuj" in ⚙ → Radio after a disconnect connects again
  await p.evaluate(() => { closeSettings(); catPaused = true; applyCat(); setSec = "cat"; openSettings(); }); await sleep(300);
  await p.click("#catapply"); await sleep(100);
  ok(await p.evaluate(() => !catPaused) && (await calls(p, "cat_config")).at(-1).cfg.enabled === true, "\"Zastosuj\" in the radio settings connects again");
  await p.evaluate(() => closeSettings());

  // wfweb with the fix refuses a change (RPRT -20): cat.rs sends "power" off with refused, a refused "T 1" — "ptt" rig_off
  await state(p, 14074000, "PKTUSB"); await p.evaluate(() => window.FAKE.emit("cat", { type: "power", on: true })); await sleep(50);
  await p.evaluate(() => window.FAKE.emit("cat", { type: "power", on: false, refused: true })); await sleep(50);
  ok(await p.evaluate(() => !$("offtip").hidden && /zmiana nie pójdzie do radia/.test($("offtip").textContent) && !$("pwroff").hidden), "refused change (RPRT -20) → radio off, hint");
  await p.evaluate(() => window.FAKE.emit("cat", { type: "ptt", on: false, reason: "rig_off", ok: false })); await sleep(50);
  ok(await p.evaluate(() => /nie nadaję/.test($("offtip").textContent) && !pttOn && !document.querySelector("#uidlg:not([hidden])")), "refused transmitting → hint, no dialog");
  await p.evaluate(() => window.FAKE.emit("cat", { type: "power", on: true })); await sleep(50);

  // in the frequency field being typed — the system menu (Cut / Copy / Paste)
  await p.click("#freq"); await sleep(100);
  const sys = await p.evaluate(() => { const i = $("freq").querySelector("input"); if (!i) return null;
    const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true }); i.dispatchEvent(e); return { prevented: e.defaultPrevented, menu: !!$("ctxmenu") }; });
  ok(sys && !sys.prevented && !sys.menu, `frequency being typed — the system menu (${JSON.stringify(sys)})`);
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("English:");
{
  const { p, errors } = await open({ lang: "en" });
  await state(p, 14074000, "USB"); await sleep(100);
  const m = await menu(p);
  ok(m[0] === "Reconnect to the radio" && m.includes("Copy frequency 14.074") && m.includes("# Knob step") && m.at(-1) === "Radio settings…", `menu: ${m.join(" | ")}`);
  await pick(p, /^Disconnect the radio/); await sleep(100);
  ok(await p.evaluate(() => $("rrig").textContent === "radio disconnected"), "disconnected: \"radio disconnected\"");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("browser mock-up (no backend):");
{
  const { p, errors } = await open({ mockup: true });
  const m = await menu(p);
  ok(m[0] === "Kopiuj częstotliwość 14.074" || /^Kopiuj częstotliwość/.test(m[0]), `starts with copying (${m[0]})`);
  ok(!m.some(x => /Połącz|Rozłącz|Ustawienia radia|Zgłoś spot/.test(x)), "no connection, settings or spot items (nothing would do them)");
  ok(m.includes("# Krok pokrętła"), "knob step");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

await b.close();
console.log(fails ? `FAILED: ${fails}` : "all OK");
process.exit(fails ? 1 : 0);
