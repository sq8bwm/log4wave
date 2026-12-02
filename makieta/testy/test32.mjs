// synchronizacja z Wavelogiem w oknie — interfejs z udawaną częścią systemową (window.__TAURI__ z poleceniami i zdarzeniami
// jak w aplikacji): przycisk ⟳ i liczba spraw, pierwsza synchronizacja konta = próba, postęp w pasku stanu, raport,
// „Synchronizuj naprawdę”, przeładowanie logu bez utraty formularza, okno „Do decyzji” (konflikt, grupy z zaznaczaniem),
// konta w ustawieniach (dodanie z tokenem, usunięcie), flaga „Wavelog” przy zapisie, wersja angielska.
// Prawdziwą część systemową sprawdza atrapa-wavelog/test_sync.py, całość — aplikacja na Xvfb z atrapą.
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

// udawana część systemowa — stan w window.FAKE (test go czyta i zmienia)
function fakeBackend(lang) {
  localStorage.setItem("makieta-jezyk", lang);
  const q = (uuid, call, start, sync, extra = {}) => ({ uuid, callsign: call, start_time: start, end_time: start, band: "20m", mode: "SSB", submode: "USB",
    freq: 14.2, rs: "59", rr: "59", st: "SQ8BWM", name: "", qth: "", grid: "", country: "", pota: "", wwff: "", sota: "", iota: "", sig: "", sig_info: "",
    comment: "", sync, sync_error: null, tx_pwr: null, group_uuid: null, ...extra });
  const F = window.FAKE = {
    calls: [], listeners: {}, synced: false,
    accounts: [{ id: 1, name: "SQ8BWM", base_url: "http://127.0.0.1:9", owner: "SQ8BWM", user_id: 1, scopes: "", last_sync: null, last_result: null }],
    qsos: [q("u1", "TE5TAA", "2026-11-20T10:00:00.000Z", "ok", { my_grid: "KO11BB44", linked: true }), q("u2", "TE5TCF", "2026-11-20T09:00:00.000Z", "conflict", { sync_error: "zmieniona w obu miejscach" }),
           q("u3", "TE5TMS", "2026-11-19T09:00:00.000Z", "hold", { my_grid: "KO01XH", my_pota: "PL-0371", my_wwff: "SPFF-0049", my_sig: "POTA", my_sig_info: "PL-0371" }),
           q("u4", "TE5TMT", "2026-11-18T09:00:00.000Z", "hold", { my_grid: "KO02AA" }), q("u5", "TE5THD", "2026-11-17T09:00:00.000Z", "hold")],
    pending: [
      { uuid: "u2", state: "conflict", start: "2026-11-20T09:00:00.000Z", call: "TE5TCF", band: "20m", mode: "USB", station: "SQ8BWM", source: "qlog", error: "x", linked: true,
        conflict: { kind: "fields", fields: [{ field: "name", base: "Jan", local: "Janek", remote: "Jan K." }], remote: {} } },
      { uuid: "u3", state: "missing", start: "2026-11-19T09:00:00.000Z", call: "TE5TMS", band: "20m", mode: "USB", station: "SQ8BWM", source: "qlog", error: null, linked: false, conflict: null },
      { uuid: "u4", state: "missing", start: "2026-11-18T09:00:00.000Z", call: "TE5TMT", band: "20m", mode: "USB", station: "SQ8BWM", source: "qlog", error: null, linked: false, conflict: null },
      { uuid: "u5", state: "hold", start: "2026-11-17T09:00:00.000Z", call: "TE5THD", band: "20m", mode: "USB", station: "SQ8BWM", source: "qlog", error: null, linked: false, conflict: null },
    ],
  };
  const bucket = (n, ex = []) => ({ n, ex });
  const report = dry => ({ dry_run: dry, remote_total: 28394, unchanged: 0, linked_now: bucket(28392, ["2024-11-07 11:08:09 MI7BRV 20m FT8 [SQ8BWM]"]),
    link_diffs: { name: 1 }, link_diff_ex: bucket(1, ["MI7BRV: name: tu „Mike” / Wavelog „Mike (WL)”"]), inserted: bucket(2, ["2026-11-18 20:00:00 TE5TWL 40m SSB [SQ8BWM]"]),
    remote_edits: bucket(0), remote_deleted: bucket(0), merged: bucket(0), conflicts: bucket(1, ["TE5TCF: zmieniona w obu miejscach"]),
    sent_but_missing: bucket(2), never_sent_imported: bucket(1), not_sent_off: 0, foreign_station: bucket(0), no_station: bucket(1, ["SQ8BWM KO11: 48"]),
    no_station_total: 48, stations_linked: bucket(2), stations_new: bucket(1), stations_notes: bucket(0), posted: bucket(dry ? 0 : 1), post_dup_linked: bucket(0),
    patched: bucket(0), stored_differently: bucket(0), deleted_remote: bucket(0), errors: bucket(0), plan_post: 1, plan_patch: 0, plan_delete: 0, seconds: 3.2 });
  const emit = p => (F.listeners.sync || []).forEach(cb => cb({ payload: p }));
  const handlers = {
    system_locale: () => "pl-PL", list_fonts: () => ({ all: [], mono: [] }), js_log: () => null, set_ui_zoom: () => null,
    list_locations: () => F.locs ??= [{ id: 5, callsign: "SQ8BWM", name: "Dom", grid: "KO11BB44", active: true, refs: [], qsos: 5, account_id: 1, station_id: 31 },
      { id: 6, callsign: "SQ8BWM", name: "Aktywacja", grid: "KO01XH", active: false, refs: [["POTA", "PL-0371"], ["WWFF", "SPFF-0049"]], qsos: 1 },
      { id: 7, callsign: "SQ8BWA", name: "Dom", grid: "KO11BB44", active: true, refs: [], qsos: 1 }],
    open_url: () => null, knob_config: () => null, cached_grids: a => Object.fromEntries(a.calls.filter(c => c === "SP9ZZZ").map(c => [c, "KN09XX"])),
    map_tile: a => { (F.tiles ??= []).push(`${a.z}/${a.x}/${a.y}`); return "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNgAAAAAgAB4iG8MwAAAABJRU5ErkJggg=="; },
    cat_set_powerstat: a => { setTimeout(() => F.emitCat({ type: "power", on: !a.on, pending: a.on }), 10); setTimeout(() => F.emitCat({ type: "power", on: a.on }), 60); return null; },
    cat_set_ptt: a => { setTimeout(() => F.emitCat({ type: "ptt", on: a.on, ok: true }), 10); return null; },
    delete_location: a => { const i = F.locs.findIndex(x => x.id === a.id); if (F.locs[i].qsos) return Promise.reject("loc.err.used|" + F.locs[i].qsos); F.locs.splice(i, 1); return null; },
    update_location: a => { const l = F.locs.find(x => x.id === a.id); if (!a.name.trim()) return Promise.reject("loc.err.name|");
      if (a.active) for (const x of F.locs) if (x.callsign === l.callsign) x.active = false;
      const patch = !!l.station_id && (l.name !== a.name || (l.qth || "") !== a.qth);
      Object.assign(l, { name: a.name, qth: a.qth, active: a.active || l.active, patch }); return patch; },
    // przeniesienie (24.11): próba — klasyfikacja jak sync::move_qsos; naprawdę — liczba przeniesionych
    move_qsos: a => ({ local: ["2026-11-20 10:00 TE5TAA 20m"], wavelog: ["2026-11-17 09:00 TE5THD 20m"], same: [],
      blocked: [["u5", "2026-11-18 09:00 TE5TMT 20m", "w Wavelogu: LoTW wysłana"]], done: a.dryRun ? 0 : 2 }),
    // nowa lokalizacja (24.11): ta sama co istniejąca (lokator do 6 znaków + referencje) → błąd jak z db::add_location
    add_location: a => {
      const l = a.loc, refs = [["POTA", l.pota], ["WWFF", l.wwff], ["SOTA", l.sota]].filter(r => r[1]).map(r => [r[0], r[1].toUpperCase()]);
      const dup = F.locs.find(x => x.callsign === l.callsign && x.grid.slice(0, 6) === l.grid.slice(0, 6) && JSON.stringify(x.refs) === JSON.stringify(refs));
      if (dup) return Promise.reject("loc.err.dup|" + dup.name);
      const id = 20 + F.locs.length;
      if (l.active) for (const x of F.locs) if (x.callsign === l.callsign) x.active = false;
      F.locs.push({ id, callsign: l.callsign, name: l.name || "Aktywacja", grid: l.grid, active: l.active, refs, qsos: 0, account_id: l.account_id, station_id: null, pending: !!l.account_id });
      return { id, pending: !!l.account_id };
    },
    list_qsos: () => F.synced ? [q("u9", "TE5TWL", "2026-11-18T20:00:00.000Z", "ok"), ...F.qsos] : F.qsos,
    list_accounts: () => F.accounts, sync_running: () => false, list_pending: () => F.pending,
    udp_config: () => null, cat_config: () => null,
    cat_models: () => [{ id: 1, mfg: "Hamlib", model: "Dummy", status: "Stable" }, { id: 1035, mfg: "Yaesu", model: "FT-991", status: "Stable" },
      { id: 1042, mfg: "Yaesu", model: "FTDX-10", status: "Stable" }, { id: 1051, mfg: "Yaesu", model: "FTX-1", status: "Beta" }],
    cat_ports: () => [{ port: "COM5", name: "Silicon Labs Dual CP2105 USB to UART Bridge: Enhanced COM Port" }, { port: "COM6", name: "Silicon Labs Dual CP2105 USB to UART Bridge: Standard COM Port" }], cat_set_freq: () => null, cat_set_mode: () => null, cat_set_power: () => null,
    ref_catalogs: () => ({ PGA: { n: 2482, date: "2026-12-01" }, POTA: { n: 106146, date: "2026-12-01", prefixes: ["PL", "US"] }, WWFF: { n: 69771, date: "2026-12-01" } }),
    ref_names: a => Object.fromEntries(a.refs.map(([p, r]) => [`${p} ${r}`, { "SPFF-0049": ["Kazimierski Landscape Park", 1, "SPFF"], "SPFF-0001": ["Stary obszar", 0, "SPFF"],
      "PL-0371": ["Kazimierski Landscape Park", 1, "PL-LU"], "PL-0993": ["Bielańsko-Tyniecki Landscape Park", 1, "PL-MA", "JO90wb"],
      "LLPL-0044": ["Zalew Zakrzówek", 1, "Małopolskie, Poland", "JO90wa"], "PL-0675": ["Las Lipowy Obrożyska Nature Reserve", 1, "PL-MA", "KN09kk"],
      "PL-0251": ["Popradzki Landscape Park", 1, "PL-MA", "KN09jl"], "SPFF-0026": ["Bielansko-Tyniecki Landscape Park", 1, "SPFF", "JO90wb", "V"] }[r] ?? null])),
    ref_catalogs_refresh: () => null,
    app_info: () => ({ version: "0.1.0 · abc1234 · 2026-12-01", data_dir: "/dom/dane", log: "/dom/dane/log4wave.log" }),
    update_check: () => F.update ?? { latest: "0.1.0", current: "0.1.0", newer: false, url: "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.0" },
    open_data_dir: () => null,
    backup_list: () => ({ dir: "/dom/kopie", db: "~/dom/log.sqlite", items: F.backups ??= [{ name: "log-dzienna-20261121-180000Z.sqlite.gz", path: "/dom/kopie/x", size: 10485760, created: "2026-11-01T18:00:00Z", kind: "dzienna" },
      { name: "log-przed-schematem-5-20261121-170000Z.sqlite.gz", path: "/dom/kopie/y", size: 9437184, created: "2026-11-21T17:00:00Z", kind: "przed-schematem-5" }] }),
    backup_now: () => { const k = { name: "log-reczna-20261121-190000Z.sqlite.gz", path: "/dom/kopie/z", size: 10485760, created: "2026-11-21T19:00:00Z", kind: "reczna" };
      F.backups.unshift(k); return k; },
    add_qso: a => { (F.unsent ??= []).push("new-" + a.q.callsign); return "new-" + a.q.callsign; }, update_qso: () => "wait", delete_qsos: a => a.uuids.length,
    sync_start: a => {
      const dry = a.dryRun;
      if (a.pushOnly) {   // sama wysyłka: to, co zapisane od ostatniej; „bez sieci” — przerwana, nic nie wysłane
        F.pushCalls = (F.pushCalls || 0) + 1;
        const un = F.unsent || [], off = !!F.offline;
        setTimeout(() => {
          emit({ type: "start", accounts: [1], dry_run: false, mode: "push" });
          const st = F.onPush ? F.onPush() : { created: 0, errors: 0 };   // zakładanie stacji dla nowych lokalizacji
          emit({ type: "report", account: 1, name: "SQ8BWM", mode: "push", report: { mode: "push", interrupted: off && un.length > 0, stations_created: bucket(st.created),
            states: off ? [] : un.map(u => [u, "ok"]), fields_changed: false, posted: bucket(off ? 0 : un.length), post_dup_linked: bucket(0),
            patched: bucket(0), deleted_remote: bucket(0), plan_post: un.length, plan_patch: 0, plan_delete: 0, errors: bucket((off && un.length ? 1 : 0) + st.errors) } });
          emit({ type: "done", dry_run: false, mode: "push" });
          if (!off) F.unsent = [];
        }, 5);
        return "started";
      }
      if (F.failFast) {   // błąd w ułamku sekundy: „error” i „done” przychodzą, ZANIM sync_start odpowie (20.11, aplikacja)
        emit({ type: "start", accounts: a.accounts, dry_run: dry });
        emit({ type: "error", account: 1, name: "SQ8BWM", message: "brak tokenu konta 1 w sejfie haseł" });
        emit({ type: "done", dry_run: dry });
        return null;
      }
      setTimeout(() => emit({ type: "start", accounts: a.accounts, dry_run: dry }), 10);
      setTimeout(() => emit({ type: "progress", account: 1, stage: "download", n: 5000, total: 28394 }), 30);
      F.hold = new Promise(r => { F.release = r; });   // test sprawdza pasek stanu w trakcie, potem zwalnia
      F.hold.then(() => {
        if (!dry) { F.synced = true; F.accounts[0].last_sync = "2026-11-20T12:00:00.000Z"; F.accounts[0].last_result = JSON.stringify({ remote_total: 28394, errors: 0 }); }
        emit({ type: "report", account: 1, name: "SQ8BWM", report: report(dry) });
        emit({ type: "done", dry_run: dry });
      });
      return null;
    },
    resolve: a => { F.pending = F.pending.filter(p => !a.uuids.includes(p.uuid)); return a.uuids.length; },
    add_account: a => { if (a.operator && !a.club) throw "acc.err.club_confirm|SQ8ABC|" + a.operator;   // pierwszy token właściciela z operatorem
      const acc = { id: 2, name: a.name || "SQ8ABC", base_url: a.url, owner: "SQ8ABC", user_id: 2, scopes: "", last_sync: null, last_result: null, operator: a.operator || null, stations: null };
      F.accounts.push(acc); return { account: acc, missing: ["qso:delete"] }; },
    replace_token: a => { if (a.token.includes("b")) throw "acc.err.token_other|SQ8BWA|SQ8BWM";
      const acc = F.accounts.find(x => x.id === a.id); acc.scopes = "qso:read qso:write qso:delete station:read station:write"; return { account: acc, missing: [] }; },
    remove_account: a => { F.accounts = F.accounts.filter(x => x.id !== a.id); return null; },
    lookup_call: a => (F.lookup || {})[a.call] ?? null,
    udp_out_config: () => null, dxc_config: () => null, dxc_send: () => null, udp_resend: a => ({ sent: a.uuids.length, errors: [] }),
    lookup_photo: a => F.photo || Promise.reject("brak"),
    set_account_operator: a => { F.accounts.find(x => x.id === a.id).operator = a.operator; return null; },
    rename_account: a => { F.accounts.find(x => x.id === a.id).name = a.name; return null; },
    account_stations: () => [{ id: 6, name: "SN0LPU — Dom", callsign: "SN0LPU", grid: "KO11BB", active: false, selected: true, default: true, location: "Dom" },
      { id: 1, name: "SN0LPU — Puławy (klub)", callsign: "SN0LPU", grid: "KO01XJ", active: true, selected: false, default: false, location: null }],
    set_account_stations: a => { F.accounts.find(x => x.id === a.id).stations = a.stations ? JSON.stringify(a.stations) : null; return null; },
  };
  F.handlers = handlers;   // podmiana polecenia w jednym sprawdzeniu (np. brak rigctld)
  F.emitEv = (name, p) => (F.listeners[name] || []).forEach(cb => cb({ payload: p }));
  F.emitCat = p => (F.listeners.cat || []).forEach(cb => cb({ payload: p }));
  window.__TAURI__ = {
    core: { invoke: (cmd, args) => { F.calls.push([cmd, JSON.parse(JSON.stringify(args ?? null))]);
      return handlers[cmd] ? Promise.resolve(handlers[cmd](args || {})) : Promise.reject("brak polecenia " + cmd); } },
    event: { listen: (name, cb) => { (F.listeners[name] ??= []).push(cb); return Promise.resolve(() => {}); } },
  };
}

