// Operator → Callsign → Location: several tokens of one club station (SN0LPU used by two operators).
// Fake backend: personal accounts SQ8BWM and SQ8BWA, two SN0LPU club tokens (operators SQ8BWM and SQ8BWA), callsigns without
// an account SP0PYL and SN8N. Checks: the "Operator" field in the bar; under an operator only their callsigns — with a token
// (⇅) and assigned ones (initially from the log history: SN8N was operated by SQ8BWM, SP0PYL by SQ8BWA); never someone
// else's personal callsign; changing the operator switches the callsign if it was not theirs; a saved QSO carries the
// operator; the choice is stored; Settings → Callsigns and locations: the "who logs on a callsign" table (⇅, —, checkboxes)
// and "all callsigns"; with one operator there is no field.
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

function fake(cfg) {
  localStorage.setItem("makieta-jezyk", "pl");
  // the test pages share localStorage (file://) — each starts with clean assignments and choice
  for (const k of ["makieta-operator", "makieta-znaki-operatorow", "makieta-wszystkie-znaki"]) localStorage.removeItem(k);
  if (cfg.saved) localStorage.setItem("makieta-operator", cfg.saved);
  const acc = (id, owner, operator) => ({ id, name: operator ? `${owner} op ${operator}` : owner, base_url: "http://x", owner, user_id: id, scopes: "",
    last_sync: "2026-11-26T10:00:00Z", last_result: null, operator, stations: null });
  const F = window.FAKE = { calls: [], accounts: cfg.one ? [acc(1, "SQ8BWM", null), acc(3, "SN0LPU", "SQ8BWM")]
    : [acc(1, "SQ8BWM", null), acc(2, "SQ8BWA", null), acc(3, "SN0LPU", "SQ8BWM"), acc(4, "SN0LPU", "SQ8BWA")] };
  const loc = (id, callsign, name, qsos, accounts) => ({ id, callsign, name, grid: "KO11BB", qth: "", active: true, refs: [], qsos,
    account_id: accounts[0] ?? null, accounts, station_id: accounts.length ? 100 + id : null });
  const locs = [loc(1, "SQ8BWM", "Dom", 500, [1]), loc(2, "SQ8BWA", "Dom", 300, [2]), loc(3, "SN0LPU", "Motycz", 200, cfg.one ? [3] : [3, 4]),
    loc(4, "SP0PYL", "Dom", 50, []), loc(5, "SN8N", "Dom", 40, [])];
  // history: who operated the callsigns without an account (initial assignment)
  const hq = (st, operator, uuid) => ({ uuid, callsign: "TE5H", start_time: "2026-11-01T10:00:00.000Z", end_time: "2026-11-01T10:00:00.000Z", band: "40m",
    mode: "SSB", submode: "LSB", freq: 7.1, rs: "59", rr: "59", st, operator, name: "", qth: "", grid: "", country: "", sync: "ok" });
  const qsos = [hq("SN8N", "SQ8BWM", "h1"), hq("SP0PYL", "SQ8BWA", "h2"), hq("SP0PYL", "SQ8KJC", "h3")];
  const h = {
    system_locale: () => "pl-PL", list_fonts: () => ({ all: [], mono: [] }), js_log: () => null, set_ui_zoom: () => null,
    list_locations: () => locs, list_qsos: () => qsos, list_accounts: () => F.accounts, sync_running: () => false, list_pending: () => [],
    add_qso: a => { (F.added ??= []).push(a.q); return "u-" + F.added.length; }, backup_list: () => ({ dir: "/k", db: "/k/log.sqlite", items: [] }),
    open_url: () => null, knob_config: () => null, cached_grids: () => ({}), cat_config: () => null, udp_config: () => null, udp_out_config: () => null,
    dxc_config: () => null, lookup_call: () => null, map_tile: () => Promise.reject("no tiles"),
  };
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => { F.calls.push([cmd, args]); return h[cmd] ? Promise.resolve(h[cmd](args || {})) : Promise.reject("no such command " + cmd); } },
    event: { listen: () => Promise.resolve(() => {}) },
  };
}

