// ADIF import in the window — fake backend (window.__TAURI__): the "Import ADIF…" button (hidden in the browser mock-up),
// the system "Open" window cancelled / a file chosen, the plan in the dialog (counts, examples, groups with locations),
// every change asks for a new plan with the right options (station callsign, append to comment, field overrides, location
// of a group), the import itself (write: true, without Wavelog — no upload), reloading the log, the result, the folder
// remembered. The import logic is tested in Rust (adif_import.rs) and on a 50 000-QSO export round trip.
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
  localStorage.removeItem("log4wave-adif-export");
  if (cfg.mockup) return;
  const F = window.FAKE = { calls: [], pick: "/home/op/Downloads/polo-20261203.adi", imported: false };
  const q = (uuid, call, start) => ({ uuid, callsign: call, start_time: start, end_time: start, band: "20m", mode: "SSB", submode: "USB",
    freq: 14.2, rs: "59", rr: "59", st: "SQ8BWM", name: "", qth: "", grid: "", country: "", sync: "ok" });
  const plan = o => {
    const ov = o.overrides || [];
    const st = (ov.find(x => x.field === "STATION_CALLSIGN") || {}).value || "SQ8BWM";
    const groups = [{ key: `${st}|KO01XH12|PL-0371||||`, callsign: st, grid: "KO01XH12", refs: ["POTA PL-0371"], n: 2, matched: st === "SQ8BWM" ? 6 : null,
        location: (o.locations || {})[`${st}|KO01XH12|PL-0371||||`] ?? (st === "SQ8BWM" ? 6 : null), name: "Aktywacja POTA PL-0371",
        choices: st === "SQ8BWM" ? [[5, "Dom"], [6, "Aktywacja POTA PL-0371"]] : [[7, "Dom"]] }];
    groups[0].location = groups[0].location === 0 ? null : groups[0].location;
    return { encoding: "UTF-8", program: "Ham2K Portable Logger 25.12", rows: 4, merged: 1, groups,
      new: F.allDup && st === "SQ8BWM" ? 0 : 2, dups: 1, errors: 0,
      ex_new: F.allDup && st === "SQ8BWM" ? [] : ["20261203 10:15 SP9AAA 20m SSB [" + st + "]", "20261203 10:20 SP9BBB 20m SSB [" + st + "]"], ex_dup: ["20261203 10:30 SP9CCC 20m SSB [" + st + "]"], ex_err: [],
      fields: [["CALL", 4], ["COMMENT", 2], ["MY_SIG", 4], ["NAME", 1]], added: o.write ? 2 : 0, locations_created: [] };
  };
  const h = {
    system_locale: () => "pl-PL", list_fonts: () => ({ all: [], mono: [] }), js_log: () => null, set_ui_zoom: () => null, set_ui_lang: () => null,
    list_locations: () => [{ id: 5, callsign: "SQ8BWM", name: "Dom", grid: "KO11BB", active: true, refs: [], qsos: F.locQsos?.[5] ?? 1 },
      { id: 6, callsign: "SQ8BWM", name: "Aktywacja POTA PL-0371", grid: "KO01XH", active: false, refs: [["POTA", "PL-0371"]], qsos: F.locQsos?.[6] ?? 0 },
      { id: 7, callsign: "SQ8BWA", name: "Dom", grid: "KO11BB", active: true, refs: [], qsos: F.locQsos?.[7] ?? 0 }],
    list_qsos: () => F.imported ? [q("n1", "SP9AAA", "2026-12-03T10:15:00.000Z"), q("n2", "SP9BBB", "2026-12-03T10:20:00.000Z"), q("h1", "SP9HOM", "2026-11-18T09:00:00.000Z")]
      : [q("h1", "SP9HOM", "2026-11-18T09:00:00.000Z")],
    list_accounts: () => [], sync_running: () => false, list_pending: () => [],
    backup_list: () => ({ dir: "/k", db: "/k/log.sqlite", items: [] }), open_url: () => null, knob_config: () => null, cached_grids: () => ({}),
    cat_config: () => null, udp_config: () => null, udp_out_config: () => null, dxc_config: () => null, lookup_call: () => null,
    map_tile: () => Promise.reject("no tiles"), sync_start: () => null,
    adif_import_pick: () => F.pick,
    adif_import: a => { if (a.write) F.imported = true; return plan({ ...a.opts, write: a.write }); },
  };
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => { F.calls.push([cmd, JSON.parse(JSON.stringify(args || {}))]); return h[cmd] ? Promise.resolve(h[cmd](args || {})) : Promise.reject("no such command " + cmd); } },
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
const calls = (p, cmd) => p.evaluate(c => window.FAKE.calls.filter(x => x[0] === c).map(x => x[1]), cmd);
const lastOpts = async p => (await calls(p, "adif_import")).at(-1);