async function open(lang = "pl") {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(fakeBackend, lang);
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/makieta/index.html`); await sleep(400);
  return { p, errors };
}
const calls = (p, cmd) => p.evaluate(c => window.FAKE.calls.filter(x => x[0] === c).map(x => x[1]), cmd);

console.log("start:");
const { p, errors } = await open();
ok(await p.evaluate(() => typeof syncStatus === "function" && APP), "aplikacja z udawaną częścią systemową, app.js wczytany");
ok(await p.evaluate(() => document.documentElement.classList.contains("app") && !/MAKIETA|ostatnie QSO z QLoga/.test($("status").innerText)
   && !$("statusnote").hasAttribute("data-i18n")), "pasek stanu bez napisów makiety (24.11)");
ok(await p.$eval("#syncbadge", e => !e.hidden && e.textContent === "4"), "⟳ z liczbą spraw do decyzji: 4");
ok(await p.evaluate(() => [...document.querySelectorAll("#rows td span")].some(s => s.textContent === "?" && /do decyzji/.test(s.title))), "w logu „?” przy łączności do decyzji");

for (const font of ["", "DejaVu Sans"]) {   // najmniejsze okno, liczba spraw na ⟳, najdłuższa lokalizacja, szersza czcionka
  await p.setViewport({ width: 1200, height: 600 });
  await p.evaluate(f => { if (f) document.documentElement.style.setProperty("--font-ui", f); const s = $("location"); s.value = "6"; s.dispatchEvent(new Event("change")); }, font);
  await sleep(100);
  const w = await p.evaluate(() => ({ doc: document.documentElement.scrollWidth, right: $("syncbtn").getBoundingClientRect().right }));
  ok(w.doc <= 1200 && w.right <= 1200, `1200 px${font ? " (" + font + ")" : ""}, lokalizacja z referencjami, ⟳4: strona ${w.doc}, ⟳ do ${Math.round(w.right)} px`);
  // domyślne okno 1500 × 900 (30.11, Marek: „żeby w domyślnej wielkości okna pasek się nie łamał”): jeden wiersz, nawet
  // z operatorem, UDP i liczbą spraw — węższa lista lokalizacji; przy 1200 px — łamanie (.wrap), nic nie wystaje (wyżej)
  await p.setViewport({ width: 1500, height: 900 });
  const hid = await p.evaluate(() => { const h = [$("opbox").hidden, $("udptog").hidden]; $("opbox").hidden = false; $("udptog").hidden = false; return h; }); await sleep(150);
  const one = await p.evaluate(() => ({ wrap: $("top").classList.contains("wrap"), h: Math.round($("top").getBoundingClientRect().height),
    loc: Math.round($("location").getBoundingClientRect().width), right: Math.round($("syncbadge").getBoundingClientRect().right), doc: document.documentElement.scrollWidth }));
  // domyślna czcionka: jeden wiersz także w najszerszym stanie (bez radia: listy pasma i emisji + „brak CAT”); szersza czcionka
  // (DejaVu Sans) w tym stanie — łamanie zamiast wystawania, jak przy 1200 px
  if (!font) ok(!one.wrap && one.h < 60 && one.right <= 1500 && one.doc <= 1500, `1500 px, bez radia, z operatorem, UDP i ⟳4 — pasek w jednym wierszu (${JSON.stringify(one)})`);
  else ok(one.right <= 1500 && one.doc <= 1500, `1500 px (${font}) — nic nie wystaje (${one.wrap ? "łamanie" : "jeden wiersz"})`);
  await p.evaluate(h => { [$("opbox").hidden, $("udptog").hidden] = h; }, hid); await p.setViewport({ width: 1200, height: 600 }); await sleep(100);   // dalej jak dotąd
}
await p.evaluate(() => { document.documentElement.style.removeProperty("--font-ui"); const s = $("location"); s.value = "5"; s.dispatchEvent(new Event("change")); });
await p.setViewport({ width: 1500, height: 900 });

console.log("pierwsza synchronizacja = próba:");
// tylko pełne synchronizacje — wysyłka (pushOnly) uruchamia się sama przy starcie i po zapisach, w dowolnej chwili testu
// (1.12: test raz przechodził, raz nie — „drugi klik w trakcie…”, „Synchronizuj naprawdę → bez próby”)
const fullSyncs = async p => (await calls(p, "sync_start")).filter(x => !x.pushOnly);
await p.click("#call"); await p.type("#call", "TE5TXY"); await p.type("#name", "Formularz");
await p.click("#syncbtn"); await sleep(150);
let st = await fullSyncs(p);
ok(st.length === 1 && st[0].dryRun === true && JSON.stringify(st[0].accounts) === "[1]", `konto bez synchronizacji → próba: ${JSON.stringify(st[0])}`);
const during = await p.$eval("#syncstat", e => e.textContent);
ok(/próba/.test(during) && /pobieranie 5000 \/ 28394/.test(during), `pasek stanu w trakcie: „${during}”`);
ok(await p.$eval("#syncbtn", e => e.classList.contains("run")), "przycisk oznaczony jako działający");
const prog = await p.evaluate(() => ({ open: !$("syncbg").hidden, txt: $("syncbody").innerText, v: $("syncprog")?.value, max: $("syncprog")?.max }));
ok(prog.open && /PRÓBA/.test(prog.txt) && /pobieranie 5000 \/ 28394/.test(prog.txt) && prog.v === 5000 && prog.max === 28394,
   `okno postępu od razu, z paskiem (${prog.v} / ${prog.max})`);
await p.click("#syncbtn"); await sleep(50);
ok((await fullSyncs(p)).length === 1, "drugi klik w trakcie nic nie uruchamia");
await p.evaluate(() => window.FAKE.release()); await sleep(200);
const rep = await p.evaluate(() => ({ open: !$("syncbg").hidden, body: $("syncbody").innerText, real: !!$("syncreal") }));
ok(rep.open && /PRÓBA/.test(rep.body) && rep.real, "raport próby otwarty sam, z ostrzeżeniem i „Synchronizuj naprawdę”");
ok(/łączności w Wavelogu\s+28394/.test(rep.body) && /do wysłania: nowe\s+1/.test(rep.body) && /\(różnice, nic nie nadpisano: Imię 1\)/.test(rep.body), "liczby i plan wysyłki w raporcie");
ok((await calls(p, "list_qsos")).length === 1, "po próbie log nie jest przeładowywany");

console.log("naprawdę:");
await p.click("#syncreal"); await sleep(100);
st = await fullSyncs(p);
ok(st.length === 2 && st[1].dryRun === false, "„Synchronizuj naprawdę” → bez próby");
await p.evaluate(() => window.FAKE.release()); await sleep(300);
ok((await calls(p, "list_qsos")).length === 2 && (await calls(p, "list_locations")).length === 2, "po synchronizacji log i lokalizacje z bazy na nowo");
ok(await p.evaluate(() => log.some(q => q.callsign === "TE5TWL")), "łączność dopisana z Waveloga widoczna w logu");
ok(await p.evaluate(() => $("call").value === "TE5TXY" && $("name").value === "Formularz"), "formularz nietknięty");
ok(await p.$eval("#syncstat", e => /Wavelog ✓/.test(e.textContent) && /4 sprawy do decyzji/.test(e.textContent)), "pasek stanu: ✓ i liczba spraw");
ok(await p.$eval("#syncbg", e => e.hidden), "bez nowych spraw okno postępu znika, raport się nie otwiera");
await p.click("#syncstat"); await sleep(100);
ok(await p.evaluate(() => !$("syncbg").hidden && /wysłane nowe\s+1/.test($("syncbody").innerText)), "klik w pasek stanu → raport ostatniej synchronizacji");
await p.keyboard.press("Escape"); await sleep(50);
ok(await p.$eval("#syncbg", e => e.hidden), "Esc zamyka raport");

console.log("do decyzji:");
await p.click("#syncbadge"); await sleep(150);
const dec = await p.evaluate(() => $("decbody").innerText);
ok(!(await p.$eval("#decbg", e => e.hidden)) && /Konflikty \(1\)/.test(dec) && /Janek/.test(dec) && /Jan K\./.test(dec), "okno: konflikt z polami tutaj / Wavelog");
ok(/Oznaczone jako wysłane, a w Wavelogu ich nie ma \(2\)/.test(dec) && /Zaimportowane, nigdy niewysłane \(1\)/.test(dec), "grupy: brakujące (2), niewysłane (1)");
// okno decyzji bywa przerysowane (odświeżenie listy) między wyszukaniem a kliknięciem — przy obciążeniu „Node is detached”
for (let i = 0; ; i++) { try { await p.click('button[data-act="keep_mine"]'); break; } catch (e) { if (i > 4 || !/detached|not clickable/.test(String(e))) throw e; await sleep(100); } }
await sleep(150);
let rs = await calls(p, "resolve");
ok(rs.length === 1 && rs[0].action === "keep_mine" && JSON.stringify(rs[0].uuids) === '["u2"]', "„Zostaw moje” → resolve keep_mine u2");
ok(await p.evaluate(() => log.find(q => q.uuid === "u2").sync === "wait") && await p.$eval("#syncbadge", e => e.textContent === "3"), "w logu ⏳, liczba spraw 3");
await p.click('.decsec[data-st="missing"] button[data-bulk="send"]'); await sleep(100);
ok(/Nic nie jest zaznaczone/.test(await p.evaluate(() => document.getElementById("uidlg")?.innerText || "")), "grupowo bez zaznaczenia → komunikat");
await p.keyboard.press("Escape"); await sleep(50);
await p.click('input[data-all="missing"]'); await sleep(50);
ok(await p.$eval('[data-cnt="missing"]', e => e.textContent === "zaznaczone: 2"), "„Zaznacz wszystkie” w grupie → 2");
await p.click('.decsec[data-st="missing"] button[data-bulk="send"]'); await sleep(100);
ok(/Wysłać 2 łączności/.test(await p.evaluate(() => document.getElementById("uidlg")?.innerText || "")), "potwierdzenie z liczbą");
await p.click("#uidlg-ok"); await sleep(200);
rs = await calls(p, "resolve");
ok(rs.length === 2 && rs[1].action === "send" && JSON.stringify(rs[1].uuids.sort()) === '["u3","u4"]', "→ resolve send u3, u4");
ok(!(await p.evaluate(() => $("decbody").innerText)).includes("Oznaczone jako wysłane") && await p.$eval("#syncbadge", e => e.textContent === "1"), "grupa zniknęła, liczba spraw 1");
await p.keyboard.press("Escape"); await sleep(50);

console.log("konta w ustawieniach:");
await p.click("#setbtn"); await p.click('#setnav button[data-sec="wavelog"]'); await sleep(100);
const wl = await p.evaluate(() => $("setmenu").innerText);
ok(/SQ8BWM/.test(wl) && /28394 w Wavelogu · błędy: 0/.test(wl), "konto z wynikiem ostatniej synchronizacji");
await p.type("#wlurl", "http://127.0.0.1:9/index.php");
ok(await p.$eval("#wltoken", e => e.type === "text"), "pole tokenu jawne przy wpisywaniu");
for (const [v, re, what] of [["Zupełnie co innego", /chyba nie on/, "inny tekst"], ["wl0123abcd", /starego API \(v1/, "klucz v1"], ["wl2_ab", null, "początek tokenu v2"]]) {
  await p.$eval("#wltoken", (e, v) => { e.value = v; e.dispatchEvent(new Event("input", { bubbles: true })); }, v);
  const c = await p.$eval("#wltokencheck", e => e.hidden ? "" : e.textContent);
  ok(re ? re.test(c) : c === "", `od razu: ${what} → ${c || "bez uwag"}`);
}
await p.type("#wlop", " sq8bwm ");
await p.$eval("#wltoken", e => { e.value = ""; }); await p.type("#wltoken", "wl2_" + "a".repeat(40));
await p.focus("#wltoken"); await p.keyboard.press("Enter"); await sleep(200);
// pierwszy token właściciela z operatorem (30.11): pytanie, czy to token klubowy; „Nie — poprawię” — nic nie zapisane, kursor w „Operator”
const q1 = await p.evaluate(() => $("uidlg")?.innerText || "");
ok(/Token stacji klubowej SQ8ABC\?/.test(q1) && /Właścicielem tokenu jest SQ8ABC/.test(q1) && /operatorem jest SQ8BWM/.test(q1), `pytanie o token klubowy: ${q1.replace(/\n/g, " | ").slice(0, 120)}`);
await p.click("#uidlg-cancel"); await sleep(150);
ok((await calls(p, "add_account")).length === 1 && await p.evaluate(() => document.activeElement.id === "wlop" && $("wltoken").value.length === 44 && !/SQ8ABC/.test($("setmenu").innerText)),
   "„Nie — poprawię”: konto nie dodane, token zostaje w polu, kursor w „Operator”");
await p.focus("#wltoken"); await p.keyboard.press("Enter"); await sleep(200);
await p.click("#uidlg-ok"); await sleep(200);
const add = await calls(p, "add_account");
ok(add.length === 3 && add[2].club === true && add[0].club === undefined && add[2].token === "wl2_" + "a".repeat(40) && add[2].name === null, "Enter w polu tokenu → add_account; „Tak, token klubowy” → ponownie z club: true");
ok(add[2].operator === "SQ8BWM", `operator (token klubowy) przekazany wielkimi literami: ${add[2].operator}`);
ok(/qso:delete/.test(await p.evaluate(() => document.getElementById("uidlg")?.innerText || "")), "okno: konto dodane, brakujący zakres");
await p.click("#uidlg-ok"); await sleep(100);
ok(await p.$eval("#wltoken", e => e.value === "") && /SQ8ABC/.test(await p.evaluate(() => $("setmenu").innerText)), "pole tokenu wyczyszczone, nowe konto na liście");
ok(!(await p.$('button[data-wl-dry="2"]')) && /Pierwsza \(próba\)/.test(await p.$eval('button[data-wl-sync="2"]', e => e.textContent)),
  "nowe konto: jeden przycisk „Pierwsza (próba)”");
// konta jako karty pogrupowane według operatora (27.11): SQ8BWM osobiste i token SQ8ABC z operatorem SQ8BWM — jedna grupa
const cards = await p.evaluate(() => [...document.querySelectorAll("#setmenu .wlgroup")].map(g => [g.querySelector(".wlop").textContent,
  [...g.querySelectorAll(".wlcard")].map(c => c.querySelector("b").textContent + " — " + c.querySelector(".wlhead .meta").textContent.replace("✎", "").trim())]));
ok(JSON.stringify(cards) === JSON.stringify([["Operator SQ8BWM", ["SQ8BWM — konto osobiste SQ8BWM", "SQ8ABC — token klubowy SQ8ABC · operator SQ8BWM"]]]),
   `karty w grupie operatora: ${JSON.stringify(cards)}`);
ok(await p.evaluate(() => { const m = $("setmenu"); return m.scrollWidth <= m.clientWidth + 1; }), "okno bez przewijania w bok");
// wymiana tokenu z karty (30.11, Marek: „jako edytuj”): okno z polem, cudzy token — odmowa z wyjaśnieniem, właściwy — uprawnienia
await p.click('button[data-wl-token="1"]'); await sleep(100);
ok(/Nowy token — SQ8BWM/.test(await p.evaluate(() => $("uidlg").innerText)) && await p.$eval("#uidlg-input", e => e.value === ""), "🔑 Token: okno z pustym polem");
await p.$eval("#uidlg-input", e => { e.value = " wl2_" + "b".repeat(40) + " "; }); await p.click("#uidlg-ok"); await sleep(200);
ok(/To token użytkownika SQ8BWA, a konto należy do SQ8BWM — nic nie zmieniłam/.test(await p.evaluate(() => $("uidlg")?.innerText || "")), "cudzy token — odmowa z wyjaśnieniem");
await p.click("#uidlg-ok"); await sleep(80);
await p.click('button[data-wl-token="1"]'); await sleep(100);
await p.$eval("#uidlg-input", e => { e.value = "wl2_" + "c".repeat(40); }); await p.click("#uidlg-ok"); await sleep(200);
const rt = (await calls(p, "replace_token")).at(-1);
ok(rt.id === 1 && rt.token === "wl2_" + "c".repeat(40) && /wymieniony.*station:write/s.test(await p.evaluate(() => $("uidlg")?.innerText || "")), `właściwy token → replace_token ${JSON.stringify({ id: rt.id })}, okno z uprawnieniami`);
await p.click("#uidlg-ok"); await sleep(80);
await p.click('button[data-wl-name="2"]'); await sleep(100);
ok(await p.$eval("#uidlg-input", e => e.value === "SQ8ABC"), "✎ przy nazwie: pole z obecną nazwą");
await p.$eval("#uidlg-input", e => { e.value = "  SN0LPU op SQ8BWM "; }); await p.click("#uidlg-ok"); await sleep(200);
const ren = await calls(p, "rename_account");
ok(ren.length === 1 && ren[0].id === 2 && ren[0].name === "SN0LPU op SQ8BWM" && /SN0LPU op SQ8BWM/.test(await p.evaluate(() => $("setmenu").innerText)),
   `zmiana nazwy → rename_account ${JSON.stringify(ren[0])}, nowa nazwa na karcie`);
ok(/stacje odpowiadające lokalizacjom/.test(await p.evaluate(() => $("setmenu").innerText)), "konto z operatorem (klubowe): „stacje odpowiadające lokalizacjom”");
await p.click('button[data-wl-del="2"]'); await sleep(100);
ok(await p.evaluate(() => document.activeElement.id === "uidlg-cancel"), "usuwanie: domyślnie „Anuluj”");
await p.click("#uidlg-ok"); await sleep(200);
ok((await calls(p, "remove_account")).map(x => x.id).join() === "2" && !/SQ8ABC/.test(await p.evaluate(() => $("setmenu").innerText)), "konto usunięte");
ok(!!(await p.$('button[data-wl-dry="1"]')) && /Synchronizuj/.test(await p.$eval('button[data-wl-sync="1"]', e => e.textContent)),
  "konto po synchronizacji: „Synchronizuj” i „Próba”");
ok(/wszystkie stacje/.test(await p.evaluate(() => $("setmenu").innerText)), "konto osobiste: „wszystkie stacje”");
await p.click('button[data-wl-st="1"]'); await sleep(150);
const stTxt = await p.evaluate(() => $("stdlg")?.innerText || "");
ok(/Dom/.test(stTxt) && /domyślnie pominięta/.test(stTxt) && /nowa lokalizacja/.test(stTxt), "okno stacji: lista z lokalizacjami, domyślnie pominięta");
ok(await p.$eval('#stdlg input[data-st="6"]', e => e.checked) && !(await p.$eval('#stdlg input[data-st="1"]', e => e.checked)), "zaznaczenie jak z części systemowej");
await p.click('#stdlg input[data-st="1"]'); await p.click("#stok"); await sleep(150);
let sst = await calls(p, "set_account_stations");
ok(sst.length === 1 && JSON.stringify(sst[0].stations) === "[6,1]" && !(await p.$("#stdlg")) && /wybrane 2 stacje/.test(await p.evaluate(() => $("setmenu").innerText)),
  `zapis wyboru: ${JSON.stringify(sst[0]?.stations)}, na liście „wybrane 2 stacje”`);
await p.click('button[data-wl-st="1"]'); await sleep(150); await p.click("#stdef"); await sleep(150);
sst = await calls(p, "set_account_stations");
ok(sst.length === 2 && sst[1].stations === null && /wszystkie stacje/.test(await p.evaluate(() => $("setmenu").innerText)), "„Domyślnie” → null");
await p.click('button[data-wl-st="1"]'); await sleep(150); await p.keyboard.press("Escape"); await sleep(50);
ok(!(await p.$("#stdlg")) && (await calls(p, "set_account_stations")).length === 2, "Escape zamyka okno stacji bez zapisu");
await p.click('button[data-wl-op="1"]'); await sleep(100);
ok(await p.$eval("#uidlg-input", e => e.value === ""), "operator konta osobistego: pole puste");
await p.$eval("#uidlg-input", e => { e.value = "sq8bwm"; }); await p.click("#uidlg-ok"); await sleep(200);
let sop = await calls(p, "set_account_operator");
ok(sop.length === 1 && sop[0].id === 1 && sop[0].operator === "SQ8BWM" && /operator SQ8BWM/.test(await p.evaluate(() => $("setmenu").innerText)), "✎ → set_account_operator, operator na liście kont");
await p.click('button[data-wl-op="1"]'); await sleep(100);
ok(await p.$eval("#uidlg-input", e => e.value === "SQ8BWM"), "zmiana operatora: pole z obecnym");
await p.$eval("#uidlg-input", e => { e.value = " "; }); await p.click("#uidlg-ok"); await sleep(200);
sop = await calls(p, "set_account_operator");
ok(sop.length === 2 && sop[1].operator === null && !/operator SQ8BWM/.test(await p.evaluate(() => $("setmenu").innerText)), "puste pole → konto osobiste (null)");
await p.keyboard.press("Escape"); await sleep(50);

console.log("znak bez konta Waveloga:");
const na = await p.evaluate(() => { $("call").value = ""; $("search").value = ""; log.push({ ...log[0], uuid: "na1", _id: 99999, callsign: "TE5TNA", st: "SN0LPU", sync: "noacc" }); logChanged(); render();
  const r = [...document.querySelectorAll("#rows tr")].find(tr => tr.innerText.includes("TE5TNA")); const sp = r && [...r.querySelectorAll("span[title]")].find(s => s.textContent === "—");
  const out = sp ? sp.title : null; log.splice(log.findIndex(x => x.uuid === "na1"), 1); logChanged(); render(); return out; });
ok(na && /SN0LPU/.test(na) && /token klubowy/.test(na), `„—” zamiast ⏳, podpowiedź: ${na}`);

console.log("edycja i zmiana masowa w aplikacji (stan wysyłki z bazy):");
// 20.11: nowa funkcja zapisu zmiany nazywała się jak istniejąca saveEdit() okna edycji → w aplikacji nieskończona
// rekurencja, edycja nic nie zapisywała (makieta tego nie widziała — tam zapis idzie inną ścieżką)
await p.evaluate(() => { $("call").value = ""; render(); });
await p.evaluate(() => { const q = log.find(x => x.uuid === "u1"); sel.clear(); sel.add(q._id); paintSel(); openEdit(q._id); });
await sleep(100);
await p.$eval("#e_name", e => { e.value = "Zmienione"; }); await p.focus("#e_name"); await p.keyboard.press("Enter"); await sleep(150);
let up = await calls(p, "update_qso");
ok(up.length === 1 && up[0].uuid === "u1" && up[0].q.name === "Zmienione" && await p.$eval("#editbg", e => e.hidden), "okno edycji: Enter → update_qso, okno zamknięte");
ok(await p.evaluate(() => log.find(x => x.uuid === "u1").sync === "wait"), "stan z odpowiedzi bazy (⏳)");
await p.evaluate(() => { sel.clear(); for (const q of log.filter(x => ["u1", "u9"].includes(x.uuid))) sel.add(q._id); paintSel(); openBulk(); });
await sleep(100);
await p.evaluate(() => { const f = $("b_field"); f.value = "comment"; f.dispatchEvent(new Event("change")); });
await sleep(50);
await p.$eval("#b_val", e => { e.value = "masowo"; e.dispatchEvent(new Event("input")); });
await p.evaluate(() => $("b_apply").click()); await sleep(200);
up = await calls(p, "update_qso");
ok(up.length === 3 && up.slice(1).every(x => x.q.comment === "masowo"), `zmiana masowa: update_qso ×${up.length - 1}`);
await p.evaluate(() => { sel.clear(); paintSel(); });

console.log("dane o korespondencie z Waveloga:");
{
  await p.evaluate(png => {
    window.FAKE.photo = png;
    window.FAKE.lookup = {
      SP9JMP: { call: "SP9JMP", dxcc: "Poland", flag: "🇵🇱", cont: "EU", cqz: 15, ituz: 28, lotw_days: 3, account: "SQ8BWM", cached: false, fetched_at: "2026-11-23T18:00:00Z",
        callbook: { source: "HamQTH", name: "Janek", qth: "Kraków", grid: "KN09XX", email: "", address: "", photo: "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg" }, callbook_error: null },
      TE5TNO: { noaccount: true } };
  }, "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==");
  await p.evaluate(() => { $("call").value = ""; $("name").value = ""; $("qth").value = ""; $("grid").value = ""; for (const k of Object.keys(autoFilled)) autoFilled[k] = ""; showInfo(); });
  await p.click("#call"); await p.type("#call", "SQ8"); await sleep(1100);
  ok(!(await calls(p, "lookup_call")).some(x => x.call === "SQ8"), "niepełny znak (SQ8) — bez wyszukiwania");
  await p.evaluate(() => { $("call").value = ""; showInfo(); });
  await p.type("#call", "SP9JMP"); await sleep(1100);
  const lkc = (await calls(p, "lookup_call")).filter(x => x.call === "SP9JMP");
  ok(lkc.length === 1 && lkc[0].cacheDays === 10, `jedno pytanie po pisaniu (opóźnione), pamięć 10 dni: ${JSON.stringify(lkc)}`);
  const box = await p.evaluate(() => $("lkbox")?.innerText || "");
  ok(/Poland/.test(box) && /CQ 15/.test(box) && /Janek/.test(box) && /Kraków/.test(box) && /HamQTH przez Wavelog \(SQ8BWM\)/.test(box) && /LoTW: ostatnie wgranie 3 dni temu/.test(box),
     `panel: ${box.replace(/\n/g, " | ")}`);
  ok(await p.evaluate(() => $("name").value === "Janek" && $("qth").value === "Kraków" && $("grid").value === "KN09XX"), "brakujące pola z callbooka (znak spoza logu)");
  ok(/km/.test(await p.evaluate(() => $("lkdist").innerText)), "lokator z callbooka → odległość");
  ok(await p.evaluate(() => !!$("lkphoto") && $("lkphoto").src.startsWith("data:image/png")), "miniatura zdjęcia");
  ok((await calls(p, "lookup_photo")).map(x => x.url).join() === "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg", "zdjęcie pobrane przez program (raz)");
  await p.focus("#call"); await p.keyboard.press("Tab"); await sleep(100); await p.focus("#call"); await p.keyboard.press("Tab"); await sleep(100);
  ok(await p.evaluate(() => $("info").querySelectorAll("#lkbox").length === 1), "dwa razy Tab z pola znaku — blok z Waveloga nadal jeden");
  await p.focus("#call");
  await p.click("#lkphoto"); await sleep(100);
  ok(await p.evaluate(() => !!$("photobg") && /SP9JMP — Janek/.test($("photobg").innerText) && document.activeElement.id === "photobg"), "klik → zdjęcie w pełnym rozmiarze");
  await p.keyboard.press("Escape"); await sleep(50);
  ok(await p.evaluate(() => !$("photobg") && $("call").value === "SP9JMP"), "Esc zamyka zdjęcie, formularz bez zmian");
  await p.evaluate(() => showInfo()); await sleep(500);
  ok((await calls(p, "lookup_call")).filter(x => x.call === "SP9JMP").length === 1, "ponowne rysowanie panelu — bez nowego pytania (pamięć w oknie)");
  await p.evaluate(() => { $("call").value = ""; for (const id of ["name", "qth", "grid"]) $(id).value = ""; for (const k of Object.keys(autoFilled)) autoFilled[k] = ""; showInfo(); });
  await p.type("#call", "TE5TNO"); await sleep(1100);
  ok(/lookup:read/.test(await p.evaluate(() => $("lkbox")?.innerText || "")), "bez konta z lookup:read — wskazówka zamiast błędu");
  // tryb „po opuszczeniu pola znaku” (jak start czasu łączności) i własna przerwa
  await p.evaluate(() => { localStorage.setItem("makieta-zrodla-opcje", JSON.stringify({ ...lookupCfg(), trigger: "blur" })); $("call").value = ""; showInfo(); });
  await p.click("#call"); await p.type("#call", "SP9ABC"); await sleep(1100);
  ok(!(await calls(p, "lookup_call")).some(x => x.call === "SP9ABC"), "tryb „po opuszczeniu pola”: w trakcie pisania bez wyszukiwania");
  await p.keyboard.press("Tab"); await sleep(150);
  ok((await calls(p, "lookup_call")).filter(x => x.call === "SP9ABC").length === 1, "Tab → wyszukiwanie od razu");
  await p.evaluate(() => { localStorage.setItem("makieta-zrodla-opcje", JSON.stringify({ ...lookupCfg(), trigger: "pause", pauseMs: 2000 })); $("call").value = ""; showInfo(); });
  await p.click("#call"); await p.type("#call", "SP9ABD"); await sleep(1100);
  const early = (await calls(p, "lookup_call")).some(x => x.call === "SP9ABD");
  await sleep(1300);
  ok(!early && (await calls(p, "lookup_call")).some(x => x.call === "SP9ABD"), "przerwa 2 s: po 1,1 s jeszcze nie, po 2,4 s tak");
  await p.evaluate(() => { localStorage.removeItem("makieta-zrodla-opcje"); });
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]'); await sleep(100);
  ok(await p.evaluate(() => !!document.querySelector('input[name="lktrigger"][value="pause"]:checked') && $("lkpause").value === "0.7"), "ustawienia: domyślnie przerwa 0,7 s");
  await p.click('input[name="lktrigger"][value="blur"]'); await sleep(100);
  ok(await p.evaluate(() => lookupCfg().trigger === "blur" && $("lkpause").disabled), "wybór „po opuszczeniu pola” zapisany, pole sekund wyłączone");
  await p.click('input[name="lktrigger"][value="pause"]'); await sleep(100);
  await p.$eval("#lkpause", e => { e.value = "1.5"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  ok(await p.evaluate(() => lookupCfg().trigger === "pause" && lookupCfg().pauseMs === 1500), "przerwa 1,5 s zapisana");
  await p.evaluate(() => localStorage.removeItem("makieta-zrodla-opcje"));
  await p.keyboard.press("Escape"); await sleep(50);
  await p.evaluate(() => { $("call").value = ""; for (const id of ["name", "qth", "grid"]) $(id).value = ""; for (const k of Object.keys(autoFilled)) autoFilled[k] = ""; showInfo(); });
}

console.log("wysyłka łączności przez UDP:");
{
  const c0 = (await calls(p, "udp_out_config")).at(-1);
  ok(c0 && c0.targets.length === 1 && c0.targets[0].port === 12060 && c0.targets[0].format === "adif" && !c0.targets[0].enabled && c0.targets[0].from_udp === false,
     `start: domyślny cel RadioDyplom Bridge 127.0.0.1:12060 ADIF, WYŁĄCZONY (${JSON.stringify(c0 && c0.targets)})`);
  await p.evaluate(() => { sel.clear(); sel.add(log[0]._id); paintSel(); });
  ok(await p.$eval("#udpbtn", e => e.hidden), "bez włączonego celu — brak przycisku „Wyślij przez UDP”");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="udp"]'); await sleep(100);
  await p.click('#udpout [data-udp="0"] [data-uk="enabled"]');
  await p.$eval('#udpout [data-udp="0"] [data-uk="addr"]', e => { e.value = "127.0.0.1:22060"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  await p.click("#udpadd"); await sleep(50);
  await p.$eval('#udpout [data-udp="1"] [data-uk="name"]', e => { e.value = "GridTracker"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  await p.$eval('#udpout [data-udp="1"] [data-uk="addr"]', e => { e.value = "zly-adres"; });
  await p.click("#udpoutapply"); await sleep(50);
  ok(/Zły adres/.test(await p.$eval("#udpoutmsg", e => e.textContent)), "zły adres — komunikat, nic nie zapisane");
  await p.$eval('#udpout [data-udp="1"] [data-uk="addr"]', e => { e.value = "127.0.0.1:2237"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  await p.select('#udpout [data-udp="1"] [data-uk="format"]', "wsjtx");
  // znaki stacji (28.11): pola wyboru przy każdym znaku, na start wszystkie zaznaczone; żaden — komunikat, nic nie zapisane
  ok(await p.evaluate(() => [...document.querySelectorAll('#udpout [data-udp="1"] [data-ukp]')].map(b => b.dataset.ukp + (b.checked ? "+" : "-")).join()) === "SQ8BWM+,SQ8BWA+",
     "znaki stacji celu: pola wyboru, wszystkie zaznaczone");
  await p.click('#udpout [data-udp="1"] [data-ukp="SQ8BWM"]'); await p.click('#udpout [data-udp="1"] [data-ukp="SQ8BWA"]');
  await p.click("#udpoutapply"); await sleep(100);
  ok(/zaznacz co najmniej jeden znak/.test(await p.$eval("#udpoutmsg", e => e.textContent)), "żaden znak — komunikat, nic nie zapisane");
  await p.click('#udpout [data-udp="1"] [data-ukp="SQ8BWM"]');
  await p.click('#udpout [data-udp="1"] [data-uk="enabled"]'); await p.click('#udpout [data-udp="1"] [data-uk="ascii"]'); await p.click('#udpout [data-udp="1"] [data-uk="from_udp"]');
  await p.click("#udpoutapply"); await sleep(100);
  const c1 = (await calls(p, "udp_out_config")).at(-1).targets;
  ok(c1.length === 2 && c1[0].enabled && c1[0].port === 22060 && c1[1].name === "GridTracker" && c1[1].format === "wsjtx" && c1[1].port === 2237
     && JSON.stringify(c1[1].profiles) === '["SQ8BWM"]' && JSON.stringify(c1[0].profiles) === "[]" && c1[1].ascii && c1[1].enabled && c1[1].from_udp && !c1[0].from_udp, `Zastosuj → udp_out_config ${JSON.stringify(c1)}`);
  ok(JSON.parse(await p.evaluate(() => localStorage.getItem("makieta-udp-out"))).length === 2, "cele zapamiętane");
  // przełącznik „UDP” w górnym pasku (28.11): widoczny przy włączonym celu, wstrzymuje wysyłkę nowych łączności
  ok(await p.$eval("#udptog", e => !e.hidden && !e.classList.contains("off")), "przy włączonym celu — przycisk „UDP” w górnym pasku, włączony");
  await p.keyboard.press("Escape"); await sleep(50);
  await p.click("#udptog"); await sleep(80);
  ok((await calls(p, "udp_out_auto")).at(-1)?.on === false && await p.$eval("#udptog", e => e.classList.contains("off"))
     && await p.$eval("#udpstat", e => !e.hidden && /UDP wstrzymane/.test(e.textContent)), "klik → udp_out_auto(false), przycisk przekreślony, w pasku stanu „UDP wstrzymane”");
  await p.click("#udptog"); await sleep(80);
  ok((await calls(p, "udp_out_auto")).at(-1)?.on === true && await p.$eval("#udptog", e => !e.classList.contains("off")), "drugi klik — wysyłka wznowiona");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="udp"]'); await sleep(100);
  await p.click('button[data-udpdel="1"]'); await sleep(100);
  ok((await calls(p, "udp_out_config")).at(-1).targets.length === 1, "✕ usuwa cel");
  await p.keyboard.press("Escape"); await sleep(50);
  await p.evaluate(() => { sel.clear(); for (const q of log.slice(0, 2)) sel.add(q._id); paintSel(); });
  ok(await p.$eval("#udpbtn", e => !e.hidden && e.textContent === "UDP (2) ➤"), "zaznaczone + włączony cel → „UDP (2) ➤”");
  await p.click("#udpbtn"); await sleep(100);
  ok(/22060/.test(await p.evaluate(() => $("uidlg").innerText)) && /trafi do jego logu/.test(await p.evaluate(() => $("uidlg").innerText)), "pytanie z adresem i ostrzeżeniem o żywym logu");
  await p.click("#uidlg-ok"); await sleep(150);
  const rs = (await calls(p, "udp_resend")).at(-1);
  ok(rs && rs.uuids.length === 2, "→ udp_resend dla zaznaczonych");
  ok(await p.$eval("#udpstat", e => !e.hidden && /wysłano 2 datagramy/.test(e.textContent)), "pasek stanu: wysłano");
  // okno pyta tylko o cele, do których łączności naprawdę pójdą (28.11, zrzut Marka: SP0TEST na SQ8BWM, a w oknie RadioDyplom
  // Bridge ustawiony tylko dla SQ8BWA i SP0PYL)
  {
    const saved = await p.evaluate(() => JSON.stringify(udpOut));
    const st = await p.evaluate(() => { udpOut = [{ name: "Most", host: "127.0.0.1", port: 22060, format: "adif", enabled: true, profiles: ["SQ8BWA"], ascii: false, from_udp: false },
      { name: "Wyłączony", host: "127.0.0.1", port: 22061, format: "adif", enabled: false, profiles: [], ascii: false, from_udp: false }];
      log[2]._st = log[2].st; log[2].st = "SQ8BWA";   // dane testu mają tylko SQ8BWM — na czas próby jedna na SQ8BWA
      const m = log.filter(q => q.st === "SQ8BWM").slice(0, 2), a = log.filter(q => q.st === "SQ8BWA").slice(0, 1);
      sel.clear(); sel.add(m[0]._id); paintSel(); return [m.length, a.length]; });
    ok(st[0] === 2 && st[1] === 1, `w danych przykładowych łączności SQ8BWM i SQ8BWA (${st})`);
    ok(await p.$eval("#udpbtn", e => e.hidden), "zaznaczona tylko łączność SQ8BWM, cel tylko dla SQ8BWA — przycisku nie ma (nic by nie poszło)");
    await p.evaluate(() => { for (const q of [...log.filter(q => q.st === "SQ8BWM").slice(0, 2), ...log.filter(q => q.st === "SQ8BWA").slice(0, 1)]) sel.add(q._id); paintSel(); });
    ok(await p.$eval("#udpbtn", e => !e.hidden && e.textContent === "UDP (3) ➤"), "2 × SQ8BWM + 1 × SQ8BWA — przycisk jest");
    const n0 = (await calls(p, "udp_resend")).length;
    await p.click("#udpbtn"); await sleep(100);
    const dlg = await p.evaluate(() => $("uidlg").innerText);
    ok(/Wysłać 1 łączność przez UDP/.test(dlg) && /Most \(127\.0\.0\.1:22060\) — 1 łączność/.test(dlg) && !/Wyłączony|22061/.test(dlg)
       && /Pominięte 2 łączności — znak stacji spoza znaków celów: SQ8BWM ×2/.test(dlg), `okno: tylko cel, do którego pójdzie, z liczbą; pominięte wymienione (${dlg.replace(/\n/g, " | ").slice(0, 200)})`);
    await p.click("#uidlg-ok"); await sleep(150);
    const r2 = await calls(p, "udp_resend");
    ok(r2.length === n0 + 1 && r2.at(-1).uuids.length === 1, "→ udp_resend tylko dla łączności, która pójdzie");
    await p.evaluate(s => { udpOut = JSON.parse(s); log[2].st = log[2]._st; delete log[2]._st; sel.clear(); for (const q of log.slice(0, 2)) sel.add(q._id); paintSel(); }, saved);
  }
  await p.evaluate(() => window.FAKE.emitEv("udp", { uuid: "u1", call: "TE5TAA", sent: [{ target: "RadioDyplom Bridge", ok: false, error: "127.0.0.1:12060: Connection refused" }] }));
  await sleep(50);
  ok(await p.$eval("#udpstat", e => e.className === "bad" && /TE5TAA — błąd/.test(e.textContent)), "błąd wysyłki nowej łączności — na czerwono");
  await p.evaluate(() => window.FAKE.emitEv("udp", { uuid: "u1", call: "TE5TAA", sent: [{ target: "RadioDyplom Bridge", ok: true, error: null }] }));
  await sleep(50);
  ok(await p.$eval("#udpstat", e => e.className === "" && /TE5TAA → RadioDyplom Bridge/.test(e.textContent)), "udana — zwykłym kolorem");
  await p.evaluate(() => { sel.clear(); paintSel(); localStorage.removeItem("makieta-udp-out"); udpOut = UDP_OUT_DEFAULT.map(x => ({ ...x })); applyUdpOut(); });
}

console.log("CAT (rigctld):");
{
  const st0 = await p.evaluate(() => ({ manual, warn: !$("catwarn").hidden, rig: $("rrig").textContent }));
  const cfg0 = (await calls(p, "cat_config"))[0];
  ok(cfg0 && cfg0.cfg.host === "127.0.0.1" && cfg0.cfg.port === 4532 && cfg0.cfg.enabled && cfg0.cfg.tune_ms === 250, `start: cat_config z domyślnymi (${JSON.stringify(cfg0 && cfg0.cfg)})`);
  ok(st0.manual && st0.warn, `do pierwszego odczytu: ręcznie z ostrzeżeniem (${st0.rig})`);
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "LSB", passband: 2400, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(100);
  const st1 = await p.evaluate(() => ({ manual, warn: !$("catwarn").hidden, f: $("freq").innerText, m: $("rmode").textContent, b: $("rband").textContent, w: $("rpwr").textContent, rig: $("rrig").textContent }));
  ok(!st1.manual && !st1.warn && st1.f.replace(/\D/g, "") === "7074000" && st1.m === "LSB" && st1.b === "40m" && st1.w === "50" && st1.rig === "Hamlib Dummy",
     `odczyt z radia: ${st1.f} ${st1.m} ${st1.b} ${st1.w} W, ${st1.rig}`);
  const d = await p.$('#freq .d[data-step="1000"]'); const box = await d.boundingBox();
  await p.mouse.move(box.x + box.width / 2, box.y + box.height / 2); await p.mouse.wheel({ deltaY: -100 }); await sleep(50);
  const sf = await calls(p, "cat_set_freq");
  ok(sf.length >= 1 && sf.at(-1).hz === 7075000, `kółko nad cyfrą kHz → do radia F ${sf.at(-1) && sf.at(-1).hz}`);
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "LSB", passband: 2400, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(50);
  ok((await p.$eval("#freq", e => e.innerText.replace(/\D/g, ""))) === "7075000", "starszy odczyt tuż po strojeniu nie cofa częstotliwości");
  // pasmo i emisja z paska radia; wstęga przy zmianie pasma z loggera (tylko zwykłe USB/LSB)
  await sleep(750);
  ok(await p.evaluate(() => $("rband").classList.contains("click") && $("rmode").classList.contains("click")), "przy CAT emisja i pasmo w pasku radia są klikalne");
  const cm0 = (await calls(p, "cat_set_mode")).length;
  await p.click("#rband"); await sleep(50);
  await p.evaluate(() => [...document.querySelectorAll("#radiomenu div")].find(d => d.dataset.v === "20m").click()); await sleep(50);
  let cm = (await calls(p, "cat_set_mode")).slice(cm0), cf = (await calls(p, "cat_set_freq")).at(-1);
  ok(cf.hz === 14200000 && cm.map(x => x.mode).join() === "USB" && await p.evaluate(() => mode === "USB"), `40 m LSB → pasmo 20 m: F ${cf.hz}, emisja ${cm.map(x => x.mode).join()} (USB)`);
  await p.click("#rmode"); await sleep(50);
  ok(await p.evaluate(() => !!document.querySelector('#radiomenu div[data-v="PKTUSB"]')), "lista emisji (z USB-D do FT8)");
  await p.evaluate(() => document.querySelector('#radiomenu div[data-v="PKTUSB"]').click()); await sleep(50);
  ok((await calls(p, "cat_set_mode")).at(-1).mode === "PKTUSB", "wybór USB-D → do radia PKTUSB");
  const cm1 = (await calls(p, "cat_set_mode")).length;
  await p.click("#rband"); await sleep(50);
  await p.evaluate(() => [...document.querySelectorAll("#radiomenu div")].find(d => d.dataset.v === "40m").click()); await sleep(50);
  ok((await calls(p, "cat_set_mode")).length === cm1 && (await calls(p, "cat_set_freq")).at(-1).hz === 7100000, "tryb danych (PKTUSB) przy zmianie pasma zostaje — wstęga nie przestawiana");
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 14074000, mode: "USB", passband: 2400, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(800);
  const cm2 = (await calls(p, "cat_set_mode")).length;
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "USB", passband: 2400, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(100);
  ok((await calls(p, "cat_set_mode")).length === cm2, "przestrojenie w samym radiu (14 → 7 MHz) — logger wstęgi nie rusza");
  // pasma z radia (27.11): zakresy nadawania jak IC-7300 przez wfweb (bez 2 m i 70 cm; ogólny 0,03–74,8 MHz pomija już cat.rs)
  const bandMenu = async () => { await p.click("#rband"); await sleep(50);
    const v = await p.evaluate(() => [...document.querySelectorAll("#radiomenu div")].map(d => d.dataset.v).filter(Boolean)); await p.keyboard.press("Escape"); await sleep(50); return v; };
  const before = await bandMenu();
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "USB", passband: 2400, power_w: 50, rig: "Icom IC-7300",
    tx_ranges: [[70e6, 70.5e6], [50e6, 54e6], [28e6, 29.7e6], [24.89e6, 24.99e6], [21e6, 21.45e6], [18.068e6, 18.168e6], [14e6, 14.35e6], [10.1e6, 10.15e6],
                [7e6, 7.3e6], [5.25e6, 5.45e6], [3.5e6, 4e6], [1.8e6, 2e6], [472e3, 479e3], [135e3, 138e3]] }));
  await sleep(50);
  const rigBands = await bandMenu();
  ok(before.includes("2m") && before.includes("70cm") && !rigBands.includes("2m") && !rigBands.includes("70cm") && rigBands.includes("6m") && rigBands.includes("160m")
     && !rigBands.includes("630m"),
     `pasma z radia: ${rigBands.join(" ")} (przed: ${before.join(" ")}; 630 m i 2200 m radio ma, ale nie są zaznaczone w ⚙ → Pasma)`);
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "USB", passband: 2400, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(50);
  ok(JSON.stringify(await bandMenu()) === JSON.stringify(before), "radio bez zakresów — lista jak dotąd (zaznaczone pasma)");
  await p.click("#rmode"); await sleep(50); await p.keyboard.press("Escape"); await sleep(50);
  ok(await p.evaluate(() => !$("radiomenu")), "Esc zamyka listę");
  // moc z paska radia
  const pw = await p.$eval("#rpwrw", e => ({ c: e.classList.contains("click"), t: e.textContent }));
  ok(pw.c && /^\d+ W$/.test(pw.t), `moc klikalna razem z „W” (${JSON.stringify(pw)})`);
  await p.click("#rpwrw"); await sleep(50);
  await p.evaluate(() => document.querySelector('#radiomenu div[data-v="30"]').click()); await sleep(50);
  ok((await calls(p, "cat_set_power")).at(-1)?.watts === 30 && await p.$eval("#rpwr", e => e.textContent === "30"), "moc z listy: 30 W → cat_set_power, w pasku 30");
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "USB", passband: 2400, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(50);
  ok(await p.$eval("#rpwr", e => e.textContent === "30"), "starszy odczyt mocy tuż po ustawieniu nie cofa (30, nie 50)");
  await p.click("#rpwrw"); await sleep(50);
  await p.evaluate(() => document.querySelector('#radiomenu div[data-v="other"]').click()); await sleep(100);
  await p.$eval("#uidlg-input", e => { e.value = "12,5"; }); await p.click("#uidlg-ok"); await sleep(50);
  ok((await calls(p, "cat_set_power")).at(-1)?.watts === 12.5, "„Inna…” → 12,5 W");
  await p.evaluate(() => window.FAKE.emitCat({ type: "lost", error: "połączenie z 192.0.2.10:4532: Connection refused" }));
  await sleep(50);
  const st2 = await p.evaluate(() => ({ manual, warn: !$("catwarn").hidden, title: $("catdot").title }));
  ok(st2.manual && st2.warn && /Connection refused/.test(st2.title), "utrata połączenia: ręcznie, ostrzeżenie, przyczyna w podpowiedzi");
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 14074000, mode: "PKTUSB", passband: 3000, power_w: null, rig: "Hamlib Dummy" }));
  await sleep(50);
  const st3 = await p.evaluate(() => ({ manual, f: freq, m: mode }));
  ok(!st3.manual && st3.f === 14.074 && st3.m === "USB", `powrót: CAT sam, PKTUSB → ${st3.m}, ${st3.f} MHz`);
  await p.click("#catdot"); await sleep(150);
  ok(await p.evaluate(() => !$("setbg").hidden && setSec === "cat" && /Połączono: Hamlib Dummy/.test($("setmenu").innerText)), "klik w kropkę → ustawienia radia ze stanem połączenia");
  // wpisywanie w otwartych ustawieniach a odczyty z radia co 500 ms — wpisane zostaje, odświeża się tylko linia stanu (24.11)
  await p.$eval("#cathost", e => { e.value = "10.0.0.9"; });
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7012000, mode: "CW", passband: 500, power_w: 50, rig: "Hamlib Dummy" }));
  await sleep(50);
  await p.evaluate(() => window.FAKE.emitCat({ type: "clock", ok: false, error: "rigctld: \\set_clock … → RPRT -11", at: "2026-11-24T14:55:00Z" }));
  await sleep(50);
  ok(await p.evaluate(() => /Zegar radia NIE ustawiony \(2026-11-24 14:55 UTC\)/.test($("catclock").textContent) && $("cathost").value === "10.0.0.9"), "wynik ustawienia zegara w ustawieniach (pola bez zmian)");
  await p.evaluate(() => window.FAKE.emitCat({ type: "clock", ok: true, error: null, at: "2026-11-24T15:34:00Z", read: "2026-11-24T15:34:00.000+00:00", verified: true }));
  await sleep(50);
  ok(await p.evaluate(() => /ustawiony 2026-11-24 15:34 UTC i sprawdzony \(radio: 15:34\)/.test($("catclock").textContent)), "zegar ustawiony i sprawdzony (radio 15:34)");
  ok(await p.evaluate(() => $("cathost").value === "10.0.0.9" && /Połączono: .* · CW/.test($("catstatus").textContent)), "odczyt z radia nie nadpisuje wpisywanego adresu; linia stanu odświeżona");
  ok(await p.$eval("#catclockon", e => !e.checked), "zegar radia: domyślnie wyłączone");
  await p.click("#catclockon"); await p.select("#catclockmode", "utc");
  await p.$eval("#cattune", e => { e.value = "700"; });
  await p.$eval("#cathost", e => { e.value = "127.0.0.1"; e.dispatchEvent(new Event("change", { bubbles: true })); }); await p.$eval("#catport", e => { e.value = "4599"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  await sleep(100);
  ok(!(await calls(p, "cat_config")).some(x => x.cfg.port === 4599), "zmiana pola bez „Zastosuj” — nic się nie przełącza (można wyjść bez zapisu)");
  await p.click("#catapply"); await sleep(100);
  const cfg1 = (await calls(p, "cat_config")).at(-1).cfg;
  ok(cfg1.host === "127.0.0.1" && cfg1.port === 4599 && cfg1.enabled && cfg1.tune_ms === 700 && cfg1.set_clock === true && cfg1.clock_mode === "utc" && JSON.parse(await p.evaluate(() => localStorage.getItem("makieta-cat"))).port === 4599,
     "Zastosuj → cat_config z nowym adresem, zapamiętane");
  await p.select("#catsrc", "manual"); await p.click("#catapply"); await sleep(100);
  ok((await calls(p, "cat_config")).at(-1).cfg.enabled === false, "źródło „ręcznie” → CAT wyłączony");
  // radio przez USB (1.12, SP8X: Windows, FTDX10 / FTX-1 / FT-991A): Log4Wave uruchamia rigctld — model, port, prędkość
  await p.select("#catsrc", "usb"); await sleep(300);
  const u0 = await p.evaluate(() => ({ net: $("catnet").hidden, usb: $("catusb").hidden, models: $("catmodels").options.length, ports: $("catports").options.length, note: $("catportsnote").textContent }));
  ok(u0.net && !u0.usb && u0.models === 4 && u0.ports === 2 && /COM5 — Silicon Labs .*Enhanced COM Port/.test(u0.note), `źródło USB: pola modelu i portu, listy z części systemowej (${JSON.stringify(u0)})`);
  // teksty według systemu (1.12, Marek: zrzut z Linuksa z „COM5”) — Chrome w teście to Linux
  const os1 = await p.evaluate(() => ({ os: OS, ph: $("catserial").placeholder, note: $("catusbnote").textContent }));
  ok(os1.os === "linux" && os1.ph === "/dev/ttyUSB0" && /libhamlib-utils/.test(os1.note) && /-if00-port0/.test(os1.note) && !/sterownik/.test(os1.note),
     `Linux: podpowiedź portu /dev/ttyUSB0, Hamlib z systemu, Yaesu „-if00-port0” (${os1.ph})`);
  const noh = await p.evaluate(async () => { const keep = window.FAKE.handlers.cat_models; window.FAKE.handlers.cat_models = () => { throw "rigctld: No such file or directory (os error 2)"; };
    catModels.asked = false; await catLists(true); const n = $("catusbnote").textContent; window.FAKE.handlers.cat_models = keep; await catLists(true); return n; });
  ok(/zainstaluj Hamlib \(Ubuntu \/ Debian: sudo apt install libhamlib-utils\)/.test(noh), `brak rigctld w systemie — co zainstalować (${noh.slice(-90)})`);
  await p.$eval("#catmodel", e => { e.value = "FTDX"; }); await p.click("#catapply"); await sleep(100);
  ok(/Wybierz radio z listy/.test(await p.$eval("#catstatus", e => e.textContent)) && (await calls(p, "cat_config")).at(-1).cfg.enabled === false, "model spoza listy — komunikat, nic nie zapisane");
  await p.$eval("#catmodel", e => { e.value = "Yaesu FTDX-10 (1042)"; }); await p.$eval("#catserial", e => { e.value = "COM5"; }); await p.select("#catbaud", "38400");
  await p.click("#catapply"); await sleep(150);
  const u1 = (await calls(p, "cat_config")).at(-1).cfg;
  ok(u1.enabled && u1.source === "usb" && u1.model === 1042 && u1.serial === "COM5" && u1.baud === 38400, `Zastosuj → cat_config ${JSON.stringify({ source: u1.source, model: u1.model, serial: u1.serial, baud: u1.baud })}`);
  ok(await p.evaluate(() => $("catsrc").value === "usb" && $("catmodel").value === "Yaesu FTDX-10 (1042)" && !$("catusb").hidden), "po zapisie: źródło USB i model z nazwą");
  // wejście w pole modelu: pole puste (cała lista), obecny w podpowiedzi; wyjście bez wyboru — wraca
  await p.focus("#catmodel"); await sleep(50);
  const fm = await p.evaluate(() => ({ v: $("catmodel").value, ph: $("catmodel").placeholder }));
  await p.focus("#catserial"); await sleep(50);
  ok(fm.v === "" && fm.ph === "Yaesu FTDX-10 (1042)" && await p.$eval("#catmodel", e => e.value === "Yaesu FTDX-10 (1042)" && /zacznij pisać/.test(e.placeholder)),
     `pole modelu: przy wejściu puste z podpowiedzią „${fm.ph}”, po wyjściu bez wyboru model wraca`);
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "PKTUSB", passband: 3000, power_w: 50, rig: "Yaesu FTDX-10", rig_port: 4532 })); await sleep(80);
  ok(/Hamlib NET rigctl.*127\.0\.0\.1:4532/.test(await p.$eval("#catusbnote", e => e.textContent)), "podpowiedź dla WSJT-X z portem własnego rigctld");
  await p.select("#catsrc", "manual"); await p.click("#catapply"); await sleep(100);
  await p.evaluate(() => window.FAKE.emitCat({ type: "off" })); await sleep(50);
  ok(await p.evaluate(() => manual && $("catwarn").hidden && $("rrig").textContent === "bez CAT"), "CAT wyłączony: ręcznie, bez ostrzeżenia");
  await p.select("#catsrc", "rigctld"); await p.$eval("#cathost", e => { e.value = "192.0.2.10"; e.dispatchEvent(new Event("change", { bubbles: true })); }); await p.$eval("#catport", e => { e.value = "4532"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  await p.click("#catapply"); await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 14074000, mode: "USB", passband: 3000, power_w: 100, rig: "Hamlib Dummy" }));
  await p.keyboard.press("Escape"); await sleep(50);
}

console.log("granice do przeciągania:");
{
  const drag = async (id, dx, dy) => { const b = await (await p.$("#" + id)).boundingBox(); const x = b.x + b.width / 2, y = b.y + b.height / 2;
    await p.mouse.move(x, y); await p.mouse.down(); await p.mouse.move(x + dx / 2, y + dy / 2); await p.mouse.move(x + dx, y + dy); await p.mouse.up(); await sleep(80); };
  const W = id => p.evaluate(i => $(i).getBoundingClientRect().width, id), H = id => p.evaluate(i => $(i).getBoundingClientRect().height, id);
  const f0 = await W("form"); await drag("gripA", 120, 0);
  ok(Math.abs(await W("form") - (f0 + 120)) < 4, `A: formularz szerszy o 120 px (${Math.round(f0)} → ${Math.round(await W("form"))})`);
  await drag("gripA", -2000, 0);
  ok(Math.abs(await W("form") - 460) < 4, "A: nie węższy niż 460 px");
  const m0 = await H("middle"); await drag("gripB", 0, 90);
  ok(Math.abs(await H("middle") - (m0 + 90)) < 4, `B: górna część wyższa o 90 px (${Math.round(m0)} → ${Math.round(await H("middle"))})`);
  await drag("gripB", 0, -50);
  ok(Math.abs(await H("middle") - (m0 + 40)) < 4, `B: i z powrotem niższa (${Math.round(await H("middle"))})`);
  await drag("gripB", 0, -2000);
  ok(Math.abs(await H("middle") - m0) < 6, `B: najniżej — tyle, ile potrzebuje formularz (${Math.round(await H("middle"))} ≈ ${Math.round(m0)})`);
  ok(await p.evaluate(() => $("form").scrollHeight <= $("form").clientHeight + 1), "B: formularz zawsze cały widoczny (nie niżej niż jego zawartość)");
  const s0 = await W("spotside"); await drag("gripC", -80, 0);
  ok(Math.abs(await W("spotside") - (s0 + 80)) < 4, `C: pas spotów szerszy o 80 px (${Math.round(s0)} → ${Math.round(await W("spotside"))})`);
  const i0 = await W("info"); await drag("gripD", -60, 0);
  ok(await W("info") < i0 - 40, `D: dane węższe, mapa szersza (${Math.round(i0)} → ${Math.round(await W("info"))})`);
  const saved = JSON.parse(await p.evaluate(() => localStorage.getItem("makieta-uklad")));
  ok(saved.formw === 460 && saved.midh > 200 && saved.spotw > s0 && saved.infol > 0.25 && saved.infol < 0.8, `zapamiętane: ${JSON.stringify(saved)}`);
  // rozmiary od razu przy starcie (przed app.js i wczytaniem logu): nowa strona z tym samym zapisem
  const p2 = await b.newPage(); await p2.setViewport({ width: 1500, height: 900 });
  await p2.evaluateOnNewDocument(fakeBackend, "pl");
  await p2.evaluateOnNewDocument(l => { localStorage.setItem("makieta-uklad", l);
    // chwila utworzenia górnej części okna — app.js (na końcu strony) jeszcze nie działa
    new MutationObserver((m, o) => { if (document.getElementById("middle")) { window.__early = document.body.style.getPropertyValue("--formcol"); o.disconnect(); } })
      .observe(document, { childList: true, subtree: true }); }, JSON.stringify(saved));
  await p2.goto(`file://${ROOT}/makieta/index.html`); await sleep(300);
  ok(await p2.evaluate(() => window.__early === "460px"), `rozmiary nałożone przed uruchomieniem okna (--formcol przy tworzeniu górnej części: ${await p2.evaluate(() => window.__early)})`);
  await p2.close();
  for (const g of ["gripA", "gripB", "gripC", "gripD"]) await p.click("#" + g, { clickCount: 2 });
  await sleep(100);
  ok(await p.evaluate(() => localStorage.getItem("makieta-uklad")) === "{}" && Math.abs(await W("form") - f0) < 4 && Math.abs(await W("spotside") - s0) < 4,
     "dwuklik na granicach — rozmiary domyślne");
}

