// ADIF export in the window — fake backend (window.__TAURI__): the button above the log (selected QSOs, or the visible ones
// while searching; hidden otherwise and in the browser mock-up), the right-click item, the dialog (all fields / activation /
// own field sets with counts, ASCII or UTF-8), the arguments of `adif_export` (fields, file name, folder), a cancelled
// "Save as" window, remembered choices, the English version. The file itself is tested in Rust (adif_file.rs).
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
  if (!cfg.keep) localStorage.removeItem("log4wave-adif-export");
  if (cfg.mockup) return;   // browser mock-up: no backend
  const q = (uuid, call, start, extra = {}) => ({ uuid, callsign: call, start_time: start, end_time: start, band: "20m", mode: "SSB", submode: "USB",
    freq: 14.2, rs: "59", rr: "59", st: "SQ8BWM", name: "", qth: "", grid: "", country: "", sync: "ok", ...extra });
  const F = window.FAKE = { calls: [], saveAs: "/home/op/Dokumenty/x.adi" };
  const qsos = [q("a1", "TE5TAA", "2026-11-19T10:00:00.000Z", { my_grid: "KO01XH", my_pota: "PL-0371", my_wwff: "SPFF-0049" }),
    q("a2", "TE5TAB", "2026-11-19T10:05:00.000Z", { my_grid: "KO01XH", my_pota: "PL-0371", my_wwff: "SPFF-0049" }),
    q("h1", "SP9HOM", "2026-11-18T09:00:00.000Z", { my_grid: "KO11BB" })];
  const h = {
    system_locale: () => "pl-PL", list_fonts: () => ({ all: [], mono: [] }), js_log: () => null, set_ui_zoom: () => null, set_ui_lang: () => null,
    list_locations: () => [{ id: 5, callsign: "SQ8BWM", name: "Dom", grid: "KO11BB", active: true, refs: [], qsos: 1 },
      { id: 6, callsign: "SQ8BWM", name: "Aktywacja", grid: "KO01XH", active: false, refs: [["POTA", "PL-0371"], ["WWFF", "SPFF-0049"]], qsos: 2 }],
    list_qsos: () => qsos, list_accounts: () => [], sync_running: () => false, list_pending: () => [],
    backup_list: () => ({ dir: "/k", db: "/k/log.sqlite", items: [] }), open_url: () => null, knob_config: () => null, cached_grids: () => ({}),
    cat_config: () => null, udp_config: () => null, udp_out_config: () => null, dxc_config: () => null, lookup_call: () => null,
    map_tile: () => Promise.reject("no tiles"),
    adif_fields: a => [["CALL", a.uuids.length], ["QSO_DATE", a.uuids.length], ["MY_POTA_REF", 2], ["CQZ", 1]],
    adif_export: a => F.saveAs ? { path: F.saveAs, count: a.uuids.length } : null,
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
const btn = p => p.evaluate(() => ({ hidden: $("adifbtn").hidden, text: $("adifbtn").textContent, title: $("adifbtn").title }));
const exports = p => p.evaluate(() => window.FAKE.calls.filter(c => c[0] === "adif_export").map(c => c[1]));
const rowOf = (p, call) => p.evaluateHandle(c => [...document.querySelectorAll("#rows tr")].find(r => r.textContent.includes(c)), call);
async function search(p, s) {
  await p.click("#search", { clickCount: 3 }); await p.keyboard.press("Backspace");
  if (s) await p.type("#search", s);
  await sleep(400);
}

console.log("button and the whole flow (Polish):");
{
  const { p, errors } = await open();
  ok((await btn(p)).hidden, "nothing selected, no search — no ADIF button");
  await search(p, "TE5TA");
  let s = await btn(p);
  ok(!s.hidden && s.text === "ADIF (2) ↓" && /wyszukiwaniu/.test(s.title), `search "TE5TA" — button "${s.text}" (${s.title})`);
  await p.click("#adifbtn"); await sleep(200);
  const d = await p.evaluate(() => ({ title: document.querySelector("#adifdlg h3").textContent, scope: document.querySelector("#adifdlg .note").textContent,
    set: $("ax-set").value, opts: [...$("ax-set").options].map(o => o.textContent), ascii: document.querySelector("input[name=ax-cs][value=ascii]").checked,
    note: $("ax-note").textContent, fields: !$("ax-fields").hidden }));
  ok(d.title === "Eksport ADIF — 2 łączności" && /„TE5TA”/.test(d.scope), `dialog: "${d.title}" / ${d.scope}`);
  ok(d.set === "full" && d.ascii && !d.fields && /QLoga/.test(d.note), `defaults: all fields, ASCII; note: ${d.note.slice(0, 50)}…`);
  ok(JSON.stringify(d.opts) === JSON.stringify(["Wszystkie pola", "Aktywacja (POTA, WWFF, SOTA, LLOTA)", "Nowy zestaw pól…"]), `sets: ${d.opts.join(" | ")}`);
  await p.click("#ax-ok"); await sleep(200);
  let ex = (await exports(p)).at(-1);
  ok(ex && ex.fields === null && ex.utf8 === false && JSON.stringify(ex.uuids) === '["a1","a2"]' && ex.dir === null,
     `adif_export: fields ${ex && ex.fields}, utf8 ${ex && ex.utf8}, uuids ${ex && JSON.stringify(ex.uuids)}`);
  ok(ex && /^SQ8BWM@PL-0371_2026-11-19_2-QSO_\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d\.adi$/.test(ex.name), `suggested file name: ${ex && ex.name}`);
  ok(ex && ex.set === "Wszystkie pola", `field set name for the header: ${ex && ex.set}`);
  const done = await p.evaluate(() => document.querySelector("#uidlg") && document.querySelector("#uidlg").textContent);
  ok(!(await p.$("#adifdlg")) && /Zapisano 2 łączności:\s*\/home\/op\/Dokumenty\/x\.adi/.test(done || ""), `result: ${(done || "").replace(/\s+/g, " ")}`);
  await p.click("#uidlg-ok"); await sleep(100);
  ok(JSON.parse(await p.evaluate(() => localStorage.getItem("log4wave-adif-export"))).dir === "/home/op/Dokumenty", "folder remembered for the next time");

  // selection wins over the search; the right-click menu
  await search(p, "");
  const r = await rowOf(p, "SP9HOM"); await r.click(); await sleep(150);
  s = await btn(p);
  ok(!s.hidden && s.text === "ADIF (1) ↓" && /zaznaczonych/.test(s.title), `one QSO selected — "${s.text}"`);
  await r.click({ button: "right" }); await sleep(150);
  const items = await p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].map(x => x.textContent));
  ok(items.includes("Eksport ADIF (1)…"), `right-click menu: ${items.join(" | ")}`);
  await p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].find(x => x.textContent.startsWith("Eksport ADIF")).click()); await sleep(200);
  ok(/łączność$/.test(await p.evaluate(() => document.querySelector("#adifdlg h3").textContent)), "dialog for 1 QSO (singular)");
  // activation set, UTF-8
  await p.select("#ax-set", "act"); await sleep(100);
  await p.click("input[name=ax-cs][value=utf8]"); await sleep(50);
  ok(/MY_POTA_REF/.test(await p.evaluate(() => $("ax-note").textContent)), "activation: the note lists the fields");
  await p.click("#ax-ok"); await sleep(200);
  ex = (await exports(p)).at(-1);
  ok(ex.utf8 === true && ex.fields.includes("MY_WWFF_REF") && ex.fields.includes("STATION_CALLSIGN") && !ex.fields.includes("NAME"),
     `activation fields (${ex.fields.length}), utf8 ${ex.utf8}`);
  ok(/^SQ8BWM_2026-11-18_1-QSO_[\d_-]+\.adi$/.test(ex.name) && !/\s/.test(ex.name) && ex.dir === "/home/op/Dokumenty", `home QSO: name "${ex.name}", folder ${ex.dir}`);
  await p.click("#uidlg-ok"); await sleep(100);

  // own field set
  await p.click("#adifbtn"); await sleep(200);
  ok(await p.evaluate(() => $("ax-set").value === "act" && document.querySelector("input[name=ax-cs][value=utf8]").checked), "set and UTF-8 remembered");
  await p.select("#ax-set", "new"); await sleep(150);
  await p.type("#uidlg-input", "SOTA"); await p.keyboard.press("Enter"); await sleep(250);
  const own = await p.evaluate(() => ({ set: $("ax-set").value, shown: !$("ax-fields").hidden, del: !$("ax-del").hidden,
    boxes: [...document.querySelectorAll("#ax-list input")].map(x => (x.checked ? "+" : "-") + x.dataset.axf + " " + x.parentElement.querySelector(".note").textContent) }));
  ok(own.set === "own:SOTA" && own.shown && own.del, `own set "SOTA" chosen, field list shown, "Delete set" button`);
  ok(own.boxes.includes("+CALL 1") && own.boxes.includes("-CQZ 1") && own.boxes.includes("+MY_SOTA_REF 0"),
     `fields with counts (starts with the activation ones): ${own.boxes.slice(0, 5).join(", ")}…`);
  await p.click("#ax-none"); await sleep(50);
  await p.click("#ax-ok"); await sleep(100);
  ok(/co najmniej jedno/.test(await p.evaluate(() => $("ax-msg").textContent)) && (await exports(p)).length === 2, "no fields — a message, nothing exported");
  await p.click('#ax-list input[data-axf="CALL"]'); await p.click('#ax-list input[data-axf="CQZ"]'); await sleep(50);
  await p.evaluate(() => { window.FAKE.saveAs = null; });   // "Save as" cancelled
  await p.click("#ax-ok"); await sleep(200);
  ex = (await exports(p)).at(-1);
  ok(JSON.stringify(ex.fields) === '["CALL","CQZ"]' && !!(await p.$("#adifdlg")) && !(await p.$("#uidlg")),
     `own set → fields ${JSON.stringify(ex.fields)}; "Save as" cancelled — the dialog stays, no message`);
  const stored = JSON.parse(await p.evaluate(() => localStorage.getItem("log4wave-adif-export")));
  ok(JSON.stringify(stored.own) === '{"SOTA":["CALL","CQZ"]}' && stored.set === "own:SOTA", `stored: ${JSON.stringify(stored.own)}`);
  await p.click("#ax-del"); await sleep(150); await p.click("#uidlg-ok"); await sleep(150);
  ok(await p.evaluate(() => $("ax-set").value === "full" && ![...$("ax-set").options].some(o => o.value === "own:SOTA")), "set deleted — back to all fields");
  await p.keyboard.press("Escape"); await sleep(100);
  ok(!(await p.$("#adifdlg")), "Esc closes the dialog");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("English:");
{
  const { p, errors } = await open({ lang: "en" });
  const r = await rowOf(p, "TE5TAA"); await r.click(); await sleep(150);
  await p.click("#adifbtn"); await sleep(200);
  const d = await p.evaluate(() => ({ title: document.querySelector("#adifdlg h3").textContent, ok: $("ax-ok").textContent }));
  ok(d.title === "ADIF export — 1 QSO" && d.ok === "Save file…", `"${d.title}" / "${d.ok}"`);
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

console.log("browser mock-up (no backend):");
{
  const { p, errors } = await open({ mockup: true });
  await p.click("#rows tr"); await sleep(150);
  ok((await btn(p)).hidden, "QSO selected, but no ADIF button (nothing would write the file)");
  ok(errors.length === 0, `page errors: ${errors.join(" | ") || "none"}`);
  await p.close();
}

await b.close();
console.log(fails ? `FAILED: ${fails}` : "all OK");
process.exit(fails ? 1 : 0);
