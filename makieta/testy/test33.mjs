// Operator → Znak → Lokalizacja (26.11, Marek): kilka tokenów jednej stacji klubowej (SN0LPU — Marek i Agnieszka).
// Udawana część systemowa: konta osobiste SQ8BWM i SQ8BWA, dwa tokeny klubowe SN0LPU (operatorzy SQ8BWM i SQ8BWA), znak bez
// konta SP0PYL. Sprawdzamy: pole „Operator” na pasku; pod operatorem jego znak osobisty, znaki klubowe i znaki bez konta (bez
// cudzego znaku osobistego); zmiana operatora przestawia znak, gdy był cudzy; zapis łączności niesie operatora; wybór
// zapamiętany; jeden operator — pola nie ma; dodatkowe znaki tylko dozwolone.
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
  if (cfg.saved) localStorage.setItem("makieta-operator", cfg.saved);
  const acc = (id, owner, operator) => ({ id, name: operator ? `${owner} op ${operator}` : owner, base_url: "http://x", owner, user_id: id, scopes: "",
    last_sync: "2026-11-26T10:00:00Z", last_result: null, operator, stations: null });
  const F = window.FAKE = { calls: [], accounts: cfg.one ? [acc(1, "SQ8BWM", null), acc(3, "SN0LPU", "SQ8BWM")]
    : [acc(1, "SQ8BWM", null), acc(2, "SQ8BWA", null), acc(3, "SN0LPU", "SQ8BWM"), acc(4, "SN0LPU", "SQ8BWA")] };
  const loc = (id, callsign, name, qsos, accounts) => ({ id, callsign, name, grid: "KO11BB", qth: "", active: true, refs: [], qsos,
    account_id: accounts[0] ?? null, accounts, station_id: accounts.length ? 100 + id : null });
  const locs = [loc(1, "SQ8BWM", "Dom", 500, [1]), loc(2, "SQ8BWA", "Dom", 300, [2]), loc(3, "SN0LPU", "Motycz", 200, cfg.one ? [3] : [3, 4]),
    loc(4, "SP0PYL", "Dom", 50, [])];
  const h = {
    system_locale: () => "pl-PL", list_fonts: () => ({ all: [], mono: [] }), js_log: () => null, set_ui_zoom: () => null,
    list_locations: () => locs, list_qsos: () => [], list_accounts: () => F.accounts, sync_running: () => false, list_pending: () => [],
    add_qso: a => { (F.added ??= []).push(a.q); return "u-" + F.added.length; }, backup_list: () => ({ dir: "/k", db: "/k/log.sqlite", items: [] }),
    open_url: () => null, knob_config: () => null, cached_grids: () => ({}), cat_config: () => null, udp_config: () => null, udp_out_config: () => null,
    dxc_config: () => null, lookup_call: () => null, map_tile: () => Promise.reject("bez kafelków"),
  };
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => { F.calls.push([cmd, args]); return h[cmd] ? Promise.resolve(h[cmd](args || {})) : Promise.reject("brak polecenia " + cmd); } },
    event: { listen: () => Promise.resolve(() => {}) },
  };
}

async function open(cfg = {}) {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(fake, cfg);
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/makieta/index.html`); await sleep(500);
  return { p, errors };
}
const bar = p => p.evaluate(() => ({ shown: !$("opbox").hidden, ops: [...$("operator").options].map(o => o.value), op: $("operator").value,
  profs: [...$("profile").options].map(o => o.value), prof: $("profile").value,
  extras: [...$("extramenu").querySelectorAll("[data-p]")].map(e => e.dataset.p) }));

console.log("dwóch operatorów:");
{
  const { p, errors } = await open();
  let s = await bar(p);
  ok(s.shown && JSON.stringify(s.ops) === '["SQ8BWM","SQ8BWA"]' && s.op === "SQ8BWM", `pole „Operator” na pasku: ${JSON.stringify(s.ops)}, wybrany ${s.op}`);
  ok(JSON.stringify(s.profs) === '["SQ8BWM","SN0LPU","SP0PYL"]' && s.prof === "SQ8BWM",
     `operator SQ8BWM — znaki: ${JSON.stringify(s.profs)} (bez SQ8BWA — cudzy znak osobisty)`);
  ok(JSON.stringify(s.extras) === '["SN0LPU","SP0PYL"]', `dodatkowe znaki tylko dozwolone: ${JSON.stringify(s.extras)}`);
  const labels = await p.evaluate(() => [...document.querySelectorAll("#profiles > .meta, #opbox .meta")].map(e => e.textContent));
  ok(labels.includes("Operator") && labels.includes("Znak") && labels.includes("Lokalizacja"), `napisy: ${labels.join(" → ")}`);
  await p.select("#operator", "SQ8BWA"); await sleep(100);
  s = await bar(p);
  ok(s.op === "SQ8BWA" && JSON.stringify(s.profs) === '["SQ8BWA","SN0LPU","SP0PYL"]' && s.prof === "SQ8BWA",
     `operator SQ8BWA — znaki: ${JSON.stringify(s.profs)}, znak przestawiony z cudzego SQ8BWM na ${s.prof}`);
  await p.select("#profile", "SN0LPU"); await sleep(100);
  await p.click("#call"); await p.type("#call", "TE5TOP"); await p.keyboard.press("Enter"); await sleep(200);
  let added = await p.evaluate(() => window.FAKE.added || []);
  ok(added.length === 1 && added[0].st === "SN0LPU" && added[0].operator === "SQ8BWA", `zapis: SN0LPU z operatorem ${added[0] && added[0].operator}`);
  // ten sam znak, inny operator — znak zostaje (SN0LPU dozwolony dla obu)
  await p.select("#operator", "SQ8BWM"); await sleep(100);
  s = await bar(p);
  ok(s.prof === "SN0LPU", `zmiana operatora na SQ8BWM — znak klubowy zostaje (${s.prof})`);
  await p.type("#call", "TE5TOQ"); await p.keyboard.press("Enter"); await sleep(200);
  added = await p.evaluate(() => window.FAKE.added || []);
  ok(added.length === 2 && added[1].operator === "SQ8BWM", `drugi zapis z operatorem ${added[1] && added[1].operator}`);
  ok(await p.evaluate(() => localStorage.getItem("makieta-operator")) === "SQ8BWM", "wybór operatora zapamiętany");
  ok(errors.length === 0, `błędy strony: ${errors.join(" | ") || "brak"}`);
  await p.close();
}

console.log("zapamiętany operator przy starcie:");
{
  const { p, errors } = await open({ saved: "SQ8BWA" });
  const s = await bar(p);
  ok(s.op === "SQ8BWA" && s.prof === "SQ8BWA", `start z operatorem ${s.op}, znak ${s.prof}`);
  ok(errors.length === 0, `błędy strony: ${errors.join(" | ") || "brak"}`);
  await p.close();
}

console.log("jeden operator:");
{
  const { p, errors } = await open({ one: true });
  const s = await bar(p);
  ok(!s.shown, "pola „Operator” nie ma (nie ma czego wybierać)");
  ok(JSON.stringify(s.profs) === '["SQ8BWM","SQ8BWA","SN0LPU","SP0PYL"]' || s.profs.includes("SN0LPU"), `znaki: ${JSON.stringify(s.profs)}`);
  ok(errors.length === 0, `błędy strony: ${errors.join(" | ") || "brak"}`);
  await p.close();
}

await b.close();
console.log(fails ? `NIEUDANE: ${fails}` : "wszystko OK");
process.exit(fails ? 1 : 0);