console.log("DX Cluster:");
{
  const d0 = (await calls(p, "dxc_config")).at(-1);
  ok(d0 && d0.cfg.enabled === true && d0.cfg.host === "hamqth.com" && d0.cfg.port === 7300 && d0.cfg.call === "SQ8BWM-2" && await p.$eval("#spotside", e => !e.hidden) && await p.$eval("#spotstab", e => e.hidden),
     `start: domyślnie hamqth.com:7300, włączony, lista w pasie na prawo od logu (${JSON.stringify(d0 && d0.cfg)})`);
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  ok(await p.evaluate(() => [...document.querySelectorAll("#dxcservers option")].map(o => o.value).includes("dxcluster.sp6pws.pl:7300")), "lista serwerów do wyboru (jak w QLogu)");
  await p.$eval("#dxchost", e => { e.value = "dxc.test"; }); await p.click("#dxcapply"); await sleep(100);
  const d1 = (await calls(p, "dxc_config")).at(-1).cfg;
  ok(d1.enabled && d1.host === "dxc.test" && d1.port === 7300 && d1.call === "SQ8BWM-2" && JSON.stringify(d1.commands) === '["sh/dx 30"]',
     `Zastosuj → dxc_config ${JSON.stringify(d1)} (znak z profilu z „-2” — osobne połączenie obok QLoga, port domyślny)`);
  await p.keyboard.press("Escape"); await sleep(50);
  // świeża instalacja (próba na Windows 29.11): bez znaku w ustawieniach i bez znaków w bazie — część systemowa nie łączy się
  // („off”), a okno pisało „Łączenie…” bez końca; ma powiedzieć, czego brakuje, i połączyć się samo, gdy znaki dojdą
  const saveProf = await p.evaluate(() => { const s = [...PROFILES]; PROFILES.length = 0; dxcLoginCheck(); window.FAKE.emitEv("dxc", { type: "off" }); return s; });
  await sleep(100);
  const nc = await p.evaluate(() => ({ cfg: window.FAKE.calls.filter(c => c[0] === "dxc_config").at(-1)?.[1]?.cfg, head: $("spots").querySelector(".head").textContent, list: $("spots").textContent, bad: !!$("spots").querySelector(".head .bad") }));
  ok(nc.cfg && nc.cfg.call === "" && /Brak znaku do logowania/.test(nc.head) && !/Łączenie/.test(nc.head) && nc.bad && !/Czekam/.test(nc.list), `bez znaku — „${nc.head.slice(0, 60)}…”, czerwona kropka (${JSON.stringify(nc.cfg && nc.cfg.call)})`);
  await p.evaluate(s => { PROFILES.push(...s); dxcLoginCheck(); }, saveProf); await sleep(100);
  ok((await calls(p, "dxc_config")).at(-1).cfg.call === "SQ8BWM-2", "znaki doszły — połączenie od nowa ze znakiem z profilu");
  ok(await p.evaluate(() => !$("spotside").hidden && $("spots").parentElement.id === "spotside" && $("spotside").getBoundingClientRect().height > $("tablewrap").getBoundingClientRect().height * 0.8),
     "pas spotów na prawo od logu, na jego wysokość");
  const now = new Date(), hhmm = d => String(d.getUTCHours()).padStart(2, "0") + String(d.getUTCMinutes()).padStart(2, "0");
  const t0 = hhmm(now), old = hhmm(new Date(now - 90 * 60000));
  await p.evaluate((t0, old) => {
    const E = (x) => window.FAKE.emitEv("dxc", x);
    E({ type: "state", connected: true, server: "dxc.test:7300" });
    const sp = (f, call, comment, time, live = true, spotter = "SP9XYZ") => E({ type: "spot", freq_khz: f, call, spotter, comment, time, date: null, grid: null, live });
    sp(14025.0, "TE5TNEW", "CW 599", t0); sp(7012.0, "TE5TAA", "", t0); sp(14200.0, "TE5TAA", "SSB", t0);
    sp(3729.4, "SQ8BWM", "59 Dom", t0, true, "SQ5ABC"); sp(14074.0, "TE5TFT", "FT8 -10 dB", t0); sp(1830.0, "TE5TTOP", "CW", t0); sp(21025.0, "TE5TOLD", "CW", old);
  }, t0, old);
  await sleep(400);
  const rows = await p.evaluate(() => [...document.querySelectorAll("#spots tr[data-spot]")].map(r => [r.querySelector(".c").textContent, r.querySelectorAll("td")[1].textContent, r.className]));
  // spoty z serwisów programów (1.12, spotsrc.rs): domyślnie wyłączone; włączane w menu pod prawym przyciskiem i w ustawieniach
  ok(JSON.stringify((await calls(p, "spot_sources")).at(-1)?.cfg) === '{"pota":false,"wwff":false,"llota":false}', "start: źródła spotów wyłączone");
  const spotEl = await p.$("#spots"); const sb = await spotEl.boundingBox();
  await p.mouse.click(sb.x + 40, sb.y + 60, { button: "right" }); await sleep(100);
  const menu = await p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].map(d => d.textContent.trim()));
  ok(menu.includes("Spoty z POTA") && menu.includes("Spoty z WWFF") && menu.includes("Spoty z LLOTA") && menu.includes("Ustawienia DX Cluster…"), `menu pod prawym przyciskiem na liście spotów: ${JSON.stringify(menu)}`);
  await p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].find(d => /POTA/.test(d.textContent)).click()); await sleep(100);
  ok(JSON.stringify((await calls(p, "spot_sources")).at(-1)?.cfg) === '{"pota":true,"wwff":false,"llota":false}' && JSON.parse(await p.evaluate(() => localStorage.getItem("makieta-dxc"))).sources.pota === true,
     "„Spoty z POTA” → spot_sources {pota: true}, zapamiętane");
  await p.evaluate(t0 => { const E = x => window.FAKE.emitEv("dxc", x);
    E({ type: "spot", freq_khz: 7064.9, call: "TE5POTA", spotter: "WB3DDJ", comment: "POTA US-0619 · Allegheny National Forest · CW · 539", time: t0, date: null, grid: "FN01kl", live: true, source: "POTA" });
    E({ type: "source", source: "POTA", ok: true, n: 81 }); }, t0);
  await sleep(400);
  const ps = await p.evaluate(() => { const r = [...document.querySelectorAll("#spots tr[data-spot]")].find(x => x.querySelector(".c").textContent.startsWith("TE5POTA")); return r && { badge: r.querySelector(".spsrc")?.textContent, tip: r.querySelector(".spsrc")?.title }; });
  ok(ps && ps.badge === "P" && /POTA/.test(ps.tip), `spot z POTA na liście ze znacznikiem „P” (${JSON.stringify(ps)})`);
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  ok(await p.evaluate(() => document.querySelector('[data-dxsrc="pota"]').checked && !document.querySelector('[data-dxsrc="wwff"]').checked && /POTA: 81 spotów/.test($("dxcsrcmsg").textContent)), "ustawienia: POTA zaznaczone, stan „POTA: 81 spotów”");
  await p.click('[data-dxsrc="pota"]'); await sleep(100);
  ok(JSON.stringify((await calls(p, "spot_sources")).at(-1)?.cfg) === '{"pota":false,"wwff":false,"llota":false}' && !(await p.evaluate(() => dxc.spots.some(s => s.source === "POTA"))),
     "odznaczenie w ustawieniach → wyłączone, spoty z POTA znikają z listy");
  await p.keyboard.press("Escape"); await sleep(50);
  // wąski pas spotów (1.12, zrzut Marka): nagłówek w jednym wierszu, liczba i przyciski całe, zwęża się tylko nazwa serwera
  const narrow = await p.evaluate(() => { const keep = document.body.style.getPropertyValue("--spotw"); document.body.style.setProperty("--spotw", "230px"); renderSpots();
    const h = document.querySelector("#spots .head"), lh = parseFloat(getComputedStyle(h).lineHeight) || 18;
    const r = { h: Math.round(h.getBoundingClientRect().height), lh, cut: [...h.children].filter(e => !e.classList.contains("srv") && e.scrollWidth > e.clientWidth + 1).map(e => e.id || e.tagName),
      srv: h.querySelector(".srv").title, over: h.scrollWidth > h.clientWidth + 1 };
    document.body.style.setProperty("--spotw", keep); renderSpots(); return r; });
  ok(narrow.h < narrow.lh * 2 && !narrow.cut.length && !narrow.over && /dxc\.test/.test(narrow.srv), `wąski pas spotów: nagłówek w jednym wierszu, nic nie ucięte poza nazwą serwera (${JSON.stringify(narrow)})`);
  // bardzo wąski (Marek: „Polecenie…” wychodzi poza ramkę → paski przewijania): nic poza ramkę, pas bez przewijania w bok
  const tiny = await p.evaluate(() => { const keep = document.body.style.getPropertyValue("--spotw"); document.body.style.setProperty("--spotw", "150px"); renderSpots();
    const h = document.querySelector("#spots .head"), side = $("spotside"), hr = h.getBoundingClientRect(), sr = side.getBoundingClientRect();
    const out = hr.right > sr.right + 1 ? ["head"] : [];   // nagłówek w ramce (to, co się nie mieści, ucięte w nim — bez paska przewijania)
    const r = { side: Math.round(sr.width), out, scrollX: side.scrollWidth > side.clientWidth + 1 || $("spots").scrollWidth > $("spots").clientWidth + 1, h: Math.round(hr.height),
      listScroll: (l => l && getComputedStyle(l).overflowX !== "hidden" && l.scrollWidth > l.clientWidth + 1)(document.querySelector("#spots .list")) };
    document.body.style.setProperty("--spotw", keep); renderSpots(); return r; });
  ok(!tiny.out.length && !tiny.scrollX && tiny.h < 36 && !tiny.listScroll, `bardzo wąski pas (150 px): nic poza ramką, bez przewijania w bok (${JSON.stringify(tiny)})`);
  const cls = (c, f) => (rows.find(r => r[0] === c && r[1] === f) || [])[2] || "";
  ok(/new/.test(cls("TE5TNEW", "14025.0")) && /band/.test(cls("TE5TAA", "7012.0")) && /worked/.test(cls("TE5TAA", "14200.0")), `nowy / robiony nie na tym paśmie / robiony: ${JSON.stringify(rows)}`);
  // kraj DXCC — na prawdziwej tabeli cty.csv (ta sama, którą wbudowuje program)
  const ctyText = (await import("node:fs")).readFileSync(`${ROOT}/aplikacja/src-tauri/src/cty.csv`, "utf8");
  const ctyT = { entities: [], prefixes: {}, exact: {} };
  for (const line of ctyText.split("\n").filter(l => l.trim())) {
    const f = line.split(","), rest = f.slice(9).join(","), i = ctyT.entities.length;
    ctyT.entities.push([f[0], f[1], Number(f[2]), f[3], Number(f[4]), Number(f[5])]);
    for (const tok of rest.split(/\s+/)) { let t = tok.replace(/;$/, ""), ex = t.startsWith("="); t = t.replace(/^=/, "").replace(/[(\[<{~].*$/, "").toUpperCase(); if (t) (ex ? ctyT.exact : ctyT.prefixes)[t] = i; }
  }
  const ents = await p.evaluate(t => { cty = t; ctyMemo.clear();
    return Object.fromEntries(["VK9XAB", "DL/SP9JMP", "SP9JMP/P", "SP9JMP/MM", "3Z4MEK", "KH6ABC", "SQ8BWM", "JA1XYZ", "SP9JMP/8", "M/SP3JHZ", "2E0KKH/10W", "KG4OJT", "KG4AB", "VP2V/K0NR", "R9KC/6", "L80WML/R"].map(c => [c, (ctyEnt(c) || [null, null])[1]])); }, ctyT);
  ok(ents["VK9XAB"] === "Christmas Island" && ents["DL/SP9JMP"] === "Fed. Rep. of Germany" && ents["SP9JMP/P"] === "Poland" && ents["SP9JMP/MM"] === null
     && ents["3Z4MEK"] === "Poland" && ents["KH6ABC"] === "Hawaii" && ents["JA1XYZ"] === "Japan" && ents["SP9JMP/8"] === "Poland"
     && ents["M/SP3JHZ"] === "England" && ents["2E0KKH/10W"] === "England" && ents["KG4OJT"] === "United States" && ents["KG4AB"] === "Guantanamo Bay"
     && ents["VP2V/K0NR"] === "British Virgin Islands" && ents["R9KC/6"] === "European Russia" && ents["L80WML/R"] === "Argentina", `kraje ze znaków: ${JSON.stringify(ents)}`);
  await p.evaluate(() => { log.push({ ...log[0], uuid: "dl1", _id: 99001, callsign: "DL9XX", band: "40m", dxcc: 230, _cu: undefined }); logChanged();
    const E = x => window.FAKE.emitEv("dxc", x), t0 = new Date().toISOString().slice(11, 16).replace(":", "");
    const sp = (f, call) => E({ type: "spot", freq_khz: f, call, spotter: "SP9XYZ", comment: "CW", time: t0, date: null, grid: null, live: true });
    sp(14021.0, "VK9XAB"); sp(14030.0, "DL1ABC"); sp(7030.0, "DL2XYZ"); });
  await sleep(400);
  const dxc3 = await p.evaluate(() => Object.fromEntries(["VK9XAB", "DL1ABC", "DL2XYZ"].map(c => { const tr = [...document.querySelectorAll("#spots tr[data-spot]")].find(r => r.querySelector(".c").textContent === c);
    const td = tr && tr.querySelector("td.dx"); return [c, td ? [td.textContent, td.className, td.title] : null]; })));
  ok(/dx-new/.test(dxc3.VK9XAB?.[1]) && dxc3.VK9XAB?.[0] === "VK9X" && /Christmas Island — nowy kraj/.test(dxc3.VK9XAB?.[2])
     && /dx-band/.test(dxc3.DL1ABC?.[1]) && /nowy na 20m/.test(dxc3.DL1ABC?.[2]) && /dx-ok/.test(dxc3.DL2XYZ?.[1]), `kolumna kraju: ${JSON.stringify(dxc3)}`);
  await p.evaluate(() => { dxcCfg = { ...dxcCfg, needOnly: true }; renderSpots(); });
  const need = await p.evaluate(() => [...document.querySelectorAll("#spots .c")].map(e => e.textContent));
  ok(need.includes("VK9XAB") && need.includes("DL1ABC") && !need.includes("DL2XYZ"), `„tylko potrzebne kraje”: ${need.join(", ")}`);
  await p.evaluate(() => { dxcCfg = { ...dxcCfg, needOnly: false }; log.splice(log.findIndex(q => q.uuid === "dl1"), 1); logChanged(); renderSpots(); });
  ok(/mine/.test(cls("SQ8BWM", "3729.4")) && await p.$eval("#dxcstat", e => !e.hidden && /Spotują Cię: SQ8BWM 3729\.4 kHz — SQ5ABC/.test(e.textContent)), "mój znak spotowany — wyróżniony i na pasku stanu");
  ok(!rows.some(r => r[0] === "TE5TTOP") && !rows.some(r => r[0] === "TE5TOLD"), "filtr: bez 160 m (jak w QLogu) i bez spotów starszych niż 30 min");
  await p.click('#spots tr[data-spot="TE5TNEW|14025"]'); await sleep(150);
  const ck = await p.evaluate(() => ({ call: $("call").value, f: freq, m: mode }));
  ok(ck.call === "TE5TNEW" && Math.abs(ck.f - 14.025) < 1e-9 && ck.m === "CW", `klik: znak, częstotliwość, emisja ${JSON.stringify(ck)}`);
  const cm = (await calls(p, "cat_set_mode")).at(-1), cf = (await calls(p, "cat_set_freq")).at(-1);
  ok(cm && cm.mode === "CW" && cf && cf.hz === 14025000, `→ radio: M CW, F 14025000 (${JSON.stringify(cm)}, ${JSON.stringify(cf)})`);
  // referencje z komentarza spota (27.11)
  await p.evaluate(() => { $("ref").value = ""; $("ref").dispatchEvent(new Event("input", { bubbles: true }));
    window.FAKE.emitEv("dxc", { type: "spot", freq_khz: 7158.0, call: "TE5TPOTA", spotter: "SP9XYZ", comment: "POTA PL-0660 WWFF SPFF-2449 Ra", time: new Date().toISOString().slice(11, 16).replace(":", ""), date: null, grid: null, live: true }); });
  await sleep(400);
  // nazwy z katalogów w dymku wiersza (2.12, Marek: „w liście spotów w dymkach nie wypisuje nazwy parku”)
  await p.evaluate(() => window.FAKE.emitEv("dxc", { type: "spot", freq_khz: 14244.0, call: "TE5TNAME", spotter: "SP9XYZ", comment: "PL-0993 / SPFF-0026 tnx", time: new Date().toISOString().slice(11, 16).replace(":", ""), date: null, grid: null, live: true }));
  await sleep(400);
  const stt = await p.$eval('#spots tr[data-spot="TE5TNAME|14244"]', e => e.title);
  ok(stt.startsWith("POTA PL-0993: Bielańsko-Tyniecki Landscape Park (PL-MA)\nWWFF SPFF-0026: Bielansko-Tyniecki Landscape Park\n") && /SP9XYZ/.test(stt), `spot: nazwy POTA i WWFF w dymku wiersza (${JSON.stringify(stt)})`);
  const st2 = await p.$eval('#spots tr[data-spot="TE5TPOTA|7158"]', e => e.title);
  ok(!/PL-0660|SPFF-2449/.test(st2), `spot z referencjami spoza katalogu — dymek bez nazw (${JSON.stringify(st2)})`);
  const nq0 = (await calls(p, "ref_names")).length; await p.evaluate(() => renderSpots()); await sleep(150);
  ok((await calls(p, "ref_names")).length === nq0, "lista spotów — znane nazwy nie są pobierane drugi raz");
  await p.click('#spots tr[data-spot="TE5TPOTA|7158"]'); await sleep(150);
  let rf = await p.evaluate(() => ({ v: $("ref").value, tags: [...document.querySelectorAll("#reftags .tag i")].map(e => e.textContent) }));
  ok(rf.v === "PL-0660 SPFF-2449" && rf.tags.join() === "POTA,WWFF", `klik w spot z referencjami → pole „Referencje”: ${JSON.stringify(rf)}`);
  await p.click('#spots tr[data-spot="TE5TNEW|14025"]'); await sleep(150);
  ok(await p.$eval("#ref", e => e.value === ""), "następny spot bez referencji — referencje poprzedniego usunięte");
  await p.$eval("#ref", e => { e.value = "SP-0123"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  await p.click('#spots tr[data-spot="TE5TPOTA|7158"]'); await sleep(150);
  ok(await p.$eval("#ref", e => e.value === "SP-0123"), "referencja wpisana ręcznie zostaje przy kliknięciu w spot");
  await p.$eval("#ref", e => { e.value = ""; e.dispatchEvent(new Event("input", { bubbles: true })); });
  // programy POTA (29.11): DME-46179 to nie POTA; „POTAES-0332” — POTA sklejone z numerem; prefiks spoza listy wpisany ręcznie — ostrzeżenie
  const refsOfComment = c => p.evaluate(c => spotRefs(c), c);
  ok(JSON.stringify(await refsOfComment("DME-46179")) === "[]", "spot „DME-46179” — bez referencji (nie POTA)");
  ok(JSON.stringify(await refsOfComment("Banyoles EAFF-0469 POTAES-0332")) === '["EAFF-0469","ES-0332"]', `„Banyoles EAFF-0469 POTAES-0332” → ${JSON.stringify(await refsOfComment("Banyoles EAFF-0469 POTAES-0332"))}`);
  ok(JSON.stringify(await refsOfComment("POTA US-2119 - WWFF KFF-2119 -")) === '["US-2119","KFF-2119"]' && JSON.stringify(await refsOfComment("FN41 pota 1001")) === "[]",
     "„POTA US-2119 - WWFF KFF-2119” bez zmian, „pota 1001” (bez prefiksu) pominięte");
  await p.$eval("#ref", e => { e.value = "K-1234"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  const kt = await p.evaluate(() => { const g = document.querySelector("#reftags .tag"); return g && { cls: g.className, title: g.title }; });
  ok(kt && /t-POTA/.test(kt.cls) && /warn/.test(kt.cls) && /spoza listy programów POTA/.test(kt.title), `ręcznie „K-1234” — POTA z ostrzeżeniem (${JSON.stringify(kt)})`);
  ok(await p.evaluate(() => parseRefs("K-1234").every(r => r.ok)), "ostrzeżenie nie blokuje zapisu (referencja poprawna)");
  await p.$eval("#ref", e => { e.value = "PL-0371"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  ok(await p.evaluate(() => !document.querySelector("#reftags .tag").classList.contains("warn")), "„PL-0371” — znany program, bez ostrzeżenia");
  // LLOTA (30.11): SIG=LLOTA, SIG_INFO z „LL” (LLPL-0451 — Marek: najnowsza aktywacja już tak); numer po „LLOTA” to nie POTA
  for (const [c, want] of [["POTA PL-0620 - LLOTA LLPL-0451", '["PL-0620","LLOTA:LLPL-0451"]'], ["PL-0825 PL-0884 LLOTA PL-0495", '["PL-0825","PL-0884","LLOTA:LLPL-0495"]'],
      ["LLOTA:PL-0473 POTA PL-0829", '["LLOTA:LLPL-0473","PL-0829"]'], ["SQ9MDF/P PL-1943 SPFF-0505 + LLOTA PL-0220", '["PL-1943","SPFF-0505","LLOTA:LLPL-0220"]'], ["LLOTAPL-0451", '["LLOTA:LLPL-0451"]']]) {
    const got = JSON.stringify(await refsOfComment(c)); ok(got === want, `spot „${c}” → ${got}`);
  }
  const ll = await p.evaluate(() => ["pl-0371 llota pl-0137", "LLPL-0451", "LLOTAPL-0452", "LLOTA LLPL-0453"].map(x => parseRefs(x).map(r => [r.prog, r.ref, r.ok, !!r.warn].join(" ")).join(", ")));
  ok(JSON.stringify(ll) === '["POTA PL-0371 true false, LLOTA LLPL-0137 true false","LLOTA LLPL-0451 true false","LLOTA LLPL-0452 true false","LLOTA LLPL-0453 true false"]',
     `ręcznie: „LLOTA PL-…”, „LLPL-…”, sklejone — z „LL”, bez ostrzeżenia POTA (${JSON.stringify(ll)})`);
  // programy z SIG / SIG_INFO (1.12, Marek: TOTA, PGA, WCA, IOTA bez myślnika) — komentarze z logu Marka
  for (const [c, want] of [["TOTA CTR-0314 SSB", '["TOTA:CTR-0314"]'], ["POTA PL-0553 - TOTA SPR-1305 -", '["PL-0553","TOTA:SPR-1305"]'],
      ["CUL02 PGA UL02 WCA SP00127", '["PGA:UL02","WCA:SP-00127"]'], ["SPFF-0884 POTAx3 LLOTA PL-0659 PGA-DL08", '["SPFF-0884","LLOTA:LLPL-0659","PGA:DL08"]'],
      ["POTA ES0202 IOTA EU004", '["ES-0202","EU-004"]'], ["WCA HB-00566 DCS-TI010", '["WCA:HB-00566"]'], ["TOTA OKR-1029 (TOWERS)", '["TOTA:OKR-1029"]']]) {
    const got = JSON.stringify(await refsOfComment(c)); ok(got === want, `spot „${c}” → ${got}`);
  }
  // katalogi POTA / WWFF (1.12, katalogi.rs): nazwa w dymku, spoza katalogu i usunięta — ostrzeżenie (zapis możliwy)
  await p.$eval("#ref", e => { e.value = "PL-0371 SPFF-0049"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(200);
  const kt1 = await p.evaluate(() => [...document.querySelectorAll("#reftags .tag")].map(g => [g.textContent, g.title, g.classList.contains("warn")]));
  ok(/Kazimierski Landscape Park \(PL-LU\)/.test(kt1[0][1]) && /Kazimierski Landscape Park/.test(kt1[1][1]) && !kt1[0][2] && !kt1[1][2], `nazwy z katalogów w dymkach (${JSON.stringify(kt1.map(x => x[1].slice(0, 45)))})`);
  await p.$eval("#ref", e => { e.value = "SPFF-9999 SPFF-0001"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(200);
  const kt2 = await p.evaluate(() => [...document.querySelectorAll("#reftags .tag")].map(g => [g.title, g.classList.contains("warn")]));
  ok(/nie ma w katalogu WWFF/.test(kt2[0][0]) && kt2[0][1] && /Stary obszar: usunięta z programu WWFF/.test(kt2[1][0]) && kt2[1][1] && await p.evaluate(() => parseRefs("SPFF-9999").every(r => r.ok)),
     `spoza katalogu i usunięta — ostrzeżenia, zapis możliwy (${JSON.stringify(kt2.map(x => x[0].slice(0, 50)))})`);
  await p.$eval("#ref", e => { e.value = ""; e.dispatchEvent(new Event("input", { bubbles: true })); });
  // dymki z nazwami także w logu (1.12, Marek: „w logu nie widzę”) — dopytywane po narysowaniu, uzupełniane na miejscu
  await p.evaluate(() => { $("call").value = ""; $("search").value = ""; log[0].pota = "PL-0371"; log[0].wwff = "SPFF-0049"; render(); }); await sleep(250);
  const lt = await p.evaluate(() => [...document.querySelectorAll(`#rows tr[data-id="${log[0]._id}"] .tag[data-k]`)].map(g => g.title));
  ok(lt.length === 2 && /Kazimierski Landscape Park \(PL-LU\)/.test(lt[0]) && /^Kazimierski Landscape Park/.test(lt[1]), `log: nazwy POTA i WWFF w dymkach (${JSON.stringify(lt.map(x => x.slice(0, 40)))})`);
  const nq = (await calls(p, "ref_names")).length; await p.evaluate(() => render()); await sleep(150);
  ok((await calls(p, "ref_names")).length === nq, "znane nazwy nie są pobierane drugi raz");
  await p.evaluate(() => { log[0].pota = ""; log[0].wwff = ""; render(); });
  // gminy PGA (1.12): nazwa w dymku, kod spoza listy — ostrzeżenie (zapis możliwy)
  await p.$eval("#ref", e => { e.value = "PGA UL02 PGA ZZ99"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  const pg = await p.evaluate(() => [...document.querySelectorAll("#reftags .tag")].map(g => [g.textContent, g.title, g.classList.contains("warn")]));
  ok(pg.length === 2 && /Szadek \(powiat Zduńska Wola, Łódzkie\)/.test(pg[0][1]) && /ZZ99 — nie ma takiej gminy na liście PGA/.test(pg[1][1]) && /jedną parę SIG/.test(pg[1][1]) && pg[1][2],
     `PGA: UL02 = Szadek w dymku, ZZ99 spoza listy — ostrzeżenie (${JSON.stringify(pg.map(x => x[1].slice(0, 50)))})`);
  await p.$eval("#ref", e => { e.value = ""; e.dispatchEvent(new Event("input", { bubbles: true })); });
  // QTH i lokator z referencji (2.12, Marek): nie z poprzedniej aktywacji tej stacji; przy kilku — najmniejsza jednostka
  await p.evaluate(() => { log.unshift({ ...log[0], _cu: undefined, _base: undefined, _id: nextId++, uuid: "sir", callsign: "TE5SIR", qth: "Promno Landscape Park", grid: "JO82PK", name: "Artur", pota: "", wwff: "", sig: "", sig_info: "" });
    for (const id of ["call", "name", "qth", "grid", "ref"]) $(id).value = ""; Object.assign(autoFilled, { name: "", qth: "", grid: "" });
    $("call").value = "TE5SIR"; $("call").dispatchEvent(new Event("input", { bubbles: true })); });
  await sleep(150);
  const form = () => p.evaluate(() => ({ name: $("name").value, qth: $("qth").value, grid: $("grid").value }));
  const setRef = async v => { await p.$eval("#ref", (e, v) => { e.value = v; e.dispatchEvent(new Event("input", { bubbles: true })); }, v); await sleep(200); };
  let f = await form();
  ok(f.qth === "Promno Landscape Park" && f.grid === "JO82PK" && f.name === "Artur", `bez referencji — imię, QTH i lokator z poprzedniej łączności (${JSON.stringify(f)})`);
  await setRef("PL-0993 LLOTA:LLPL-0044"); f = await form();
  ok(f.qth === "Zalew Zakrzówek" && f.grid === "JO90wa" && f.name === "Artur", `park krajobrazowy + jezioro LLOTA — QTH i lokator z jeziora, imię zostaje (${JSON.stringify(f)})`);
  await setRef("PL-0251 PL-0675 SPFF-0026"); f = await form();
  ok(f.qth === "Las Lipowy Obrożyska Nature Reserve" && f.grid === "KN09kk", `park krajobrazowy + rezerwat w nim — z rezerwatu (${JSON.stringify(f)})`);
  await setRef("PL-9999"); f = await form();
  ok(f.qth === "" && f.grid === "", `referencja spoza katalogu — QTH i lokator puste, nie z innej aktywacji (${JSON.stringify(f)})`);
  await setRef(""); f = await form();
  ok(f.qth === "Promno Landscape Park" && f.grid === "JO82PK", `referencje usunięte — znów z poprzedniej łączności (${JSON.stringify(f)})`);
  await p.$eval("#qth", e => { e.value = "Kraków, Tyniec"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  await setRef("PL-0993"); f = await form();
  ok(f.qth === "Kraków, Tyniec" && f.grid === "JO90wb", `QTH wpisane ręcznie zostaje, lokator z referencji (${JSON.stringify(f)})`);
  await p.evaluate(() => { for (const id of ["call", "name", "qth", "grid", "ref"]) $(id).value = ""; Object.assign(autoFilled, { name: "", qth: "", grid: "" });
    useSpot({ call: "TE5SIR", freq_khz: 7154, comment: "POTA PL-0993 · Bielańsko-Tyniecki Landscape Park · SSB", grid: "JO90wc", source: "POTA" }); });
  await sleep(300); f = await form();
  ok(f.qth === "Bielańsko-Tyniecki Landscape Park" && f.grid === "JO90wc", `klik w spot POTA z lokatorem — QTH z referencji, lokator ze spotu (${JSON.stringify(f)})`);
  await p.evaluate(() => { log.shift(); for (const id of ["call", "name", "qth", "grid", "ref"]) $(id).value = ""; Object.assign(autoFilled, { name: "", qth: "", grid: "" }); spotCtx = { call: "", grid: "" };
    $("ref").dispatchEvent(new Event("input", { bubbles: true })); $("call").dispatchEvent(new Event("input", { bubbles: true })); render(); });
  // dwa programy w jednej łączności: do SIG pierwszy według kolejności (domyślnie LLOTA, WCA, TOTA, PGA), reszta do komentarza
  const two = await p.evaluate(() => { const rs = parseRefs("PGA UL02 WCA SP-127"); const sp = sigSplit(rs, "test");
    return { tags: rs.map(r => [r.prog, r.ref, !!r.warn].join(" ")), sp }; });
  ok(JSON.stringify(two.tags) === '["PGA UL02 true","WCA SP-00127 false"]' && two.sp.sig === "WCA" && two.sp.sig_info === "SP-00127" && two.sp.comment === "test PGA UL02",
     `PGA + WCA: SIG = WCA SP-00127 (wyżej w kolejności), PGA UL02 do komentarza, ze znacznikiem (${JSON.stringify(two)})`);
  const two2 = await p.evaluate(() => { const keep = sigOrder; sigOrder = ["PGA", "WCA"]; const r = sigSplit(parseRefs("PGA UL02 WCA SP-127"), "test PGA UL02"); sigOrder = keep; return r; });
  ok(two2.sig === "PGA" && two2.comment === "test PGA UL02 WCA SP-00127", `kolejność PGA, WCA: SIG = PGA; komentarz bez powtórzeń (${JSON.stringify(two2)})`);
  // stara łączność w oknie edycji: „LLOTA:PL-0137” (refsToText) zostaje bez zmian — zapis innego pola nie dopisuje „LL”
  ok(await p.evaluate(() => { const q = { sig: "LLOTA", sig_info: "PL-0137" }; const r = parseRefs(refsToText(q)); return r.length === 1 && r[0].prog === "LLOTA" && r[0].ref === "PL-0137"; }),
     "stara łączność „LLOTA:PL-0137” w oknie edycji — bez zmian");
  await p.$eval("#ref", e => { e.value = ""; e.dispatchEvent(new Event("input", { bubbles: true })); });
  // przewinięta lista zostaje na tym samym spocie przy odświeżeniu (28.11); na górze — zostaje na górze
  await p.evaluate(() => { const E = x => window.FAKE.emitEv("dxc", x), t0 = new Date().toISOString().slice(11, 16).replace(":", "");
    for (let i = 0; i < 40; i++) E({ type: "spot", freq_khz: 14100 + i, call: "TE5S" + String.fromCharCode(65 + (i % 26)) + i, spotter: "SP9XYZ", comment: "scroll", time: t0, date: null, grid: null, live: true }); });
  await sleep(400);
  const firstVis = () => p.evaluate(() => { const l = document.querySelector("#spots .list"), top = l.getBoundingClientRect().top;
    const tr = [...l.querySelectorAll("tr[data-spot]")].find(r => r.getBoundingClientRect().bottom > top + 1); return { key: tr && tr.dataset.spot, st: l.scrollTop }; });
  await p.evaluate(() => { document.querySelector("#spots .list").scrollTop = 300; }); await sleep(50);
  const before = await firstVis();
  await p.evaluate(() => window.FAKE.emitEv("dxc", { type: "spot", freq_khz: 21074, call: "TE5SNEW", spotter: "SP9XYZ", comment: "nowy", time: new Date().toISOString().slice(11, 16).replace(":", ""), date: null, grid: null, live: true }));
  await sleep(400);
  const after = await firstVis();
  ok(before.st > 0 && after.key === before.key && after.st > 0, `przewinięta lista — po nowym spocie ten sam pierwszy widoczny spot (${before.key} → ${after.key}, scrollTop ${before.st} → ${after.st})`);
  await p.evaluate(() => { document.querySelector("#spots .list").scrollTop = 0; renderSpots(); }); await sleep(50);
  ok((await firstVis()).st === 0, "lista na górze — zostaje na górze");
  // wyszukiwanie w spotach (27.11): znak, komentarz, kraj, częstotliwość; kilka słów = i; „-słowo” wyklucza; Esc czyści
  const spotCalls = () => p.evaluate(() => [...document.querySelectorAll("#spots tr[data-spot]")].map(r => r.dataset.spot.split("|")[0]));
  const allSpots = await spotCalls();
  ok(await p.evaluate(() => document.querySelector("#spots .sq").hidden && !!$("spotfind")), "pole wyszukiwania schowane, lupka w nagłówku");
  await p.click("#spotfind"); await sleep(100);
  ok(await p.evaluate(() => !document.querySelector("#spots .sq").hidden && document.activeElement.id === "spotq" && $("spotfind").classList.contains("on")),
     "klik w lupkę — pole widoczne, kursor w nim");
  await p.type("#spotq", "pota"); await sleep(100);
  let sc = await spotCalls();
  ok(sc.length === 1 && sc[0] === "TE5TPOTA" && await p.evaluate(() => /\/ \d+/.test($("spots").querySelector(".head").textContent) && !!document.querySelector("#spots .cm mark")),
     `„pota” → ${JSON.stringify(sc)}, licznik „n / wszystkie”, trafienie podświetlone`);
  await p.evaluate(() => window.FAKE.emitEv("dxc", { type: "spot", freq_khz: 14244.0, call: "TE5TNEXT", spotter: "SP9XYZ", comment: "POTA US-1234", time: new Date().toISOString().slice(11, 16).replace(":", ""), date: null, grid: null, live: true }));
  await sleep(400);
  await p.type("#spotq", " us"); await sleep(100);
  sc = await spotCalls();
  ok(await p.evaluate(() => document.activeElement.id === "spotq" && $("spotq").value === "pota us") && sc.join() === "TE5TNEXT",
     `nowy spot w trakcie pisania — pole zostaje z fokusem, „pota us” → ${JSON.stringify(sc)}`);
  await p.$eval("#spotq", e => { e.value = "pota -us"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(100);
  ok((await spotCalls()).join() === "TE5TPOTA", "„pota -us” — wykluczenie");
  await p.$eval("#spotq", e => { e.value = "7158"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(100);
  ok((await spotCalls()).join() === "TE5TPOTA", "częstotliwość „7158”");
  await p.$eval("#spotq", e => { e.value = "zzzz"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(100);
  ok(/Żaden spot nie pasuje/.test(await p.$eval("#spots", e => e.innerText)), "nic nie pasuje — opis zamiast pustej listy");
  await p.focus("#spotq"); await p.keyboard.press("Escape"); await sleep(100);
  ok(await p.$eval("#spotq", e => e.value === "") && (await spotCalls()).length === allSpots.length + 1, "Esc czyści — wszystkie spoty z powrotem");
  await p.focus("#spotq"); await p.keyboard.press("Escape"); await sleep(100);
  ok(await p.evaluate(() => document.querySelector("#spots .sq").hidden && document.activeElement.id === "call"), "drugi Esc (puste pole) — pole schowane, kursor w znaku");
  await p.click("#spotfind"); await sleep(80); await p.type("#spotq", "pota"); await p.click("#spotfind"); await sleep(100);
  ok(await p.evaluate(() => document.querySelector("#spots .sq").hidden && $("spotq").value === "") && (await spotCalls()).length === allSpots.length + 1,
     "lupka zamyka pole i czyści wyszukiwanie");
  await p.click('#spots tr[data-spot="TE5TFT|14074"]'); await sleep(100);
  ok((await calls(p, "cat_set_mode")).at(-1).mode === "PKTUSB" && await p.evaluate(() => mode === "FT8"), "spot FT8 → radio PKTUSB, emisja FT8");
  await p.evaluate(() => { $("call").value = ""; $("call").dispatchEvent(new Event("input", { bubbles: true })); setFreqHz(7012100); });
  await sleep(50);
  ok(await p.$eval("#call", e => e.placeholder === "TE5TAA"), "radio na 7012,1 kHz (spot CW 7012,0) — podpowiedź TE5TAA w polu znaku");
  // znacznik stacji pod radiem (26.11): od razu przy strojeniu (bez czekania na przerysowanie listy), tylko ta jedna stacja
  const nearRows = () => p.evaluate(() => [...document.querySelectorAll("#spots tr.near")].map(r => r.dataset.spot));
  let nr = await nearRows();
  ok(nr.length >= 1 && nr.every(x => x.startsWith("TE5TAA|")), `znacznik od razu przy strojeniu, tylko TE5TAA: ${JSON.stringify(nr)}`);
  await p.focus("#call"); await p.keyboard.press("Tab"); await sleep(100);
  ok(await p.$eval("#call", e => e.value === "TE5TAA"), "Tab wpisuje podpowiedziany znak");
  nr = await nearRows();
  ok(nr.length >= 1 && nr.every(x => x.startsWith("TE5TAA|")), `znak wpisany — znacznik zostaje: ${JSON.stringify(nr)}`);
  await p.evaluate(() => { $("call").value = ""; $("call").dispatchEvent(new Event("input", { bubbles: true })); setFreqHz(14074200); });
  await sleep(50);
  ok(await p.$eval("#call", e => e.placeholder === ""), "na częstotliwości FT8 — bez podpowiedzi (wiele stacji naraz)");
  nr = await nearRows();
  ok(nr.length === 0, `przestrojenie na FT8 — stary znacznik znika od razu, nowego brak: ${JSON.stringify(nr)}`);
  // polecenie do clustra: jedno pole z gotowym spotem ostatniej łączności, licznik znaków i komentarza
  await p.click("#spotlast"); await sleep(100);
  const sd = await p.evaluate(() => ({ cmd: $("spcmd").value, cnt: $("spcount").textContent, note: $("spotdlg").innerText }));
  ok(sd.cmd === "DX 14200.0 TE5TAA SSB" && /polecenie: 21\/512 znaków/.test(sd.cnt) && /komentarz spota: 3\/30/.test(sd.cnt) && /SQ8BWM-2/.test(sd.note), `okienko: ${JSON.stringify(sd)}`);
  await p.type("#spcmd", " 59 tnx 73 de Dom KO11BB okolice Lublina"); await sleep(50);
  ok(await p.evaluate(() => /komentarz spota: 4\d\/30/.test($("spcount").textContent) && $("spcount").querySelectorAll("span")[1].style.color.includes("--bad")), "komentarz ponad 30 znaków — licznik na czerwono");
  await p.$eval("#spcmd", e => { e.value = "DX 14200.0 TE5TAA SSB 59 tnx"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  await p.focus("#spcmd"); await p.keyboard.press("Enter"); await sleep(100);
  ok(!(await p.$("#spotdlg")) && (await calls(p, "dxc_send")).at(-1)?.line === "DX 14200.0 TE5TAA SSB 59 tnx", "Enter → dxc_send „DX 14200.0 TE5TAA SSB 59 tnx”");
  await p.evaluate(() => window.FAKE.emitEv("dxc", { type: "sent", text: "DX 14200.0 TE5TAA SSB 59 tnx" })); await sleep(50);
  ok(await p.$eval("#dxcstat", e => !e.hidden && /wysłano „DX 14200\.0 TE5TAA/.test(e.textContent)), "pasek stanu: spot wysłany");
  await p.evaluate(() => { sel.clear(); sel.add(log.find(q => q.uuid === "u3")._id); paintSel(); }); await sleep(50);
  ok(await p.$eval("#dxspotbtn", e => !e.hidden), "jedna zaznaczona łączność + cluster połączony → „Spotuj” nad logiem");
  await p.click("#dxspotbtn"); await sleep(100);
  ok(await p.evaluate(() => $("spcmd").value === "DX 14200.0 TE5TMS SSB"), "okienko ze spotem zaznaczonej łączności");
  await p.$eval("#spcmd", e => { e.value = "sh/dx 20"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  ok(await p.evaluate(() => /polecenie: 8\/512 znaków/.test($("spcount").textContent) && !/komentarz/.test($("spcount").textContent)), "własne polecenie — licznik bez komentarza spota");
  await p.$eval("#spcmd", e => { e.value = "x".repeat(513); e.dispatchEvent(new Event("input", { bubbles: true })); });
  ok(await p.evaluate(() => $("spsend").disabled && $("spcount").querySelector("span").style.color.includes("--bad")), "ponad 512 znaków (limit DXSpidera) — na czerwono, bez wysyłki");
  await p.$eval("#spcmd", e => { e.value = "sh/dx 20"; e.dispatchEvent(new Event("input", { bubbles: true })); });
  await p.click("#spsend"); await sleep(100);
  ok((await calls(p, "dxc_send")).at(-1)?.line === "sh/dx 20", "własne polecenie wysłane: sh/dx 20");
  await p.click("#dxspotbtn"); await sleep(100);
  await p.keyboard.press("Escape"); await sleep(50);
  ok(!(await p.$("#spotdlg")) && (await calls(p, "dxc_send")).length === 2, "Esc — bez wysyłki");
  await p.evaluate(() => { sel.clear(); paintSel(); });
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  await p.click('input[data-dxband="160m"]'); await sleep(50); await p.keyboard.press("Escape"); await sleep(50);
  ok(await p.evaluate(() => [...document.querySelectorAll("#spots .c")].some(e => e.textContent === "TE5TTOP")), "filtr pasma zmieniony od razu (160 m)");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  await p.select("#dxcplace", "tab"); await sleep(50); await p.keyboard.press("Escape"); await sleep(50);
  ok(await p.evaluate(() => $("spotside").hidden && !$("spotstab").hidden && $("spots").parentElement.id === "infowrap"), "miejsce „zakładka obok Mapy” — pas znika, jest zakładka");
  await p.click('#infotabs button[data-tab="spots"]'); await sleep(100);
  ok(await p.evaluate(() => $("infowrap").classList.contains("tab-spots") && document.querySelectorAll("#spots tr[data-spot]").length > 0), "zakładka „Spoty” pokazuje listę");
  // mapa wyłączona (⚙ → Mapa): spoty w zakładce zostają w prawej kolumnie, bez mapy
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="map"]'); await sleep(100);
  await p.click("#mappanel"); await sleep(50); await p.keyboard.press("Escape"); await sleep(100);
  const mp = await p.evaluate(() => ({ nomap: $("infowrap").classList.contains("nomap"), mapVis: getComputedStyle($("map")).display !== "none",
    spotsVis: getComputedStyle($("spots")).display !== "none", tabs: getComputedStyle($("infotabs")).display }));
  ok(mp.nomap && !mp.mapVis && mp.spotsVis && mp.tabs === "none", `bez mapy, spoty w zakładce: prawa kolumna = spoty, bez przełącznika ${JSON.stringify(mp)}`);
  // „nie pokazuj”: listy nie ma, połączenie i podpowiedź zostają
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  await p.select("#dxcplace", "none"); await sleep(50); await p.keyboard.press("Escape"); await sleep(100);
  const nn = await p.evaluate(() => ({ side: $("spotside").hidden, tab: $("spotstab").hidden, spots: getComputedStyle($("spots")).display,
    cols: getComputedStyle($("infowrap")).gridTemplateColumns.split(" ").length, info: $("info").getBoundingClientRect().width, wrap: $("infowrap").getBoundingClientRect().width }));
  ok(nn.side && nn.tab && nn.spots === "none", `„nie pokazuj” — bez pasa i zakładki ${JSON.stringify(nn)}`);
  ok(nn.cols === 1 && nn.info > nn.wrap * 0.9, "bez mapy i bez spotów — dane korespondenta na całą szerokość panelu");
  ok((await calls(p, "dxc_config")).at(-1).cfg.enabled === true, "połączenie z clustrem zostaje");
  await p.evaluate(() => { $("call").value = ""; $("call").dispatchEvent(new Event("input", { bubbles: true })); setFreqHz(7012100); }); await sleep(50);
  ok(await p.$eval("#call", e => e.placeholder === "TE5TAA"), "podpowiedź znaku działa przy ukrytej liście");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="map"]'); await sleep(100);
  await p.click("#mappanel"); await sleep(50); await p.keyboard.press("Escape"); await sleep(100);
  ok(await p.evaluate(() => !$("infowrap").classList.contains("nomap") && getComputedStyle($("map")).display !== "none"), "mapa z powrotem");
  // okno spotów, DX Cluster i serwisy — osobne przełączniki, w ustawieniach i w menu listy, zgodne ze sobą (2.12, Marek:
  // „włącznik na całe okno oraz włączanie źródeł w ustawieniach oraz w menu — niech się te ustawienia synchronizują”)
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  await p.select("#dxcplace", "side"); await p.click('[data-dxsrc="pota"]'); await sleep(50);
  await p.evaluate(() => window.FAKE.emitEv("dxc", { type: "spot", freq_khz: 7064.9, call: "TE5POTA", spotter: "WB3DDJ", comment: "POTA US-0619 · CW", time: null, date: null, grid: null, live: true, source: "POTA" }));
  await sleep(300);
  await p.click("#dxcon"); await sleep(100);   // bez „Zastosuj” — od razu
  const nc1 = await p.evaluate(() => ({ cfg: window.FAKE.calls.filter(c => c[0] === "dxc_config").at(-1)[1].cfg.enabled, src: window.FAKE.calls.filter(c => c[0] === "spot_sources").at(-1)[1].cfg,
    msg: $("dxcmsg").textContent, calls: dxc.spots.map(s => s.call) }));
  ok(nc1.cfg === false && nc1.src.pota === true && nc1.calls.join() === "TE5POTA" && /Wyłączony/.test(nc1.msg),
     `„Łącz z DX Clusterem” odznaczone → cluster rozłączony, POTA zostaje, spoty z clustera znikają (${JSON.stringify(nc1)})`);
  await p.keyboard.press("Escape"); await sleep(100);
  const nc2 = await p.evaluate(() => ({ side: $("spotside").hidden, head: $("spots").querySelector(".head .srv").textContent, rows: [...document.querySelectorAll("#spots tr[data-spot]")].map(r => r.dataset.spot) }));
  ok(!nc2.side && nc2.head === "Spoty z POTA (bez DX Clustera)" && nc2.rows.join() === "TE5POTA|7064.9", `lista bez clustera — same spoty z POTA (${JSON.stringify(nc2)})`);
  const rmenu = async () => { const b = await (await p.$("#spots")).boundingBox(); await p.mouse.click(b.x + 40, b.y + 60, { button: "right" }); await sleep(100);
    return p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].map(d => d.textContent)); };
  let m2 = await rmenu();
  ok(m2[0] === "   DX Cluster (dxc.test:7300)" && m2[1] === "✓ Spoty z POTA" && m2.includes("Wyłącz okno spotów (włączysz w ⚙ → DX Cluster)"), `menu: cluster odznaczony, POTA zaznaczone (${JSON.stringify(m2)})`);
  await p.evaluate(() => document.querySelector('#ctxmenu div[data-i="0"]').click()); await sleep(100);
  ok((await calls(p, "dxc_config")).at(-1).cfg.enabled === true, "menu → DX Cluster włączony");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  ok(await p.evaluate(() => $("dxcon").checked && $("spotson").checked && document.querySelector('[data-dxsrc="pota"]').checked), "ustawienia zgodne z menu: cluster, okno, POTA zaznaczone");
  await p.keyboard.press("Escape"); await sleep(50);
  m2 = await rmenu();
  await p.evaluate(() => [...document.querySelectorAll("#ctxmenu div")].find(d => /Wyłącz okno/.test(d.textContent)).click()); await sleep(100);
  ok((await calls(p, "dxc_config")).at(-1).cfg.enabled === false && JSON.stringify((await calls(p, "spot_sources")).at(-1).cfg) === '{"pota":false,"wwff":false,"llota":false}'
     && await p.$eval("#spotstab", e => e.hidden) && await p.$eval("#spotside", e => e.hidden) && await p.evaluate(() => !$("infowrap").classList.contains("tab-spots")),
     "menu „Wyłącz okno spotów” → bez clustera i serwisów, bez pasa i zakładki");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="dxc"]'); await sleep(100);
  ok(await p.evaluate(() => !$("spotson").checked && /Okno spotów wyłączone/.test($("dxcmsg").textContent)), "ustawienia: „Okno spotów” odznaczone");
  await p.click("#spotson"); await sleep(100);
  ok((await calls(p, "dxc_config")).at(-1).cfg.enabled === true && (await calls(p, "spot_sources")).at(-1).cfg.pota === true && await p.evaluate(() => !$("spotside").hidden && $("dxcon").checked),
     "„Okno spotów” zaznaczone → cluster i POTA wracają, pas widoczny");
  // dawne „enabled: false” (wyłączało wszystko) → wyłączone okno, a po jego włączeniu cluster od razu
  const mig = await p.evaluate(() => [dxcMigrate({ enabled: false }), dxcMigrate({ enabled: true }), dxcMigrate({}), dxcMigrate({ on: true, enabled: false })]);
  ok(JSON.stringify(mig) === '[{"enabled":true,"on":false},{"enabled":true,"on":true},{"on":true},{"on":true,"enabled":false}]', `przejście ze starego zapisu: ${JSON.stringify(mig)}`);
  await p.keyboard.press("Escape"); await sleep(50);
  await p.evaluate(() => { localStorage.removeItem("makieta-dxc"); $("call").value = ""; });
}

console.log("WSJT-X przez UDP:");
{
  const uc = (await calls(p, "udp_config"))[0];
  ok(uc && uc.cfg.enabled && JSON.stringify(uc.cfg.listeners) === '["127.0.0.1:2237"]', `start: udp_config z adresem domyślnym WSJT-X (${JSON.stringify(uc && uc.cfg)})`);
  await p.evaluate(() => {
    window.FAKE.emitEv("wsjtx", { type: "listen", listener: "224.0.0.222:2239", ok: true, error: null });
    window.FAKE.emitEv("wsjtx", { type: "listen", listener: "127.0.0.1:2238", ok: true, error: null });
    window.FAKE.emitEv("wsjtx", { type: "seen", id: "WSJT-X - SQ8BWM", listener: "224.0.0.222:2239", de: "SQ8BWM", mode: "FT8", dial_hz: 14074000, transmitting: false });
  });
  await sleep(50);
  const ws = await p.evaluate(() => ({ h: $("wsjtxstat").hidden, t: $("wsjtxstat").textContent, c: $("wsjtxstat").className }));
  ok(!ws.h && ws.t === "WSJT-X SQ8BWM: FT8 14.074" && !ws.c, `pasek stanu: „${ws.t}”`);
  const pc0 = await p.evaluate(() => window.FAKE.pushCalls || 0);
  const nowIso = new Date().toISOString();
  await p.evaluate(iso => window.FAKE.emitEv("qso", { type: "added", qso: { uuid: "w-1", callsign: "TE5TWX", start_time: iso, end_time: iso, band: "20m", mode: "FT8",
    submode: "", freq: 14.0751, rs: "-10", rr: "-12", st: "SQ8BWM", name: "", qth: "", grid: "JO01", country: "", pota: "", wwff: "", sota: "", iota: "", sig: "",
    sig_info: "", comment: "", sync: "wait", sync_error: null, tx_pwr: 50, group_uuid: null } }), nowIso);
  await p.evaluate(iso => window.FAKE.emitEv("wsjtx", { type: "logged", call: "TE5TWX", st: "SQ8BWM", uuid: "w-1", duplicate: false, error: null }), nowIso);
  await sleep(50);   // podświetlenie to błysk przy pierwszym narysowaniu (klasa wiersza „fresh”)
  const lq = await p.evaluate(() => { const q = log.find(x => x.uuid === "w-1"); const tr = [...$("rows").querySelectorAll("tr")].find(r => r.innerText.includes("TE5TWX"));
    return q && { first: log[0].uuid === "w-1", fresh: !!tr && tr.classList.contains("fresh"), row: !!tr }; });
  await sleep(1300);
  ok(lq && lq.first && lq.fresh && lq.row, `łączność z WSJT-X na górze logu, podświetlona, widoczna w tabeli ${JSON.stringify(lq)} (pole znaku: „${await p.$eval("#call", e => e.value)}”)`);
  ok((await p.evaluate(() => window.FAKE.pushCalls || 0)) > pc0, "→ od razu wysyłka do Waveloga");
  ok(/z WSJT-X: TE5TWX → SQ8BWM/.test(await p.$eval("#wsjtxstat", e => e.textContent)), "pasek stanu: ostatnio zapisana z WSJT-X");
  // lokator w programie niezgodny z aktywną lokalizacją (MSHV z KO01, 23.11) → ostrzeżenie; następna zgodna — znika
  await p.evaluate(() => window.FAKE.emitEv("wsjtx", { type: "logged", call: "TE5TWY", st: "SQ8BWM", uuid: "w-2", duplicate: false, error: null,
    id: "WSJT-X - SQ8BWM", grid: { program: "KO01", location: "KO11BB44", name: "Dom" } }));
  await sleep(50);
  let gw = await p.evaluate(() => ({ t: $("wsjtxstat").textContent, c: $("wsjtxstat").className, title: $("wsjtxstat").title }));
  ok(gw.c === "bad" && /⚠ SQ8BWM: lokator w programie KO01, lokalizacja KO11BB44/.test(gw.t) && /nie zgadza się z aktywną lokalizacją/.test(gw.title), `ostrzeżenie o lokatorze: „${gw.t}”`);
  await p.evaluate(() => window.FAKE.emitEv("wsjtx", { type: "logged", call: "TE5TWZ", st: "SQ8BWM", uuid: "w-3", duplicate: false, error: null, id: "WSJT-X - SQ8BWM", grid: null }));
  await sleep(50);
  gw = await p.evaluate(() => ({ t: $("wsjtxstat").textContent, c: $("wsjtxstat").className }));
  ok(!/lokator w programie/.test(gw.t) && gw.c !== "bad", "lokator poprawiony w programie → ostrzeżenie znika");
  await p.evaluate(() => window.FAKE.emitEv("wsjtx", { type: "listen", listener: "127.0.0.1:2238", ok: false, error: "127.0.0.1:2238: Address already in use" }));
  await sleep(50);
  ok(await p.$eval("#wsjtxstat", e => e.className === "bad" && /1 adres nasłuchu nie działa/.test(e.textContent)), "zajęty port: pasek stanu na czerwono");
  await p.click("#wsjtxstat"); await sleep(150);
  const st = await p.evaluate(() => ({ sec: setSec, txt: $("setmenu").innerText }));
  ok(st.sec === "udp" && /Address already in use/.test(st.txt) && /nasłuch działa/.test(st.txt) && /SQ8BWM · FT8 · 14\.074000 MHz/.test(st.txt), "klik → ⚙ → UDP: stan adresów i instancji");
  await p.$eval("#udplist", e => { e.value = "224.0.0.222:2239\n127.0.0.1:2240"; e.dispatchEvent(new Event("change", { bubbles: true })); });
  await p.evaluate(() => window.FAKE.emitEv("wsjtx", { type: "seen", id: "WSJT-X - SQ8BWM", listener: "224.0.0.222:2239", de: "SQ8BWM", mode: "FT4", dial_hz: 14080000, transmitting: false }));
  await sleep(50);
  ok(await p.evaluate(() => /127\.0\.0\.1:2240/.test($("udplist").value) && /FT4/.test($("udpinstat").textContent)), "sygnał WSJT-X nie nadpisuje wpisywanych adresów; tabela stanu odświeżona");
  await p.click("#udpapply"); await sleep(100);
  const uc2 = (await calls(p, "udp_config")).at(-1).cfg;
  ok(JSON.stringify(uc2.listeners) === '["224.0.0.222:2239","127.0.0.1:2240"]' && JSON.parse(await p.evaluate(() => localStorage.getItem("makieta-udp-in"))).listeners[1] === "127.0.0.1:2240",
     "Zastosuj → udp_config z nowymi adresami, zapamiętane");
  await p.keyboard.press("Escape"); await sleep(50);
}

console.log("pasek stanu: baza i ostatnia kopia:");
{
  const sb = await p.evaluate(() => ({ d: $("statusdata").textContent, n: $("statusnote").textContent, c: $("statusnote").style.color, all: $("status").innerText }));
  ok(sb.d === "Baza: ~/dom/log.sqlite" && /^Kopia: /.test(sb.n) && !/PROTOTYP|MAKIETA/.test(sb.all), `pasek stanu: „${sb.d}”, „${sb.n}”`);
  ok(/warn/.test(sb.c), `kopia starsza niż 2 dni — kolor ostrzeżenia (${sb.c})`);
  await p.click("#statusnote"); await sleep(150);
  ok(await p.evaluate(() => !$("setbg").hidden && setSec === "general"), "klik w datę kopii → ⚙ → Ogólne");
  await p.keyboard.press("Escape"); await sleep(50);
}

console.log("kopie bazy (⚙ → Ogólne):");
await p.click("#setbtn"); await p.click('#setnav button[data-sec="general"]'); await sleep(200);
let bk = await p.evaluate(() => $("setmenu").innerText);
ok(/Kopie bazy/.test(bk) && /\/dom\/kopie/.test(bk) && /2 kopie/.test(bk) && /przed zmianą schematu \(5\)/.test(bk) && /10\.0 MB/.test(bk), "lista kopii: katalog, liczba, rodzaje, rozmiary");
await p.click("#bkpnow"); await sleep(200);
bk = await p.evaluate(() => $("setmenu").innerText);
ok((await calls(p, "backup_now")).length === 1 && /Kopia zrobiona: log-reczna/.test(bk) && /3 kopie/.test(bk) && /ręczna/.test(bk), "„Zrób kopię teraz” → backup_now, lista odświeżona");
ok(/Katalogi referencji: PGA 2482 \(2026-12-01\) · POTA 106146 \(2026-12-01\) · WWFF 69771/.test(bk), "Ogólne: stan katalogów referencji");
await p.click("#refcatnow"); await sleep(100);
ok((await calls(p, "ref_catalogs_refresh")).length === 1 && /pobieranie/.test(await p.$eval("#refcatmsg", e => e.textContent)), "„Odśwież katalogi teraz” → ref_catalogs_refresh, w trakcie — pobieranie");
// wersja i katalog danych (1.12, przed SP8X): widać wersję, dziennik jednym kliknięciem; od 2.12 na karcie „O programie”
ok(!/Log4Wave 0\.1\.0/.test(bk) && !/© 2026/.test(bk), "Ogólne bez wersji i licencji (są na karcie „O programie”)");
await p.click('#setnav button[data-sec="about"]'); await sleep(200);
bk = await p.evaluate(() => $("setmenu").innerText);
ok(/^O programie/.test(bk.trim()) && /Log4Wave 0\.1\.0 · abc1234 · 2026-12-01/.test(bk) && /Katalog danych: \/dom\/dane/.test(bk), "O programie: wersja i katalog danych");
await p.click("#opendata"); await sleep(100);
ok((await calls(p, "open_data_dir")).length === 1, "„Pokaż dziennik i dane” → open_data_dir");
ok(await p.evaluate(() => $("helpver").textContent === "Log4Wave 0.1.0 · abc1234 · 2026-12-01"), "wersja także w oknie pomocy (F1)");
// autorstwo, licencja i źródło (2.12, Marek: „nie ma żadnej informacji o autorstwie i źródle programu, nawet licencji”)
ok(/© 2026 SQ8BWM/.test(bk) && /GNU GPL w wersji 3 lub nowszej/.test(bk) && /bez jakiejkolwiek gwarancji/.test(bk) && /Kod źródłowy: github\.com\/sq8bwm\/log4wave/.test(bk)
   && /Licencja \(GPL-3\.0\)/.test(bk) && /Hamlib/.test(bk) && /OpenStreetMap/.test(bk) && /country-files\.com/.test(bk), "O programie: autor, licencja, brak gwarancji, źródło, z czego korzysta");
const urlsBefore = (await calls(p, "open_url")).length;
await p.evaluate(() => [...$("setmenu").querySelectorAll("a[data-url]")].find(a => /Kod źródłowy/.test(a.textContent)).click()); await sleep(50);
await p.evaluate(() => [...$("setmenu").querySelectorAll("a[data-url]")].find(a => /Licencja/.test(a.textContent)).click()); await sleep(50);
ok(JSON.stringify((await calls(p, "open_url")).slice(urlsBefore).map(c => c.url)) === '["https://github.com/sq8bwm/log4wave","https://github.com/sq8bwm/log4wave/blob/main/LICENSE"]',
   "linki „Kod źródłowy” i „Licencja” → open_url (przeglądarka systemu)");
await p.keyboard.press("Escape"); await sleep(50);
await p.click("#helpbtn"); await sleep(100);
const hl = await p.evaluate(() => ({ txt: $("helplegal").innerText, vis: !!$("helplegal").offsetParent }));
ok(hl.vis && /© 2026 SQ8BWM/.test(hl.txt) && /licencja GNU GPL 3\.0 lub nowsza/.test(hl.txt) && /github\.com\/sq8bwm\/log4wave/.test(hl.txt), `stopka okna pomocy: ${hl.txt}`);
await p.evaluate(() => $("helplegal").querySelector("a[data-url]").click()); await sleep(50);
ok((await calls(p, "open_url")).at(-1).url === "https://github.com/sq8bwm/log4wave/blob/main/LICENSE" && !(await p.evaluate(() => $("helpbg").hidden)), "link w stopce pomocy → open_url, okno pomocy zostaje");
await p.keyboard.press("Escape"); await sleep(50);

console.log("nowa wersja (2.12, jak w radiodyplom-bridge):");
// przy starcie (po 5 s) — tu test trwa już dłużej; w pasku nazwa i wersja, bez wyróżnienia
let us = await p.evaluate(() => ({ vis: !$("updstat").hidden, txt: $("updstat").textContent, newer: $("updstat").classList.contains("newer"), col: getComputedStyle($("updstat")).color }));
ok((await calls(p, "update_check")).length === 1 && us.vis && us.txt === "Log4Wave 0.1.0" && !us.newer, `sprawdzenie przy starcie (jedno); w pasku „${us.txt}”, zwykłym kolorem`);
await p.evaluate(() => { window.FAKE.update = { latest: "0.1.1", current: "0.1.0", newer: true, url: "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1" }; return updCheck(); });
us = await p.evaluate(() => ({ txt: $("updstat").textContent, tip: $("updstat").title, newer: $("updstat").classList.contains("newer"),
  red: getComputedStyle($("updstat")).color === getComputedStyle($("syncstat")).getPropertyValue("--bad").trim() || getComputedStyle($("updstat")).color }));
const bad = await p.evaluate(() => { const x = document.createElement("span"); x.style.color = "var(--bad)"; document.body.append(x); const c = getComputedStyle(x).color; x.remove(); return c; });
ok(us.newer && us.txt === "Log4Wave 0.1.0 · nowa wersja 0.1.1" && await p.evaluate(() => getComputedStyle($("updstat")).color) === bad && /masz 0\.1\.0/.test(us.tip),
   `nowsza: „${us.txt}” na czerwono (${us.tip})`);
await p.click("#updstat"); await sleep(150);
let ab = await p.evaluate(() => !$("setbg").hidden && setSec === "about" ? $("setmenu").innerText : "");
ok(/Jest nowsza wersja: 0\.1\.1\./.test(ab) && /Pobierz 0\.1\.1/.test(ab) && await p.evaluate(() => $("updon").checked), "klik w pasek → karta „O programie”: „Jest nowsza wersja: 0.1.1. Pobierz 0.1.1”");
await p.evaluate(() => [...$("setmenu").querySelectorAll("a[data-url]")].find(a => /Pobierz/.test(a.textContent)).click()); await sleep(50);
ok((await calls(p, "open_url")).at(-1).url === "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1", "„Pobierz 0.1.1” → strona wydania w przeglądarce");
await p.click("#updon"); await sleep(100);
const n0 = (await calls(p, "update_check")).length;
await p.evaluate(() => updCheck()); await sleep(50);
ok(await p.evaluate(() => !$("updstat").classList.contains("newer") && $("updstat").textContent === "Log4Wave 0.1.0" && localStorage.getItem("makieta-aktualizacje") === "off") && (await calls(p, "update_check")).length === n0,
   "wyłączone: bez wyróżnienia, samo (przy starcie / raz na dobę) nie pyta");
await p.evaluate(() => { window.FAKE.update = { latest: "0.1.1", current: "0.1.1", newer: false, url: "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.1" }; });
await p.click("#updnow"); await sleep(150);
ab = await p.evaluate(() => $("setmenu").innerText);
ok((await calls(p, "update_check")).length === n0 + 1 && /Masz najnowszą wersję \(sprawdzone \d\d:\d\d UTC\)/.test(ab) && await p.evaluate(() => $("updstat").textContent === "Log4Wave 0.1.1"),
   "„Sprawdź teraz” działa także przy wyłączonym: „Masz najnowszą wersję (sprawdzone …)”");
await p.evaluate(() => { window.FAKE.handlers.update_check = () => Promise.reject("sprawdzanie wersji: Dns Failed"); });
await p.click("#updnow"); await sleep(150);
ab = await p.evaluate(() => $("setmenu").innerText);
ok(/Nie udało się sprawdzić, czy jest nowsza wersja \(\d\d:\d\d UTC\): sprawdzanie wersji: Dns Failed/.test(ab) && await p.evaluate(() => !$("updstat").classList.contains("newer")),
   `brak sieci: opis na karcie, pasek bez wyróżnienia (${ab.split("\n").filter(l => /prawdz/.test(l)).join(" / ")})`);
ok(await p.evaluate(() => upd.retry !== null), "po nieudanej próbie — ponowienie zaplanowane (za godzinę)");
await p.click("#updon"); await sleep(50);
await p.evaluate(() => { window.FAKE.handlers.update_check = () => ({ latest: "0.1.0", current: "0.1.0", newer: false, url: "https://github.com/sq8bwm/log4wave/releases/tag/v0.1.0" }); return updCheck(true); });
ok(await p.evaluate(() => upd.retry === null), "udana próba odwołuje ponowienie");
ok(await p.evaluate(() => localStorage.getItem("makieta-aktualizacje") === "on"), "włączone z powrotem");
await p.evaluate(() => { delete window.FAKE.handlers.update_check; delete window.FAKE.update; });
await p.keyboard.press("Escape"); await sleep(50);

console.log("znak stacji łączności w Wavelogu (29.11):");
await p.evaluate(() => openEdit(log.find(q => q.uuid === "u1")._id)); await sleep(100);
ok(await p.evaluate(() => $("e_st").disabled && /już w Wavelogu/.test($("e_st").title)), "okno edycji łączności w Wavelogu — „Mój znak” zablokowany z dymkiem");
await p.keyboard.press("Escape"); await sleep(80);
await p.evaluate(() => openEdit(log.find(q => q.uuid === "u5")._id)); await sleep(100);
ok(await p.evaluate(() => !$("e_st").disabled), "łączność niewysłana — „Mój znak” do zmiany");
await p.keyboard.press("Escape"); await sleep(80);
const ue0 = (await calls(p, "update_qso")).length;
await p.evaluate(() => { sel.clear(); for (const u of ["u1", "u4"]) sel.add(log.find(q => q.uuid === u)._id); paintSel(); openBulk(); }); await sleep(100);
await p.select("#b_field", "st"); await p.evaluate(() => $("b_field").dispatchEvent(new Event("change", { bubbles: true }))); await sleep(80);
await p.evaluate(() => { $("b_val").value = "SQ8BWA"; $("b_val").dispatchEvent(new Event("input", { bubbles: true })); $("b_val").dispatchEvent(new Event("change", { bubbles: true })); applyBulk(); }); await sleep(200);
const ue = (await calls(p, "update_qso")).slice(ue0);
ok(ue.length === 1 && ue[0].q.st === "SQ8BWA" && /1 zaznaczonych łączności jest już w Wavelogu/.test(await p.evaluate(() => document.getElementById("uidlg")?.innerText || "")),
   `zmiana masowa znaku: łączność w Wavelogu pominięta z informacją, niewysłana zmieniona (${ue.map(x => x.uuid).join()})`);
await p.click("#uidlg-ok").catch(() => {}); await sleep(80);
await p.evaluate(() => dbError("Zmiana łączności", "qso.err.st_linked|SQ8BWM")); await sleep(50);
ok(await p.evaluate(() => /jest już w Wavelogu jako SQ8BWM/.test(document.querySelector(".dberr")?.textContent || "")), "błąd z części systemowej po ludzku");
await p.evaluate(() => document.querySelectorAll(".dberr").forEach(e => e.remove()));
await p.evaluate(() => { sel.clear(); paintSel(); });

console.log("zapis z odznaczonym „Wavelog”:");
ok(await p.$eval("#wltog", e => !e.classList.contains("off") && !!e.querySelector("img")), "przycisk Wavelog z ikoną, włączony");
await p.click("#wltog");
ok(await p.$eval("#wltog", e => e.classList.contains("off") && /WYŁĄCZONA/.test(e.title)), "klik — wyłączony (szary), dymek „WYŁĄCZONA”");
await p.click("#call"); await p.type("#call", "TE5TXY"); await p.keyboard.press("Enter"); await sleep(150);
const aq = await calls(p, "add_qso");
ok(aq.length === 1 && aq[0].q.callsign === "TE5TXY" && aq[0].q.wavelog === false, "add_qso z wavelog: false");
await p.click("#wltog");
ok(await p.$eval("#wltog", e => !e.classList.contains("off")), "drugi klik — włączony");
ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
await p.close();

console.log("szybki błąd synchronizacji (zdarzenia przed odpowiedzią):");
{
  const { p, errors } = await open();
  await p.evaluate(() => { window.FAKE.failFast = true; });
  await p.click("#syncbtn"); await sleep(1500);
  const st = await p.evaluate(() => ({ running: sync.running, body: $("syncbody").innerText, stat: $("syncstat").innerText, run: $("syncbtn").classList.contains("run") }));
  ok(!st.running && !st.run && /brak tokenu/.test(st.body), `nie kręci się bez końca: raport z błędem („${st.stat}”)`);
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("wysyłka od razu po zapisie, bez sieci — ponawianie:");
{
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(fakeBackend, "pl");
  await p.evaluateOnNewDocument(() => { window.SYNC_RETRY_FIRST = 300; });   // ponawianie co 0,3 s zamiast 30 s
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/makieta/index.html`); await sleep(2600);   // wysyłka po uruchomieniu (2 s) — nic nie czeka
  const pc = () => p.evaluate(() => window.FAKE.pushCalls || 0);
  const start = await pc();
  ok(start === 1, `po uruchomieniu jedna wysyłka czekających (${start})`);
  await p.click("#call"); await p.type("#call", "TE5TPU"); await p.keyboard.press("Enter"); await sleep(1400);
  const sent = await p.evaluate(() => ({ s: log.find(q => q.uuid === "new-TE5TPU")?.sync, stat: $("syncstat").innerText }));
  ok(await pc() === start + 1 && sent.s === "ok", `zapis → wysyłka po ~1 s, w logu ✓ (${sent.s})`);
  ok(/Wavelog ✓ .* wysłano 1/.test(sent.stat), `pasek stanu: „${sent.stat}”`);
  await p.evaluate(() => { window.FAKE.offline = true; });
  await p.click("#call"); await p.type("#call", "TE5TPV"); await p.keyboard.press("Enter"); await sleep(1300);
  const off = await p.evaluate(() => ({ s: log.find(q => q.uuid === "new-TE5TPV")?.sync, stat: $("syncstat").innerText, cls: $("syncstat").className }));
  ok(off.s === "wait" && /brak połączenia — 1 łączność czeka/.test(off.stat) && /warn/.test(off.cls), `bez sieci: ⏳ i „${off.stat}”`);
  const c1 = await pc(); await sleep(1000);
  ok(await pc() > c1, `ponawia sama (${await pc() - c1} prób w 1 s przy 0,3 s / 0,6 s)`);
  await sleep(1300);   // odstęp rośnie (≥ 1,2 s) — „online” musi zadziałać szybciej niż ponowienie
  await p.evaluate(() => { window.FAKE.offline = false; });
  const c2 = await pc();
  await p.evaluate(() => window.dispatchEvent(new Event("online"))); await sleep(150);
  const back = await p.evaluate(() => ({ s: log.find(q => q.uuid === "new-TE5TPV")?.sync, stat: $("syncstat").innerText }));
  ok(await pc() === c2 + 1 && back.s === "ok" && /wysłano 1/.test(back.stat), `powrót sieci („online”) → wysłana od razu: „${back.stat}”`);
  const c3 = await pc(); await sleep(2500);
  ok(await pc() === c3, "po wysłaniu bez dalszych prób");
  await p.click("#setbtn"); await p.click('#setnav button[data-sec="wavelog"]'); await sleep(100);
  const opts = await p.$$eval("#wlpull option", o => o.map(x => x.value).join());
  ok(opts === "manual,start,15,60" && await p.$eval("#wlpull", e => e.value) === "manual", `ustawienie pobierania: ${opts}, domyślnie ręcznie`);
  await p.select("#wlpull", "start");
  ok(await p.evaluate(() => localStorage.getItem("makieta-wl-pobieranie")) === "start", "wybór zapamiętany");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}
for (const [synced, what] of [[true, "konto po pierwszej synchronizacji"], [false, "konto bez pierwszej synchronizacji"]]) {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(fakeBackend, "pl");
  await p.evaluateOnNewDocument(s => { localStorage.setItem("makieta-wl-pobieranie", "start"); if (s) window.FAKE.accounts[0].last_sync = "2026-11-20T12:00:00.000Z"; }, synced);
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/makieta/index.html`); await sleep(5000);
  const full = (await calls(p, "sync_start")).filter(x => !x.pushOnly);
  const win = await p.$eval("#syncbg", e => e.hidden);
  ok(synced ? full.length === 1 && full[0].dryRun === false && win : full.length === 0,
     `pobieranie przy uruchomieniu, ${what}: ${synced ? "w tle, bez okna" : "nic (nigdy samo jako próba)"}`);
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("lokalizacja łączności:");
{
  const { p, errors } = await open();
  const cell = (call) => p.evaluate(c => { const i = VCOLS.findIndex(x => x[0] === "loc"); const tr = [...$("rows").querySelectorAll("tr")].find(r => r.innerText.includes(c));
    const td = tr && tr.children[i]; return td ? { text: td.textContent, none: td.classList.contains("loc-none"), title: td.title } : null; }, call);
  const head = await p.evaluate(() => [...document.querySelectorAll("#loghead th, thead th")].map(th => th.textContent.trim()));
  ok(head.some(h => /^Lokalizacja/.test(h)), `kolumna „Lokalizacja” domyślnie widoczna (${head.join(", ")})`);
  const a = await cell("TE5TAA"), b = await cell("TE5TMS"), c = await cell("TE5TMT");
  ok(a && a.text === "Dom · KO11BB44" && !a.none, `Dom (lokator 8 znaków, dopasowanie po 6): ${JSON.stringify(a)}`);
  ok(b && /KO01XH · POTA PL-0371, WWFF SPFF-0049/.test(b.text) && /Aktywacja/.test(b.title), `aktywacja (MY_SIG = POTA to duplikat): ${JSON.stringify(b)}`);
  ok(c && c.none && c.text === "KO02AA" && /Nie pasuje/.test(c.title), `bez pasującej lokalizacji — sam lokator, kursywą: ${JSON.stringify(c)}`);
  await p.type("#search", "SPFF-0049"); await sleep(300);
  ok(await p.evaluate(() => filtered.length === 1 && filtered[0].callsign === "TE5TMS"), "wyszukiwanie obejmuje lokalizację");
  await p.$eval("#search", e => { e.value = ""; e.dispatchEvent(new Event("input")); }); await sleep(300);
  await p.evaluate(() => openEdit(log.find(q => q.callsign === "TE5TAA")._id)); await sleep(100);
  ok(await p.evaluate(() => $("e_loc").value === "Dom · KO11BB44" && $("e_loc").disabled), "okno edycji: lokalizacja (tylko do odczytu)");
  await p.keyboard.press("Escape"); await sleep(50);
  // nowa łączność przed odczytem z bazy — po location_id
  ok(await p.evaluate(() => qsoLocText({ st: "SQ8BWM", location_id: 6 }) === locLabel(LOCATIONS.SQ8BWM.find(l => l.id === 6))), "nowa łączność: po location_id");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("zasilanie radia:");
{
  const { p, errors } = await open();
  ok(await p.evaluate(() => $("pwrbtn").hidden), "bez połączenia CAT — bez przycisku zasilania");
  await p.evaluate(() => { window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 21025000, mode: "USB", passband: 2400, power_w: 100, rig: "Icom IC-7300" });
    window.FAKE.emitCat({ type: "power", on: false }); }); await sleep(50);
  const b0 = await p.evaluate(() => ({ hidden: $("pwrbtn").hidden, cls: $("pwrbtn").className, title: $("pwrbtn").title }));
  ok(!b0.hidden && b0.cls === "" && /wyłączone/.test(b0.title), `CAT połączony, radio wyłączone — szary ⏻ (${JSON.stringify(b0)})`);
  await p.click("#pwrbtn"); await sleep(30);
  ok((await calls(p, "cat_set_powerstat")).at(-1)?.on === true && await p.evaluate(() => $("pwrbtn").className === "pending"), "klik — włączanie, żółty w trakcie");
  await sleep(100);
  ok(await p.evaluate(() => $("pwrbtn").className === "on" && /włączone/.test($("pwrbtn").title)), "radio włączone — zielony");
  await p.click("#pwrbtn"); await sleep(50);
  ok(await p.evaluate(() => !!$("uidlg") && /Wyłączyć radio/.test($("uidlg").innerText)), "wyłączanie — z potwierdzeniem");
  await p.click("#uidlg-cancel"); await sleep(50);
  ok((await calls(p, "cat_set_powerstat")).length === 1, "anulowane — bez polecenia");
  await p.evaluate(() => { pttOn = true; }); await p.click("#pwrbtn"); await sleep(50);
  ok(await p.evaluate(() => /nadawania/.test($("uidlg")?.innerText || "")), "w czasie nadawania — nie wyłącza");
  await p.click("#uidlg-ok"); await p.evaluate(() => { pttOn = false; });
  await p.evaluate(() => window.FAKE.emitCat({ type: "lost", error: "x" })); await sleep(50);
  ok(await p.evaluate(() => $("pwrbtn").hidden), "CAT zerwany — przycisk znika");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("mapa:");
{
  const { p, errors } = await open();
  const m = await p.evaluate(() => {
    const near = (a, b, e) => Math.abs(a - b) <= e;
    const w = toPx(0, 0, 1), pl = toPx(52.25, 21.0, 0);
    const gc = gcPoints([52, 21], [40.7, -74]);
    const eq = sunPos(new Date("2026-03-20T12:00:00Z")), sol = sunPos(new Date("2026-06-21T12:00:00Z")), mid = sunPos(new Date("2026-03-20T00:00:00Z"));
    return { w, pl, gc0: gc[0], gcN: gc.at(-1), gcMidLat: gc[48][0], eq, sol, mid,
      ok: near(w[0], 256, 1e-9) && near(w[1], 256, 1e-9) && near(pl[0], 142.9, 0.2) && near(pl[1], 84.6, 0.5) };
  });
  ok(m.ok, `rzut Mercatora: (0,0) z=1 → ${m.w}; Warszawa z=0 → ${m.pl.map(x => x.toFixed(1))}`);
  ok(Math.abs(m.gc0[0] - 52) < 1e-6 && Math.abs(m.gcN[1] + 74) < 1e-6 && m.gcMidLat > 52, `koło wielkie Warszawa → Nowy Jork idzie na północ (środek ${m.gcMidLat.toFixed(1)}°N)`);
  ok(Math.abs(m.eq.dec) < 0.6 && Math.abs(m.eq.lon) < 4 && Math.abs(m.sol.dec - 23.44) < 0.3 && Math.abs(Math.abs(m.mid.lon) - 180) < 4,
     `słońce: równonoc 12 UTC dek. ${m.eq.dec.toFixed(2)}° dł. ${m.eq.lon.toFixed(1)}°; przesilenie ${m.sol.dec.toFixed(2)}°; północ UTC dł. ${m.mid.lon.toFixed(1)}°`);
  // korespondent z lokatorem: mapa OSM, widok obejmuje obie stacje, kafelki z programu
  await p.evaluate(() => { $("map").style.height = "260px"; });
  await p.type("#call", "TE5TMAP"); await p.$eval("#grid", e => { e.value = "JN99LQ"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(400);
  const v = await p.evaluate(() => { osmMap(); const me = gridLatLon(myGrid()), dx = gridLatLon("JN99LQ");
    const pos = ll => { const [x, y] = toPx(ll[0], ll[1], mv.z); return [x - (mv.cx - mv.w / 2), y - (mv.cy - mv.h / 2)]; };
    return { osm: $("map").classList.contains("osm"), z: mv.z, me: pos(me), dx: pos(dx), w: mv.w, h: mv.h, info: $("map").querySelector(".mapinfo").textContent,
      tiles: window.FAKE.tiles || [], imgs: $("map").querySelectorAll(".tiles img[src]").length, hits: mv.hits.map(h => h.label) }; });
  const inside = pt => pt[0] > 10 && pt[0] < v.w - 10 && pt[1] > 10 && pt[1] < v.h - 10;
  ok(v.osm && inside(v.me) && inside(v.dx) && v.z >= 5, `widok dopasowany: z=${v.z}, ja ${v.me.map(Math.round)}, on ${v.dx.map(Math.round)} w ${v.w}×${v.h}`);
  ok(v.tiles.length > 0 && v.tiles.every(k => { const [z, x, y] = k.split("/").map(Number); return y >= 0 && y < 2 ** z && x >= 0 && x < 2 ** z; }) && v.imgs > 0,
     `kafelki przez map_tile (${v.tiles.length}, np. ${v.tiles[0]}), w widoku ${v.imgs}`);
  ok(/°/.test(v.info) && /km/.test(v.info), `na mapie azymut i odległość: ${v.info}`);
  ok(v.hits.some(h => /TE5TMAP/.test(h)) && v.hits.some(h => /SQ8BWM/.test(h)), `znaczniki z podpowiedziami: ${v.hits.filter(h => /TE5TMAP|SQ8BWM/.test(h)).join(" | ")}`);
  // podpowiedź po najechaniu na znacznik korespondenta
  const r = await (await p.$("#map")).boundingBox();
  await p.mouse.move(r.x + v.dx[0], r.y + v.dx[1]); await sleep(50);
  ok(await p.evaluate(() => !$("map").querySelector(".maptip").hidden && /TE5TMAP/.test($("map").querySelector(".maptip").textContent)), "podpowiedź nad znacznikiem");
  // przybliżenie kółkiem i dwuklik
  await p.mouse.wheel({ deltaY: -100 }); await sleep(100);
  const z2 = await p.evaluate(() => [mv.z, mv.user]);
  ok(z2[0] === v.z + 1 && z2[1], `kółko przybliża (z ${v.z} → ${z2[0]})`);
  await p.mouse.click(r.x + 30, r.y + 30, { clickCount: 2 }); await sleep(100);
  ok(await p.evaluate(z => mv.z === z && !mv.user, v.z), "dwuklik — z powrotem widok dopasowany");
  // położenie spotów: komentarz (po strzałce), log, formularz, pamięć wyszukiwań; inaczej środek kraju (≈)
  const sp = await p.evaluate(async () => {
    const r = {};
    r.ft8 = commentGrid("FT8 JN55mj -> JO22", "PC2J"); r.cq = commentGrid("CQ15 up 2", "K1ABC"); r.one = commentGrid("loc KN09ab", "SP9X");
    log[0].grid = "JO90US"; logChanged();
    r.fromLog = spotPos({ call: log[0].callsign, comment: "" })?.grid;
    $("call").value = "TE5TFORM"; $("grid").value = "KO02NB";
    r.fromForm = spotPos({ call: "TE5TFORM", comment: "" })?.grid;
    window.visibleSpots = () => [{ call: "SP9ZZZ", comment: "" }, { call: "TE5TNONE", comment: "" }];
    askSpotGrids(); await new Promise(res => setTimeout(res, 100));
    r.cache = spotPos({ call: "SP9ZZZ", comment: "" })?.grid;
    r.none = spotPos({ call: "TE5TNONE", comment: "" });
    r.asked = window.FAKE.calls.filter(x => x[0] === "cached_grids").at(-1)?.[1]?.calls;
    return r;
  });
  ok(sp.ft8 === "JO22" && sp.cq === null && sp.one === "KN09AB", `lokator z komentarza: FT8 „JN55mj -> JO22” → ${sp.ft8}; „CQ15” → ${sp.cq}; „loc KN09ab” → ${sp.one}`);
  ok(sp.fromLog === "JO90US" && sp.fromForm === "KO02NB", `z logu ${sp.fromLog}, z formularza (bieżący znak) ${sp.fromForm}`);
  ok(sp.cache === "KN09XX" && sp.none === null && JSON.stringify(sp.asked) === JSON.stringify(["SP9ZZZ", "TE5TNONE"]), `z pamięci wyszukiwań (cached_grids ${JSON.stringify(sp.asked)}) → ${sp.cache}; bez niczego i bez tabeli krajów — brak`);
  await p.evaluate(() => { $("call").value = "TE5TMAP"; $("grid").value = "JN99LQ"; osmMap(); });
  // prawy przycisk na mapie: warstwy, wygląd, jasność
  await p.mouse.click(r.x + 40, r.y + 40, { button: "right" }); await sleep(100);
  const mm = await p.evaluate(() => ({ open: !!$("mapmenu"), labels: [...$("mapmenu").querySelectorAll("label")].map(l => l.textContent.trim()), dim: !$("mapmenu").querySelector(".dim").hidden }));
  ok(mm.open && mm.labels.includes("Szara strefa") && mm.labels.includes("ciemna") && mm.dim, `menu mapy: ${mm.labels.join(" | ")}`);
  ok(await p.evaluate(() => /◆ spot/.test($("mapmenu").querySelector(".legend").textContent) && /przerywana/.test($("mapmenu").querySelector(".legend").textContent)), "w menu legenda (kształty, puste, linie)");
  await p.evaluate(() => { const c = $("mapmenu").querySelector('[data-mlayer="grey"]'); c.click(); });
  await p.$eval("#mmdim", e => { e.value = "180"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(50);
  ok(await p.evaluate(() => !mapLayers.grey && mapLayers.dim === 180 && /brightness\(180%\)/.test($("map").querySelector(".tiles").style.filter)
     && JSON.parse(localStorage.getItem("makieta-mapa-warstwy")).dim === 180), "menu: szara strefa wyłączona, jasność 180% — od razu i zapamiętane");
  await p.keyboard.press("Escape"); await sleep(50);
  ok(await p.evaluate(() => !$("mapmenu")), "Esc zamyka menu mapy");
  await p.evaluate(() => { mapLayers.grey = true; mapLayers.dim = 90; saveMapLayers(); });
  // warstwy: łączności z okresu, wyłączanie
  const nq = await p.evaluate(() => { log[0].grid = "JO90US"; log[1].grid = "KN09XX"; logChanged(); mapLayers.range = "all"; osmMap(); return mv.hits.filter(h => !h.spot && !/TE5TMAP|SQ8BWM/.test(h.label)).length; });
  const nq0 = await p.evaluate(() => { mapLayers.qsos = false; osmMap(); return mv.hits.filter(h => !h.spot && !/TE5TMAP|SQ8BWM/.test(h.label)).length; });
  ok(nq > 0 && nq0 === 0, `warstwa „Moje łączności”: ${nq} punktów, wyłączona — ${nq0}`);
  await p.evaluate(() => { setSec = "map"; openSettings(); }); await sleep(100);
  await p.select("#maprange", "custom"); await sleep(50);
  ok(await p.evaluate(() => !$("maprangec").hidden && JSON.parse(localStorage.getItem("makieta-mapa-warstwy")).range === "custom"), "ustawienia: okres „od – do” z datami, zapamiętany");
  // ciemna mapa: przy ciemnej skórce sama (jak motyw loggera), suwak jasności, „jasna” — bez filtra
  const f1 = await p.evaluate(() => $("map").querySelector(".tiles").style.filter);
  ok(/invert\(100%\) hue-rotate\(180deg\) brightness\(90%\)/.test(f1), `ciemna skórka → ciemna mapa: ${f1}`);
  await p.$eval("#mapdim", e => { e.value = "70"; e.dispatchEvent(new Event("input", { bubbles: true })); }); await sleep(50);
  ok(await p.evaluate(() => /brightness\(70%\)/.test($("map").querySelector(".tiles").style.filter) && $("mapdimv").textContent === "70%"), "suwak jasności — od razu na mapie");
  await p.select("#maplook", "light"); await sleep(50);
  ok(await p.evaluate(() => $("map").querySelector(".tiles").style.filter === "none" && !$("map").classList.contains("dark")), "„jasna” — kafelki bez filtra");
  await p.select("#maplook", "auto"); await p.evaluate(() => { document.documentElement.style.colorScheme = "light"; osmMap(); });
  ok(await p.evaluate(() => $("map").querySelector(".tiles").style.filter === "none"), "„jak motyw loggera” przy jasnej skórce — jasna");
  await p.evaluate(() => [...document.querySelectorAll('input[name="mapsrc"]')].find(x => x.value === "offline").click()); await sleep(100);
  ok(await p.evaluate(() => !$("map").classList.contains("osm") && !!$("map").querySelector("svg")), "źródło „bez internetu” — na razie kompas");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("pokrętło USB:");
{
  const { p, errors } = await open();
  const emitK = d => p.evaluate(d => window.FAKE.emitEv("knob", d), d);
  ok((await calls(p, "knob_config")).at(-1)?.cfg?.enabled === true, "przy starcie: knob_config z ustawieniami (domyślnie włączone)");
  await emitK({ type: "status", ok: true, path: "/dev/input/by-id/usb-413d_553a-event-if01" });
  const f0 = await p.evaluate(() => freq), step = await p.evaluate(() => Number($("kstep").value));
  await emitK({ type: "turn", n: 1, t: 1000 }); await emitK({ type: "turn", n: 1, t: 2000 }); await sleep(50);
  const f1 = await p.evaluate(() => freq);
  ok(Math.abs((f1 - f0) * 1e6 - 2 * step) < 0.5, `dwa wolne ząbki w prawo: +2 × krok (${step} Hz): ${f0} → ${f1}`);
  await emitK({ type: "turn", n: -1, t: 2010 }); await sleep(50);
  const f2 = await p.evaluate(() => freq);
  ok(Math.abs((f1 - f2) * 1e6 - 10 * step) < 0.5, `szybki ząbek w lewo (10 ms): −10 × krok: ${f1} → ${f2}`);
  await emitK({ type: "key", code: 113, t: 3000 });
  await p.evaluate(() => { setSec = "cat"; openSettings(); }); await sleep(100);
  const st = await p.evaluate(() => $("knobstatus").textContent);
  ok(/podłączone/.test(st) && /113/.test(st), `ustawienia radia: stan pokrętła i ostatni inny klawisz (${st})`);
  await emitK({ type: "status", ok: false, error: "brak dostępu (potrzebna reguła udev z uaccess)" }); await sleep(50);
  ok(/udev/.test(await p.evaluate(() => $("knobstatus").textContent)), "brak dostępu — w linii stanu, bez przerysowania ustawień");
  // nadawanie (25.11): domyślnie nieprzypisane — bez napisu TX
  ok(await p.evaluate(() => $("knobtx").hidden), "domyślnie gałka bez „TX”");
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 14074000, mode: "USB", passband: 2400, power_w: 100, rig: "Hamlib Dummy" }));
  await p.select("#pttpress", "ptt"); await p.select("#pttbar", "ptt"); await p.$eval("#pttmax", e => { e.value = "90"; }); await p.click("#pttapply"); await sleep(100);
  ok(await p.evaluate(() => !$("knobtx").hidden && knobCfg.press === "ptt" && knobCfg.barClick === "ptt" && catCfg.ptt_max_s === 90),
     "ustawienia: wciśnięcie i klik → nadawanie, limit 90 s; gałka z „TX”");
  ok((await calls(p, "cat_config")).at(-1)?.cfg?.ptt_max_s === 90, "limit nadawania idzie do wątku CAT");
  await p.evaluate(() => closeSettings()); await sleep(50);
  // zmiana ustawień CAT zrywa połączenie (wątek łączy się od nowa) — jak w programie: znów „połączono”
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 14074000, mode: "USB", passband: 2400, power_w: 100, rig: "Hamlib Dummy" }));
  await emitK({ type: "key", code: 164, t: 5000 }); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).at(-1)?.on === true && await p.evaluate(() => pttOn && $("knob").classList.contains("txon")), "wciśnięcie pokrętła → nadawanie, gałka czerwona");
  await p.keyboard.press("Escape"); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).at(-1)?.on === false && await p.evaluate(() => !pttOn && !$("knob").classList.contains("txon")), "Esc kończy nadawanie");
  // pokrętło w drugim trybie (29.11): wciśnięcie wysyła 113 (KEY_MUTE) — też nadawanie
  const pt0 = (await calls(p, "cat_set_ptt")).length;
  await emitK({ type: "key", code: 113, t: 5500 }); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).slice(pt0).at(-1)?.on === true, "wciśnięcie w drugim trybie pokrętła (kod 113) → nadawanie");
  await p.keyboard.press("Escape"); await sleep(100);
  // stan nadawania z radia (29.11): radio nadaje bez loggera — gałka czerwona (sam pierścień), dymek „Radio nadaje”
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "USB", passband: 2400, power_w: 50, rig: "Icom IC-7300", ptt_rig: true }));
  await sleep(80);
  const rk = await p.evaluate(() => { const k = $("knob"), cs = getComputedStyle(k); return { on: k.classList.contains("txon"), title: k.title, bg: cs.backgroundColor, border: cs.borderTopColor }; });
  ok(rk.on && /Radio nadaje/.test(rk.title) && rk.bg !== rk.border, `radio nadaje (mikrofon/WSJT-X) — gałka czerwona, środek nie (${JSON.stringify(rk)})`);
  await p.evaluate(() => window.FAKE.emitCat({ type: "state", connected: true, freq_hz: 7074000, mode: "USB", passband: 2400, power_w: 50, rig: "Icom IC-7300", ptt_rig: false }));
  await sleep(80);
  ok(await p.evaluate(() => !$("knob").classList.contains("txon")), "radio przestało nadawać — gałka zwykła");
  await p.click("#knob"); await sleep(100);
  ok(await p.evaluate(() => pttOn), "klik w gałkę → nadawanie");
  await p.click("#knob"); await sleep(100);
  ok(await p.evaluate(() => !pttOn), "drugi klik → odbiór");
  const nCalls = (await calls(p, "cat_set_ptt")).length;
  const kb = await (await p.$("#knob")).boundingBox();
  await p.mouse.move(kb.x + kb.width / 2, kb.y + 3); await p.mouse.down(); await p.mouse.move(kb.x + kb.width - 2, kb.y + kb.height / 2, { steps: 6 }); await p.mouse.up(); await sleep(100);
  ok((await calls(p, "cat_set_ptt")).length === nCalls, "obracanie gałki myszą nie włącza nadawania");
  await p.evaluate(() => window.FAKE.emitCat({ type: "ptt", on: false, reason: "timeout", ok: true })); await sleep(100);
  ok(await p.evaluate(() => $("uidlg") && /90 s/.test($("uidlg").innerText)), "limit czasu — komunikat");
  await p.click("#uidlg-ok"); await sleep(50);
  await p.evaluate(() => { knobCfg.press = "step"; }); const st0 = await p.evaluate(() => $("kstep").value);
  await emitK({ type: "key", code: 164, t: 6000 }); await sleep(50);
  ok(await p.evaluate(s => $("kstep").value !== s, st0), `wciśnięcie = przełącz krok: ${st0} → ${await p.evaluate(() => $("kstep").value)}`);
  await p.evaluate(() => { setSec = "cat"; openSettings(); }); await sleep(100);
  await p.$eval("#knobon", e => { e.checked = false; }); await p.click("#knobapply"); await sleep(50);
  ok((await calls(p, "knob_config")).at(-1)?.cfg?.enabled === false && await p.evaluate(() => JSON.parse(localStorage.getItem("makieta-pokretlo")).enabled === false),
     "wyłączenie: knob_config(enabled false), zapamiętane");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("menu pod prawym przyciskiem:");
{
  const { p, errors } = await open();
  const ctx = (sel) => p.evaluate(sl => { const el = document.querySelector(sl); const r = el.getBoundingClientRect();
    const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: r.left + 5, clientY: r.top + 5 }); el.dispatchEvent(ev);
    return { prevented: ev.defaultPrevented, items: $("ctxmenu") ? [...$("ctxmenu").children].map(x => x.tagName === "HR" ? "-" : x.textContent) : null }; }, sel);
  const a = await ctx('#rows tr:nth-child(2) td:nth-child(3)');
  const st = await p.evaluate(() => ({ n: sel.size, call: log.find(q => sel.has(q._id)).callsign }));
  ok(a.prevented && st.n === 1 && a.items && a.items[0] === "Edytuj…" && a.items.includes(`Kopiuj znak ${st.call}`) && a.items.includes(`Pokaż ${st.call} w QRZ.com`)
     && a.items.at(-1) === "Usuń…" && !a.items.some(x => /Spotuj|UDP/.test(x)), `wiersz: zaznaczony i menu ${JSON.stringify(a.items)}`);
  await p.evaluate(() => { window.__copied = null; window.copyText = s => { window.__copied = s; }; });
  await p.evaluate(() => [...$("ctxmenu").children].find(x => /^Kopiuj znak/.test(x.textContent)).click());
  ok(await p.evaluate(() => window.__copied === log.find(q => sel.has(q._id)).callsign && !$("ctxmenu")), "Kopiuj znak → schowek, menu zamknięte");
  await ctx('#rows tr:nth-child(2) td:nth-child(3)');
  await p.evaluate(() => [...$("ctxmenu").children].find(x => /QRZ\.com/.test(x.textContent)).click()); await sleep(50);
  ok(/^https:\/\/www\.qrz\.com\/db\/[A-Z0-9]+$/.test((await calls(p, "open_url")).at(-1)?.url || ""), `QRZ → open_url ${(await calls(p, "open_url")).at(-1)?.url}`);
  await p.evaluate(() => { clearSel(); for (const q of log.slice(0, 3)) sel.add(q._id); paintSel(); });
  const b = await ctx('#rows tr:nth-child(1) td:nth-child(3)');
  ok(b.items && b.items[0] === "Zmień zaznaczone (3)…" && b.items.includes("Przenieś do lokalizacji (3)…") && b.items.includes("Kopiuj 3 łączności jako tekst")
     && !b.items.some(x => /QRZ/.test(x)) && b.items.at(-1) === "Usuń 3 łączności…" && (await p.evaluate(() => sel.size)) === 3,
     `kilka zaznaczonych: zaznaczenie zostaje, menu ${JSON.stringify(b.items)}`);
  await p.evaluate(() => [...$("ctxmenu").children].find(x => /jako tekst/.test(x.textContent)).click());
  ok(await p.evaluate(() => window.__copied.split("\n").length === 3 && window.__copied.split("\n")[0].split("\t").length === 8), "łączności jako tekst: 3 wiersze, 8 pól (tabulatory)");
  await ctx('#rows tr:nth-child(1) td:nth-child(3)');
  await p.evaluate(() => [...$("ctxmenu").children].at(-1).click()); await sleep(100);
  ok(await p.evaluate(() => !!$("uidlg") && /3/.test($("uidlg").innerText)), "Usuń → pytanie o potwierdzenie");
  await p.click("#uidlg-cancel"); await sleep(50);
  await ctx('#rows tr:nth-child(1) td:nth-child(3)'); await sleep(50); await p.keyboard.press("Escape"); await sleep(50);   // menu nasłuchuje klawiszy od następnego taktu
  ok(await p.evaluate(() => !$("ctxmenu")), "Esc zamyka menu");
  const c = await ctx("#call"), d = await ctx("#topbar, #status");
  ok(!c.prevented && !c.items, "pole tekstowe: menu systemowe (Wytnij / Kopiuj / Wklej)");
  ok(d.prevented && !d.items, "reszta okna: bez menu (bez „Reload”)");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("nowa lokalizacja:");
{
  const { p, errors } = await open();
  await p.evaluate(() => { window.FAKE.accounts[0].scopes = "qso:read qso:write station:read station:write logbook:read logbook:write"; });
  await p.select("#location", "new"); await sleep(150);
  const d0 = await p.evaluate(() => ({ open: !!$("locdlg"), call: $("lc-call").value, acc: $("lc-acc").value, info: $("lc-info").textContent,
    sel: $("location").value, focus: document.activeElement.id }));
  ok(d0.open && d0.call === "SQ8BWM" && d0.acc === "1" && d0.sel !== "new" && d0.focus === "lc-name",
     `„+ nowa lokalizacja…” → okno: znak z profilu, konto jak przy innych lokalizacjach znaku (${JSON.stringify(d0)})`);
  ok(/założę zaraz po zapisie/.test(d0.info), `opis: stacja w Wavelogu od razu (${d0.info})`);
  await p.type("#lc-grid", "ko01xh"); await p.type("#lc-pota", "pl-0371"); await p.type("#lc-wwff", "spff-0049");
  await p.keyboard.press("Enter"); await sleep(150);
  const d1 = await p.evaluate(() => ({ open: !!$("locdlg"), err: $("lc-err").hidden ? "" : $("lc-err").textContent }));
  ok(d1.open && /już jest: „Aktywacja”/.test(d1.err), `ta sama lokalizacja: błąd w oknie, okno zostaje (${d1.err})`);
  await p.evaluate(() => { window.FAKE.onPush = () => { const l = window.FAKE.locs.find(x => x.id === 23); if (!l || !l.pending) return { created: 0, errors: 0 };
    Object.assign(l, { pending: false, note: "token klubowy bez uprawnień oficera — stację zakłada oficer klubu" }); return { created: 0, errors: 1 }; }; });
  await p.$eval("#lc-grid", e => { e.value = ""; }); await p.type("#lc-grid", "KO02AA"); await p.type("#lc-name", "Park");
  await p.click("#lc-ok"); await sleep(400);
  const sent = (await calls(p, "add_location")).at(-1)?.loc;
  ok(sent && sent.callsign === "SQ8BWM" && sent.grid === "KO02AA" && sent.pota === "pl-0371" && sent.name === "Park" && sent.account_id === 1,
     `zapis: ${JSON.stringify(sent)}`);
  const d2 = await p.evaluate(() => ({ open: !!$("locdlg"), loc: $("location").value, label: $("location").selectedOptions[0].textContent,
    push: window.FAKE.calls.filter(x => x[0] === "sync_start" && x[1].pushOnly).length, dlg: $("uidlg") ? $("uidlg").innerText : "" }));
  ok(!d2.open && d2.loc === "23" && /Park · KO02AA/.test(d2.label), `okno zamknięte, nowa lokalizacja wybrana na pasku (${d2.label})`);
  ok(d2.push >= 1 && /nie założyłam/.test(d2.dlg) && /oficera/.test(d2.dlg), `wysyłka od razu; odmowa Waveloga pokazana raz (${d2.dlg.replace(/\n/g, " ")})`);
  await p.click("#uidlg-ok"); await sleep(50);
  await p.evaluate(() => { setSec = "profiles"; openSettings(); }); await sleep(150);
  const tb = await p.evaluate(() => $("setmenu").innerText);
  ok(/stacja #31/.test(tb) && /bez stacji/.test(tb) && /tylko w loggerze/.test(tb), "ustawienia → Profile i lokalizacje: kolumna Wavelog (stacja #31, bez stacji, tylko w loggerze)");
  // wszystkie konta lokalizacji, nie tylko główne (30.11): stacja klubowa widziana dwoma tokenami
  const wlAcc = await p.evaluate(() => { const saved = ACCS, l = Object.values(LOCATIONS).flat().find(x => x.station_id === 31), keep = [l.account_id, l.accounts];
    ACCS = [{ id: 1, name: "SQ8BWM" }, { id: 7, name: "SN0LPU op SQ8BWA" }]; l.account_id = 1; l.accounts = [1, 7];
    openSettings(); const cell = [...document.querySelectorAll("#setmenu td.meta")].find(td => /stacja #31/.test(td.textContent)).innerText;
    ACCS = saved; [l.account_id, l.accounts] = keep; openSettings(); return cell; });
  ok(/stacja #31\s+SQ8BWM, SN0LPU op SQ8BWA/.test(wlAcc), `kolumna Wavelog: wszystkie konta lokalizacji, główne pierwsze („${wlAcc.replace(/\n/g, " | ")}”)`);
  await p.click("#locnew2"); await sleep(100);
  ok(await p.evaluate(() => !!$("locdlg")), "przycisk w ustawieniach otwiera okno");
  await p.keyboard.press("Escape"); await sleep(50);
  ok(await p.evaluate(() => !$("locdlg") && !$("setbg").hidden), "Esc zamyka tylko okno lokalizacji");
  // zmiana istniejącej: ✎ w ustawieniach
  await p.click('button[data-locedit="5"]'); await sleep(100);
  const e0 = await p.evaluate(() => ({ title: $("locdlg").querySelector("h3").textContent, name: $("lc-name").value, gridDis: $("lc-grid").disabled,
    potaDis: $("lc-pota").disabled, act: $("lc-active").checked && $("lc-active").disabled, info: $("lc-info").textContent }));
  ok(e0.title === "Zmiana lokalizacji" && e0.name === "Dom" && e0.gridDis && e0.potaDis && e0.act && /stacji #31/.test(e0.info),
     `✎ → zmiana: nazwa do edycji, lokator i referencje zablokowane, ★ zaznaczona (${JSON.stringify(e0)})`);
  await p.$eval("#lc-name", e => { e.value = ""; }); await p.keyboard.press("Enter"); await sleep(100);
  ok(await p.evaluate(() => !!$("locdlg") && /nie może być pusta/.test($("lc-err").textContent)), "pusta nazwa — błąd w oknie");
  const pushes0 = (await calls(p, "sync_start")).filter(x => x.pushOnly).length;
  await p.type("#lc-name", "Dom — dipol"); await p.type("#lc-qth", "Puławy"); await p.click("#lc-ok"); await sleep(300);
  const up = (await calls(p, "update_location")).at(-1);
  ok(up && up.id === 5 && up.name === "Dom — dipol" && up.qth === "Puławy" && up.active === true, `update_location: ${JSON.stringify(up)}`);
  ok((await calls(p, "sync_start")).filter(x => x.pushOnly).length > pushes0 && /Dom — dipol/.test(await p.evaluate(() => $("setmenu").innerText)),
     "zmiana powiązanej → wysyłka od razu; tabela w ustawieniach odświeżona");
  await p.evaluate(() => closeSettings()); await sleep(50);
  await p.evaluate(() => editLocation("SQ8BWM", 5)); await sleep(100);
  ok(await p.evaluate(() => !!$("locdlg") && !$("lc-del")), "lokalizacja z łącznościami („Dom”) — bez przycisku „Usuń lokalizację”");
  await p.keyboard.press("Escape"); await sleep(50);
  await p.evaluate(() => editLocation("SQ8BWM", 23)); await sleep(100);
  ok(await p.evaluate(() => !!$("lc-del")), "pusta lokalizacja („Park”) — przycisk „Usuń lokalizację”");
  await p.click("#lc-del"); await sleep(100);
  ok(await p.evaluate(() => /Park/.test($("uidlg").innerText)), "pytanie o potwierdzenie");
  await p.click("#uidlg-ok"); await sleep(300);
  ok((await calls(p, "delete_location")).at(-1)?.id === 23 && await p.evaluate(() => !$("locdlg") && !LOCATIONS.SQ8BWM.some(l => l.id === 23)),
     "usunięta: delete_location, okno zamknięte, lokalizacji nie ma na liście");
  await p.select("#location", "edit"); await sleep(100);
  ok(await p.evaluate(() => $("locdlg") && $("lc-name").value === LOCATIONS[profile].find(l => l.id === locationId).name && $("location").value !== "edit"),
     "„✎ zmień tę lokalizację…” na pasku → okno z wybraną lokalizacją");
  await p.keyboard.press("Escape"); await sleep(50);

  // przeniesienie łączności
  await p.evaluate(() => { clearSel(); for (const q of log.slice(0, 2)) sel.add(q._id); paintSel(); }); await sleep(50);
  const mb = await p.evaluate(() => ({ hidden: $("movebtn").hidden, text: $("movebtn").textContent, title: $("movebtn").title }));
  ok(!mb.hidden && mb.text === "Przenieś (2)" && mb.title === "Przenieś do lokalizacji (2)…", `przycisk na pasku zaznaczenia: ${JSON.stringify(mb)}`);
  await p.click("#movebtn"); await sleep(300);
  const m0 = await p.evaluate(() => ({ title: $("movedlg").querySelector("h3").textContent, plan: $("mv-plan").innerText, ok: $("mv-ok").textContent, dis: $("mv-ok").disabled,
    loc: $("mv-loc").value }));
  const dry = (await calls(p, "move_qsos")).at(-1);
  ok(dry && dry.dryRun === true && dry.uuids.length === 2 && String(dry.locationId) === m0.loc, `najpierw próba: ${JSON.stringify(dry)}`);
  ok(/Tylko w loggerze.*\(1\)/.test(m0.plan) && /usunę tam i wyślę na nowo.*\(1\)/.test(m0.plan) && /Nie ruszę \(1\)/.test(m0.plan) && /LoTW wysłana/.test(m0.plan)
     && m0.ok === "Przenieś (2)" && !m0.dis, `podgląd: ${m0.plan.replace(/\n/g, " | ")} · ${m0.ok}`);
  const lq0 = (await calls(p, "list_qsos")).length;
  await p.click("#mv-ok"); await sleep(400);
  const real = (await calls(p, "move_qsos")).at(-1);
  const m1 = await p.evaluate(() => ({ open: !!$("movedlg"), dlg: $("uidlg") ? $("uidlg").innerText : "" }));
  ok(real && real.dryRun === false && !m1.open && (await calls(p, "list_qsos")).length > lq0, "naprawdę: move_qsos, okno zamknięte, log z bazy na nowo");
  ok(/Przeniesione: 2/.test(m1.dlg) && /TE5TMT.*LoTW wysłana/.test(m1.dlg), `nieruszone pokazane: ${m1.dlg.replace(/\n/g, " | ")}`);
  await p.click("#uidlg-ok"); await sleep(50);
  await p.evaluate(() => { clearSel(); paintSel(); }); await sleep(50);
  ok(await p.evaluate(() => $("movebtn").hidden), "bez zaznaczenia przycisku nie ma");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}
{
  // makieta bez części systemowej: lokalizacja w pamięci strony
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/makieta/index.html`); await sleep(400);
  await p.select("#location", "new"); await sleep(100);
  await p.type("#lc-grid", "KN09AA"); await p.type("#lc-name", "Góry"); await p.click("#lc-active"); await p.click("#lc-ok"); await sleep(100);
  const m = await p.evaluate(() => ({ label: $("location").selectedOptions[0].textContent, stars: LOCATIONS[profile].filter(l => l.active).map(l => l.name) }));
  ok(/Góry · KN09AA ★/.test(m.label) && m.stars.join() === "Góry", `makieta: nowa lokalizacja wybrana i domyślna (${JSON.stringify(m)})`);
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("po angielsku:");
{
  const { p, errors } = await open("en");
  await p.click("#syncbtn"); await sleep(100); await p.evaluate(() => window.FAKE.release()); await sleep(200);
  const txt = await p.evaluate(() => $("syncbody").innerText + $("syncbtns").innerText + $("syncstat").innerText);
  await p.click("#syncok"); await p.click("#syncbadge"); await sleep(150);
  const txt2 = await p.evaluate(() => $("decbody").innerText);
  const pl = /[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/;
  ok(/TRIAL/.test(txt) && !pl.test(txt.replace(/„Mike”/g, "")), "raport po angielsku" + (pl.test(txt) ? ": " + txt.match(/.{0,30}[ąćęłńóśźż].{0,30}/)?.[0] : ""));
  ok(/Conflicts \(1\)/.test(txt2) && !pl.test(txt2), "okno decyzji po angielsku");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}
await b.close();
console.log(fails ? `NIEUDANE: ${fails}` : "wszystko OK");
process.exit(fails ? 1 : 0);