async function open(cfg = {}) {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(fake, cfg);
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/frontend/index.html`); await sleep(500);
  return { p, errors };
}
const bar = p => p.evaluate(() => ({ shown: !$("opbox").hidden, ops: [...$("operator").options].map(o => o.value), op: $("operator").value,
  profs: [...$("profile").options].map(o => o.value), prof: $("profile").value,
  extras: [...$("extramenu").querySelectorAll("[data-p]")].map(e => e.dataset.p) }));

console.log("two operators:");
{
  const { p, errors } = await open();
  let s = await bar(p);
  ok(s.shown && JSON.stringify(s.ops) === '["SQ8BWM","SQ8BWA"]' && s.op === "SQ8BWM", `"Operator" field in the bar: ${JSON.stringify(s.ops)}, selected ${s.op}`);
  ok(JSON.stringify(s.profs) === '["SQ8BWM","SN0LPU","SN8N"]' && s.prof === "SQ8BWM",
     `operator SQ8BWM — callsigns: ${JSON.stringify(s.profs)} (no SQ8BWA — someone else's personal, no SP0PYL — not his)`);
  const texts = await p.evaluate(() => [...$("profile").options].map(o => o.textContent));
  ok(JSON.stringify(texts) === '["SQ8BWM ⇅","SN0LPU ⇅","SN8N"]', `⇅ next to callsigns with his token: ${JSON.stringify(texts)}`);
  ok(JSON.stringify(s.extras) === '["SN0LPU","SN8N"]', `extra callsigns only his: ${JSON.stringify(s.extras)}`);
  ok(await p.evaluate(() => /SQ8BWM/.test($("proflabel").title) && /⇅/.test($("proflabel").title) && !$("profile").title), "tooltip on the \"Znak\" label (not on the field) explains the list and ⇅");
  const labels = await p.evaluate(() => [...document.querySelectorAll("#profiles > .meta, #opbox .meta")].map(e => e.textContent));
  ok(labels.includes("Operator") && labels.includes("Znak") && labels.includes("Lokalizacja"), `labels: ${labels.join(" → ")}`);
  await p.select("#operator", "SQ8BWA"); await sleep(100);
  s = await bar(p);
  ok(s.op === "SQ8BWA" && JSON.stringify(s.profs) === '["SQ8BWA","SN0LPU","SP0PYL"]' && s.prof === "SQ8BWA",
     `operator SQ8BWA — callsigns: ${JSON.stringify(s.profs)} (SP0PYL from history), callsign switched from someone else's SQ8BWM to ${s.prof}`);
  await p.select("#profile", "SN0LPU"); await sleep(100);
  await p.click("#call"); await p.type("#call", "TE5TOP"); await p.keyboard.press("Enter"); await sleep(200);
  let added = await p.evaluate(() => window.FAKE.added || []);
  ok(added.length === 1 && added[0].st === "SN0LPU" && added[0].operator === "SQ8BWA", `save: SN0LPU with operator ${added[0] && added[0].operator}`);
  // same callsign, another operator — the callsign stays (SN0LPU allowed for both)
  await p.select("#operator", "SQ8BWM"); await sleep(100);
  s = await bar(p);
  ok(s.prof === "SN0LPU", `operator changed to SQ8BWM — the club callsign stays (${s.prof})`);
  await p.type("#call", "TE5TOQ"); await p.keyboard.press("Enter"); await sleep(200);
  added = await p.evaluate(() => window.FAKE.added || []);
  ok(added.length === 2 && added[1].operator === "SQ8BWM", `second save with operator ${added[1] && added[1].operator}`);
  ok(await p.evaluate(() => localStorage.getItem("makieta-operator")) === "SQ8BWM", "operator choice stored");
  // Settings → Callsigns and locations: the assignment table
  await p.evaluate(() => { setSec = "profiles"; openSettings(); }); await sleep(150);
  const tab = await p.evaluate(() => [...document.querySelectorAll("#setmenu table.opas tr")].slice(1).map(tr =>
    [...tr.cells].map(td => td.querySelector("input") ? (td.querySelector("input").checked ? "[x]" : "[ ]") : td.textContent.trim()).join(" ")));
  ok(JSON.stringify(tab) === JSON.stringify(["SQ8BWM ⇅ —", "SQ8BWA — ⇅", "SN0LPU ⇅ ⇅", "SP0PYL [ ] [x]", "SN8N [x] [ ]"]),
     `"who logs on a callsign" table: ${JSON.stringify(tab)}`);
  // unchecking SN8N for SQ8BWM — it disappears from the bar (the current callsign SN0LPU stays); checking SP0PYL — it appears
  await p.click('#setmenu input[data-assign="SN8N|SQ8BWM"]'); await sleep(80);
  await p.click('#setmenu input[data-assign="SP0PYL|SQ8BWM"]'); await sleep(80);
  s = await bar(p);
  ok(JSON.stringify(s.profs) === '["SQ8BWM","SN0LPU","SP0PYL"]' && s.prof === "SN0LPU", `after changing assignments: ${JSON.stringify(s.profs)}, callsign ${s.prof}`);
  await p.click("#allcalls"); await sleep(80);
  s = await bar(p);
  ok(JSON.stringify(s.profs) === '["SQ8BWM","SN0LPU","SP0PYL","SN8N"]', `"all callsigns": ${JSON.stringify(s.profs)} (without someone else's personal SQ8BWA)`);
  await p.click("#allcalls"); await sleep(80);
  const saved = await p.evaluate(() => JSON.parse(localStorage.getItem("makieta-znaki-operatorow")));
  ok(JSON.stringify(saved) === '{"SQ8BWM":["SP0PYL"],"SQ8BWA":["SP0PYL"]}', `assignments stored: ${JSON.stringify(saved)}`);
  // the app's own dropdown list (the native GTK list scrolled from 7 items up)
  await p.click("#allcalls"); await sleep(80);   // all callsigns — a longer list
  await p.evaluate(() => closeSettings ? closeSettings() : null).catch(() => {});
  await p.keyboard.press("Escape"); await sleep(100);
  await p.click("#profile"); await sleep(100);
  let pop = await p.evaluate(() => { const m = document.getElementById("selpop"); return m && { n: m.querySelectorAll(".opt").length, scroll: m.scrollHeight > m.clientHeight + 1,
    on: m.querySelector(".on")?.textContent, opts: $("profile").options.length }; });
  ok(pop && pop.n === pop.opts && !pop.scroll, `click on "Znak" — own list: ${pop && pop.n} items, scrolling: ${pop && pop.scroll}, selected ${pop && pop.on}`);
  await p.evaluate(() => [...document.querySelectorAll("#selpop .opt")].find(o => o.textContent.startsWith("SN8N")).click()); await sleep(100);
  s = await bar(p);
  ok(s.prof === "SN8N" && !(await p.$("#selpop")), `picked from the list — callsign ${s.prof}, list closed`);
  await p.click("#profile"); await sleep(80); await p.click("#profile"); await sleep(80);
  ok(!(await p.$("#selpop")), "a second click on the field closes the list");
  await p.click("#location"); await sleep(80); await p.keyboard.press("Escape"); await sleep(80);
  ok(!(await p.$("#selpop")) && (await bar(p)).prof === "SN8N", "Esc closes the list without a change");
  await p.focus("#profile"); await p.keyboard.press("Space"); await sleep(80);
  await p.keyboard.press("ArrowUp"); await p.keyboard.press("Enter"); await sleep(100);
  s = await bar(p);
  ok(!(await p.$("#selpop")) && s.prof !== "SN8N", `keyboard: space, ↑, Enter — callsign ${s.prof}`);
  await p.click("#allcalls").catch(() => {});
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("stored operator at start:");
{
  const { p, errors } = await open({ saved: "SQ8BWA" });
  const s = await bar(p);
  ok(s.op === "SQ8BWA" && s.prof === "SQ8BWA", `start with operator ${s.op}, callsign ${s.prof}`);
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("one operator:");
{
  const { p, errors } = await open({ one: true });
  const s = await bar(p);
  ok(!s.shown, "no \"Operator\" field (nothing to choose)");
  ok(JSON.stringify(s.profs) === '["SQ8BWM","SN0LPU","SN8N"]', `callsigns: ${JSON.stringify(s.profs)} (with a token and from SQ8BWM's history)`);
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

await b.close();
console.log(fails ? `FAILED: ${fails}` : "all OK");
process.exit(fails ? 1 : 0);