console.log("import (Polish):");
{
  const { p, errors } = await open();
  ok(await p.evaluate(() => !$("adifimpbtn").hidden && $("adifimpbtn").textContent === "Import ADIF…"), "\"Import ADIF…\" button above the log");
  await p.evaluate(() => { window.FAKE.pick = null; });
  await p.click("#adifimpbtn"); await sleep(200);
  ok(!(await p.$("#adifimp")) && (await calls(p, "adif_import_pick")).length === 1, "\"Open\" window cancelled — no dialog");
  await p.evaluate(() => { window.FAKE.pick = "/home/op/Downloads/polo-20261203.adi"; });
  await p.click("#adifimpbtn"); await sleep(300);
  const d = await p.evaluate(() => ({ title: document.querySelector("#adifimp h3").textContent, sum: $("ai-sum").textContent, ex: $("ai-ex").textContent,
    ok: $("ai-ok").textContent, dis: $("ai-ok").disabled, loc: document.querySelector("#ai-groups select").value,
    opts: [...document.querySelectorAll("#ai-groups select option")].map(o => o.textContent), row: document.querySelector("#ai-groups tr").textContent }));
  ok(d.title === "Import ADIF — polo-20261203.adi", `title: ${d.title}`);
  ok(/W pliku: 4 wiersze \(Ham2K Portable Logger 25\.12, UTF-8\)/.test(d.sum) && /1 wiersz to ta sama łączność/.test(d.sum) && /Nowe: 2 · już w logu \(pominę\): 1/.test(d.sum),
     `summary: ${d.sum.replace(/\n/g, " / ")}`);
  ok(/SP9AAA/.test(d.ex) && /Już w logu \(1\):\n\s+20261203 10:30 SP9CCC/.test(d.ex), "examples of new and duplicate QSOs");
  ok(d.ok === "Importuj (2)" && !d.dis, `button "${d.ok}"`);
  ok(d.loc === "6" && d.opts.join("|") === "Dom|Aktywacja POTA PL-0371 (pasuje do pliku)" && /KO01XH12 · POTA PL-0371/.test(d.row),
     `group SQ8BWM KO01XH12 POTA PL-0371 → location matching the file (${d.opts.join(" | ")})`);
  // changes → new plans with the options
  await p.type("#ai-comment", "[PoLo]"); await sleep(500);
  let o = (await lastOpts(p)).opts;
  ok(JSON.stringify(o.overrides) === '[{"field":"COMMENT","value":"[PoLo]","mode":"append"}]', `"append to comment": ${JSON.stringify(o.overrides)}`);
  await p.click("#ai-addov"); await sleep(100);
  await p.type('#ai-ov input[data-aio="0"]', "SQ8BWM"); await sleep(500);
  o = (await lastOpts(p)).opts;
  ok(o.overrides.some(x => x.field === "OPERATOR" && x.value === "SQ8BWM" && x.mode === "empty"), `field override: OPERATOR = SQ8BWM, only when empty`);
  const fieldsOffered = await p.evaluate(() => [...document.querySelectorAll('#ai-ov select[data-k="field"] option')].map(x => x.textContent));
  ok(fieldsOffered.includes("MY_SIG") && fieldsOffered.includes("TX_PWR") && !fieldsOffered.includes("CALL"), `fields to choose: the file's and common ones (${fieldsOffered.length})`);
  await p.select('#ai-ov select[data-k="mode"]', "always"); await sleep(500);
  ok((await lastOpts(p)).opts.overrides.some(x => x.field === "OPERATOR" && x.mode === "always"), "mode changed to \"always\"");
  await p.select("#ai-groups select", "5"); await sleep(300);
  o = (await lastOpts(p)).opts;
  ok(o.locations["SQ8BWM|KO01XH12|PL-0371||||"] === 5 && await p.evaluate(() => document.querySelector("#ai-groups select").value) === "5", "location of the group changed to \"Dom\"");
  await p.select("#ai-st", "SQ8BWA"); await sleep(300);
  o = (await lastOpts(p)).opts;
  const g = await p.evaluate(() => ({ v: document.querySelector("#ai-groups select").value, opts: [...document.querySelectorAll("#ai-groups select option")].map(x => x.textContent) }));
  ok(o.overrides[0].field === "STATION_CALLSIGN" && o.overrides[0].value === "SQ8BWA" && JSON.stringify(o.locations) === "{}",
     "station callsign SQ8BWA for all QSOs (location choices reset)");
  ok(g.v === "0" && g.opts[0] === "Nowa lokalizacja: Aktywacja POTA PL-0371", `no matching location for SQ8BWA — new one from the file (${g.opts.join(" | ")})`);
  await p.click("#ai-wl"); await sleep(50);
  const before = (await calls(p, "list_qsos")).length, pushes = (await calls(p, "sync_start")).length;   // start-up push (pending ones) is not ours
  await p.click("#ai-ok"); await sleep(400);
  const w = (await calls(p, "adif_import")).at(-1);
  ok(w.write === true && w.opts.wavelog === false && w.path === "/home/op/Downloads/polo-20261203.adi", "import: write, without Wavelog, the chosen file");
  ok((await calls(p, "list_qsos")).length > before && await p.evaluate(() => log.some(q => q.callsign === "SP9AAA")), "log reloaded — the imported QSOs are in it");
  ok((await calls(p, "sync_start")).length === pushes, "without Wavelog — no upload started");
  const res = await p.evaluate(() => document.querySelector("#uidlg") && document.querySelector("#uidlg").textContent);
  ok(!(await p.$("#adifimp")) && /Dodane łączności: 2\. Pominięte: już w logu 1, z błędem 0\./.test(res || ""), `result: ${(res || "").replace(/\s+/g, " ")}`);
  await p.click("#uidlg-ok"); await sleep(100);
  ok(JSON.parse(await p.evaluate(() => localStorage.getItem("log4wave-adif-export"))).importDir === "/home/op/Downloads", "folder remembered");
  await p.click("#adifimpbtn"); await sleep(300);
  ok((await calls(p, "adif_import_pick")).at(-1).dir === "/home/op/Downloads", "next time the \"Open\" window starts there");
  await p.keyboard.press("Escape"); await sleep(100);
  ok(!(await p.$("#adifimp")), "Esc closes the dialog");
  // right-click menu on a QSO
  const r = await p.evaluateHandle(() => document.querySelector("#rows tr")); await r.click({ button: "right" }); await sleep(150);
  ok(await p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].some(x => x.textContent === "Import ADIF…")), "\"Import ADIF…\" in the right-click menu");
  await p.keyboard.press("Escape");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("nothing new in the file:");
{
  const { p, errors } = await open();
  await p.evaluate(() => { window.FAKE.allDup = true; });
  await p.click("#adifimpbtn"); await sleep(300);
  let d = await p.evaluate(() => ({ ok: $("ai-ok").hidden, cancel: $("ai-cancel").textContent, sum: $("ai-sum").textContent }));
  ok(d.ok && d.cancel === "Zamknij" && /Nowe: 0/.test(d.sum), `only duplicates — no Import button, "${d.cancel}"`);
  await p.focus("#ai-comment"); await p.keyboard.press("Enter"); await sleep(200);
  ok(!(await calls(p, "adif_import")).some(c => c.write), "Enter does not import");
  await p.select("#ai-st", "SQ8BWA"); await sleep(600);
  d = await p.evaluate(() => ({ ok: !$("ai-ok").hidden && !$("ai-ok").disabled && $("ai-ok").textContent, cancel: $("ai-cancel").textContent }));
  ok(d.ok === "Importuj (2)" && d.cancel === "Anuluj", `another station callsign gives new QSOs — "${d.ok}" back, "${d.cancel}"`);
  await p.click("#ai-cancel"); await sleep(100);
  ok(!(await p.$("#adifimp")), "closed");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("QSO counts in Settings → Callsigns and locations:");
{
  const { p, errors } = await open();
  const cells = () => p.evaluate(() => [...document.querySelectorAll("#setbg table.st tr")].slice(1).map(r => [...r.cells].map(c => c.textContent.trim())).map(c => c[1].replace(/^✎\s*/, "") + "=" + c[4]));
  await p.evaluate(() => { window.FAKE.locQsos = { 5: 12345, 6: 2, 7: 0 }; setSec = "profiles"; openSettings(); }); await sleep(300);
  const head = await p.evaluate(() => [...document.querySelectorAll("#setbg table.st tr:first-child th")].map(x => x.textContent));
  let c = await cells();
  ok(head.join("|") === "Znak|Lokalizacja|Lokator|Referencje|QSO|Wavelog", `columns: ${head.join(" | ")}`);
  ok(c.some(x => /^Dom.*=12\s?345$/.test(x)) && c.some(x => /POTA PL-0371=2$/.test(x)) && c.some(x => /=0$/.test(x)), `counts: ${c.join(", ")}`);
  await p.keyboard.press("Escape"); await sleep(100);
  await p.evaluate(() => { window.FAKE.locQsos = { 5: 12345, 6: 0, 7: 0 }; openSettings(); }); await sleep(300);   // QSOs deleted meanwhile
  c = await cells();
  ok(c.some(x => /POTA PL-0371=0$/.test(x)), `reopened — fresh counts: ${c.join(", ")}`);
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("English, with Wavelog:");
{
  const { p, errors } = await open({ lang: "en" });
  await sleep(2500);   // the start-up push (pending ones) first
  await p.click("#adifimpbtn"); await sleep(300);
  const d = await p.evaluate(() => ({ title: document.querySelector("#adifimp h3").textContent, ok: $("ai-ok").textContent, sum: $("ai-sum").textContent }));
  const pushes = (await calls(p, "sync_start")).length;
  ok(d.title === "ADIF import — polo-20261203.adi" && d.ok === "Import (2)" && /In the file: 4 rows/.test(d.sum), `"${d.title}" / "${d.ok}"`);
  await p.click("#ai-ok"); await sleep(400);
  const sent = (await calls(p, "sync_start")).slice(pushes);
  ok((await calls(p, "adif_import")).at(-1).opts.wavelog === true && sent.length === 1 && sent[0].pushOnly, "with Wavelog — the upload starts after the import");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("browser mock-up (no backend):");
{
  const { p, errors } = await open({ mockup: true });
  ok(await p.evaluate(() => $("adifimpbtn").hidden), "no \"Import ADIF…\" button (nothing would read the file)");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

await b.close();
console.log(fails ? `FAILED: ${fails}` : "all OK");
process.exit(fails ? 1 : 0);
