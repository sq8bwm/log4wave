"use strict";
// In the app (Tauri) every change goes to the database through program commands; in the mock-up (browser) only in memory.
const APP = !!window.__TAURI__;
// in the app the status bar is filled from the database read (showDbStatus) — the mock-up text must not come back on a language change
if (APP) for (const id of ["statusdata", "statusnote"]) { const el = document.getElementById(id); el.removeAttribute("data-i18n"); el.textContent = ""; }
const api = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
// a database write error must be loud — never a silent loss of a QSO
function dbError(what, e) {
  console.error(what, e);
  // an error from the backend as a string key with an argument ("qso.err.st_linked|SQ8BWM") — human-readable, in the window language
  const QSO_ERR = { st_linked: "qso.err.st_linked" };   // keys spelled out — test26 checks that every string is used
  const m = String(e).match(/^qso\.err\.(\w+)\|(.*)$/); if (m && QSO_ERR[m[1]]) e = t(QSO_ERR[m[1]], { 0: m[2] });
  document.body.insertAdjacentHTML("afterbegin", `<div class="dberr" style="position:fixed;z-index:50;left:0;right:0;top:0;background:var(--bad);color:#fff;padding:8px 12px;font-weight:600">
    ${esc(t("db.error", { what, err: String(e) }))} <button onclick="this.parentElement.remove()">✕</button></div>`);
}
// Own dialogs (instead of confirm/alert/prompt — in Tauri those are system ones: English buttons, title "JavaScript – tauri://…").
// uiDialog({ title, message, input, ok, cancel, danger }) → Promise: true / text (OK) or null (Cancel, Esc).
function uiDialog({ title = "", message = "", input = null, ok = t("dialog.ok"), cancel = t("dialog.cancel"), danger = false } = {}) {
  return new Promise(resolve => {
    const bg = document.createElement("div");
    bg.id = "uidlg"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
    bg.innerHTML = `<div class="box" style="min-width:380px;max-width:620px;display:grid;gap:12px">
      ${title ? `<h3 style="margin:0">${esc(title)}</h3>` : ""}
      <div style="white-space:pre-line">${esc(message)}</div>
      ${input !== null ? `<input id="uidlg-input" value="${esc(input)}" spellcheck="false">` : ""}
      <div style="display:flex;gap:8px;justify-content:flex-end">
        ${cancel ? `<button id="uidlg-cancel">${esc(cancel)}</button>` : ""}
        <button id="uidlg-ok" style="${danger ? "border-color:var(--bad);color:var(--bad)" : "border-color:var(--accent)"}">${esc(ok)}</button>
      </div></div>`;
    const prev = document.activeElement;
    document.body.appendChild(bg);
    const done = v => { bg.remove(); if (prev && prev.focus) prev.focus(); resolve(v); };
    const okv = () => done(input !== null ? $("uidlg-input").value : true);
    bg.addEventListener("click", e => e.stopPropagation());   // clicks inside the dialog do not close the menu underneath
    $("uidlg-ok").addEventListener("click", okv);
    if (cancel) $("uidlg-cancel").addEventListener("click", () => done(null));
    bg.addEventListener("keydown", e => {
      e.stopPropagation();
      if (e.key === "Escape") { e.preventDefault(); done(null); }
      if (e.key === "Enter" && e.target.tagName !== "BUTTON") { e.preventDefault(); okv(); }
    });
    // when deleting, "Cancel" is the default — an accidental Enter deletes nothing
    (input !== null ? $("uidlg-input") : danger && cancel ? $("uidlg-cancel") : $("uidlg-ok")).focus();
    if (input !== null) $("uidlg-input").select();
  });
}
const toDb = q => ({ start_time: q.start_time, end_time: q.end_time, callsign: q.callsign, band: q.band, mode: q.mode,
  submode: q.submode || "", freq: q.freq ?? null, tx_pwr: q.tx_pwr ?? null, rs: q.rs || "", rr: q.rr || "", st: q.st,
  name: q.name || "", qth: q.qth || "", grid: q.grid || "", pota: q.pota || "", wwff: q.wwff || "", sota: q.sota || "",
  iota: q.iota || "", sig: q.sig || "", sig_info: q.sig_info || "", comment: q.comment || "", group_uuid: q.group_uuid || null,
  location_id: q.location_id ?? null, wavelog: q.sync !== "off", operator: q.operator || null });
const $ = id => document.getElementById(id);
const esc = s => String(s ?? "").replace(/[&<>"]/g, c => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
let PROFILES = ["SQ8BWM", "SQ8BWA", "SN0LPU", "SN8N"];   // sample ones (mock-up); in the app from the database — below
// station locations as in Wavelog (samples; in the real program from the API after sync)
let LOCATIONS = {
  SQ8BWM: [{ id: 5, name: "Dom", grid: "KO11BB", active: true, refs: [] },
           { id: 19, name: "Aktywacja POTA/WWFF", grid: "KO01XH", refs: [["POTA", "PL-0000"], ["WWFF", "SPFF-0000"]] },
           { id: 20, name: "Aktywacja LLOTA", grid: "KO11GE", refs: [["LLOTA", "PL-000L"]] }],
  SQ8BWA: [{ id: 16, name: "Dom", grid: "KO11BB", active: true, refs: [] },
           { id: 21, name: "Aktywacja POTA/WWFF", grid: "KO01XH", refs: [["POTA", "PL-0000"], ["WWFF", "SPFF-0000"]] },
           { id: 22, name: "Aktywacja LLOTA", grid: "KO11GE", refs: [["LLOTA", "PL-000L"]] }],
  SN0LPU: [{ id: 31, name: "Klub", grid: "KO11FK", active: true, refs: [] }],
  SN8N:   [{ id: 32, name: "Klub", grid: "KO11FK", active: true, refs: [] }],
};
// In the app: locations from the database (window.LOCS), profiles = callsigns ordered by QSO count
if (window.LOCS) [LOCATIONS, PROFILES] = buildLocations(window.LOCS);   // buildLocations — on sync (below)
// labels as translation keys (i18n/*.js) — text via t() at render time, so a language change applies immediately
// search fields; My call, date, time, band, mode — added later, off by default:
// "SQ8" would then match almost the whole log (my call); the choice is remembered
const FIELDS = { call: "field.call", st: "field.st", date: "field.date", time: "field.time", band: "field.band", emis: "field.mode",
  name: "field.name", qth: "field.qth", grid: "field.grid", refs: "field.refs", comment: "field.comment", loc: "field.loc" };
const FIELDS_DEFAULT = ["call", "name", "qth", "grid", "refs", "comment", "loc"];
// ADIF bands (limits as in the ADIF specification); lists show only the "used" ones from settings
const BANDS = [[0.1357,0.1378,"2190m"],[0.472,0.479,"630m"],[1.8,2,"160m"],[3.5,4,"80m"],[5.06,5.45,"60m"],[7,7.3,"40m"],
  [10.1,10.15,"30m"],[14,14.35,"20m"],[18.068,18.168,"17m"],[21,21.45,"15m"],[24.89,24.99,"12m"],[28,29.7,"10m"],[50,54,"6m"],
  [70,71,"4m"],[144,148,"2m"],[222,225,"1.25m"],[420,450,"70cm"],[1240,1300,"23cm"],[2300,2450,"13cm"]];
const DEF_BANDS = ["160m","80m","60m","40m","30m","20m","17m","15m","12m","10m","6m","2m","70cm"];
let usedBands = new Set(JSON.parse(localStorage.getItem("log4wave-bands") || "null") || DEF_BANDS);
// band list to choose from: used + current (the band of a saved QSO can always be kept)
const optList = (all, used, cur) => [...(cur && !all.includes(cur) ? [cur] : []), ...all.filter(x => used.has(x) || x === cur)]
  .map(x => `<option${x === cur ? " selected" : ""}>${esc(x)}</option>`).join("");
const bandOptions = cur => optList(BANDS.map(b => b[2]), usedBands, cur);

// ---------- references: recognising the programme ----------
// order matters: WWFF before POTA (SPFF-0001 also has the POTA shape); PROGRAM:REF always wins
const REF_RULES = [
  ["WWFF", /^[A-Z0-9]{1,4}FF-\d{4}$/], ["SOTA", /^[A-Z0-9]{1,4}\/[A-Z0-9]{2}-\d{3}$/],
  ["IOTA", /^(AF|AN|AS|EU|NA|OC|SA)-\d{3}$/], ["POTA", /^[A-Z0-9]{1,4}-\d{4,5}(@[A-Z0-9-]+)?$/],
];
const MAIN = ["POTA", "WWFF", "SOTA", "IOTA"];
// POTA programmes ("DME-46179" from a spot was recognised as POTA): since 2025 two-letter prefixes (country ISO) —
// list from pota.app (adif/pota-programs.js); a shape without a known prefix is another programme (DME…) or an old reference (K-1234)
const POTA_PREFIXES = new Set((window.POTA_PROGRAMS && window.POTA_PROGRAMS.prefixes) || []);
// catalogues downloaded by the program (catalogs.rs): a newer PGA gmina list and POTA prefixes replace the built-in ones; state for settings
let refCatalogs = null;
function applyCatalogs(info) {
  refCatalogs = info;
  if (info.PGA && info.PGA.g) { PGA_GMINY.clear(); for (const [k, v] of Object.entries(info.PGA.g)) { const [pw, wj] = String(v[2]).split(", "); PGA_GMINY.set(k, [v[0], pw || "", wj || "", v[1]]); } }
  if (info.POTA && info.POTA.prefixes && info.POTA.prefixes.length > 100) { POTA_PREFIXES.clear(); for (const p of info.POTA.prefixes) POTA_PREFIXES.add(p); }
  for (const [k, v] of [...refNames]) if (v === NOCAT) refNames.delete(k);   // the catalogue has arrived — ask again
  if (!$("setbg").hidden && $("refcatmsg")) $("refcatmsg").textContent = refCatalogsMsg();
}
// PGA gminas (adif/pga-gminy.js from spga.pl, tools/pga-gminy.py): code → [gmina, powiat, voivodeship, active]
const PGA_GMINY = new Map(Object.entries((window.PGA_GMINY && window.PGA_GMINY.g) || {}));
const potaKnown = ref => !POTA_PREFIXES.size || POTA_PREFIXES.has(String(ref).split("-")[0].toUpperCase());
// Programmes without their own ADIF fields — SIG / SIG_INFO (TOTA, PGA, WCA… like LLOTA). The programme word before the number
// decides ("TOTA SPR-0310", "PGA-IA04", "WCA SP00127") — the number alone usually settles nothing; exception: a shape
// nothing else has (bare: "LLPL-0451"). `norm` — the stored form, from the official sites:
//  LLOTA (llota.app, rules pt 2): "LL" + country + number — LLPL-0451 (spots: "LLOTA PL-0495", "LLOTA:PL-0473", "LLPL-…");
//  TOTA (wwtota.com): country prefix + R, hyphen, 4 digits — SPR-0310, OKR-1029, CTR-0314;
//  WCA (wcagroup.org, rules pt 11): country prefix, hyphen, number — SP-00127 ("omitting redundant zeros" allowed → full 5);
//  PGA (spga.pl): gmina code — 2 letters (powiat) + 2 digits, UL02 (2482 gminas; no prefix).
// IOTA and POTA have their own fields — here only the form without a hyphen from comments ("IOTA EU004" → EU-004, "POTA ES0202" → ES-0202).
// In the "References" field the colon form ("LLOTA:PL-0137") stays as typed: the edit dialog shows old QSOs that way —
// saving another field must not silently change them (decision made for LLOTA); in spots — always the stored form.
const SIG_PROGRAMS = [
  { prog: "LLOTA", rx: "(?:LL)?([A-Z]{2})-?(\\d{4,5})", norm: m => `LL${m[1]}-${m[2]}`, bare: "LL([A-Z]{2})-(\\d{4,5})" },
  { prog: "TOTA", rx: "([A-Z0-9]{1,3}R)-?(\\d{4})", norm: m => `${m[1]}-${m[2]}` },
  { prog: "WCA", rx: "(\\d[A-Z]{1,2}|[A-Z]{1,2}\\d(?=-)|[A-Z]{1,2})-?(\\d{1,5})", norm: m => `${m[1]}-${m[2].padStart(5, "0")}` },
  { prog: "PGA", rx: "([A-Z]{2}\\d{2})", norm: m => m[1] },
  { prog: "IOTA", rx: "(AF|AN|AS|EU|NA|OC|SA)-?(\\d{3})", norm: m => `${m[1]}-${m[2]}` },
  // POTA also has its own field — only the form without a hyphen after the word "POTA" ("POTA ES0202" → ES-0202, seen in comments)
  { prog: "POTA", rx: "([A-Z]{2})(\\d{4,5})", norm: m => `${m[1]}-${m[2]}` },
];
function normPrograms(text, spot = false) {
  let s = String(text || "").toUpperCase();
  for (const P of SIG_PROGRAMS) {
    // "PROG ref", "PROG-ref", "PROGref"; in spots also "PROG:ref" (in the field a colon = explicit, stays)
    const sep = spot ? "[\\s:-]*" : "(?:[\\s-]+|(?=[A-Z0-9]))";
    s = s.replace(new RegExp(`\\b${P.prog}${sep}${P.rx}\\b`, "g"), (...m) => `${P.prog}:${P.norm(m)}`);
    if (P.bare) s = s.replace(new RegExp(`(^|[^A-Z0-9:])${P.bare}\\b`, "g"), (all, pre, ...m) => `${pre}${P.prog}:${P.norm(["", ...m])}`);
  }
  return s;
}
// priority order for the single SIG / SIG_INFO pair: the first by order goes to SIG,
// the rest — to the comment ("PGA UL02"), nothing is lost; settings → General
const SIG_ORDER_DEFAULT = ["LLOTA", "WCA", "TOTA", "PGA"];
let sigOrder = (JSON.parse(localStorage.getItem("log4wave-sig-order") || "null") || SIG_ORDER_DEFAULT).map(x => String(x).toUpperCase());
const sigRank = p => { const i = sigOrder.indexOf(p); return i < 0 ? sigOrder.length : i; };
const sigFirst = rs => rs.filter(r => r.ok && !MAIN.includes(r.prog)).sort((a, b) => sigRank(a.prog) - sigRank(b.prog))[0];
// references → QSO fields: SIG / SIG_INFO from the first by order, the rest appended to the comment (if not there yet)
function sigSplit(rs, comment) {
  const first = sigFirst(rs);
  let c = comment || "";
  for (const r of rs) if (r.ok && !MAIN.includes(r.prog) && r !== first && !c.toUpperCase().includes(r.ref.toUpperCase())) c = [c, `${r.prog} ${r.ref}`].filter(Boolean).join(" ");
  return { sig: first ? first.prog : "", sig_info: first ? first.ref : "", comment: c };
}
function parseRefs(text) {
  const rs = normPrograms(text).split(/[\s,;]+/).filter(Boolean).map(tok => {
    const m = tok.match(/^([A-Z0-9]+):(.+)$/);
    const r = m ? { prog: m[1], ref: m[2], ok: true, explicit: true }
      : (hit => hit ? { prog: hit[0], ref: tok, ok: true } : { prog: "?", ref: tok, ok: false, why: t("refs.badformat") })(REF_RULES.find(([, rx]) => rx.test(tok)));
    // POTA with a prefix outside the list — typed by hand: can be saved (old references in the log), tag with a warning
    if (r.ok && r.prog === "POTA" && !potaKnown(r.ref)) r.warn = t("refs.pota.unknown", { p: r.ref.split("-")[0] });
    // POTA / WWFF from the catalogue (when downloaded): not in the catalogue or removed from the programme — warning, can be saved
    if (r.ok && CAT_PROGS.includes(r.prog)) { const n = refNames.get(`${r.prog} ${String(r.ref).toUpperCase()}`);
      if (n === null) r.warn = [r.warn, t("refs.cat.unknown", { p: r.prog, r: r.ref })].filter(Boolean).join(" · "); else if (Array.isArray(n) && !n[1]) r.warn = t("refs.cat.deleted", { p: r.prog, r: r.ref, name: n[0] }); }
    // PGA not in the gmina list (typo) or a suspended gmina — warning, can be saved
    if (r.ok && r.prog === "PGA" && PGA_GMINY.size) { const g = PGA_GMINY.get(r.ref); if (!g) r.warn = t("refs.pga.unknown", { c: r.ref }); else if (!g[3]) r.warn = t("refs.pga.inactive", { c: r.ref, name: g[0] }); }
    return r;
  });
  // ADIF has one SIG / SIG_INFO pair — the other programmes go to the comment (tag with a warning, can be saved)
  const first = sigFirst(rs);
  for (const r of rs) if (r.ok && !MAIN.includes(r.prog) && r !== first) r.warn = [r.warn, t("refs.tocomment", { p: r.prog, first: first.prog })].filter(Boolean).join(" · ");
  return rs;
}
// POTA / WWFF names from catalogues downloaded by the program (catalogs.rs): "PROG REF" → [name, active, extra] | null
// (not in the catalogue); missing key — not asked yet; NOCAT — catalogue not downloaded (no "unknown" warnings)
const refNames = new Map(), NOCAT = "nocat";
// programmes with a catalogue in the backend (catalogs.rs; PGA — list in the window)
const CAT_PROGS = ["POTA", "WWFF", "SOTA", "IOTA", "LLOTA"];
const refName = r => {
  if (r.prog === "PGA") { const g = PGA_GMINY.get(String(r.ref).toUpperCase()); return g ? t("refs.pga.name", { gmina: g[0], powiat: g[1], woj: g[2] }) : ""; }
  const n = refNames.get(`${r.prog} ${String(r.ref).toUpperCase()}`); return Array.isArray(n) ? n[0] + (n[2] && ["POTA", "SOTA", "LLOTA"].includes(r.prog) ? ` (${n[2]})` : "") : "";
};
// names in tooltips of tags already drawn (log, info panel — they were missing in the log): the missing ones from the
// backend in one request, then the tooltips filled in place (without redrawing the log)
function fillRefTitles(root) {
  if (!APP || !root) return;
  const spans = [...root.querySelectorAll(".tag[data-k]")];
  const want = [...new Set(spans.map(e => e.dataset.k).filter(k => !refNames.has(k)))].map(k => k.split(" "));
  const put = () => { for (const e of spans) { const n = refNames.get(e.dataset.k); if (Array.isArray(n) && e.isConnected && !e.title.startsWith(n[0]))
    e.title = [n[0] + (n[2] && /^(POTA|SOTA|LLOTA) /.test(e.dataset.k) ? ` (${n[2]})` : ""), e.title].filter(Boolean).join(" · "); } };
  if (!want.length) return;
  for (const [p, x] of want) refNames.set(`${p} ${x}`, NOCAT);
  api("ref_names", { refs: want }).then(m => { for (const [k, v] of Object.entries(m)) refNames.set(k, v); put(); }).catch(() => {});
}
// names for tags (form, edit dialog): the missing ones from the backend, then the tags again (`again`)
function fetchRefNames(rs, again) {
  if (!APP) return;
  const want = rs.filter(r => r.ok && CAT_PROGS.includes(r.prog)).map(r => [r.prog, String(r.ref).toUpperCase()]).filter(([p, x]) => !refNames.has(`${p} ${x}`));
  if (!want.length) return;
  for (const [p, x] of want) refNames.set(`${p} ${x}`, NOCAT);   // do not ask a second time while in progress
  api("ref_names", { refs: want }).then(m => { let any = false; for (const [k, v] of Object.entries(m)) { refNames.set(k, v); any = true; } if (any) again(); }).catch(() => {});
}
const tag = r => `<span class="tag t-${!r.ok ? "BAD" : MAIN.includes(r.prog) ? r.prog : "SIG"}${r.warn ? " warn" : ""}"${CAT_PROGS.includes(r.prog) ? ` data-k="${esc(r.prog + " " + String(r.ref).toUpperCase())}"` : ""} title="${esc([refName(r), r.warn ? r.warn : r.ok ? (MAIN.includes(r.prog) ? r.prog + "_REF" : "SIG=" + r.prog + " · SIG_INFO") : r.why].filter(Boolean).join(" · "))}"><i>${esc(r.ok || r.prog !== "?" ? r.prog : "?")}</i>${esc(r.ref)}</span>`;
function refsOf(q) {  // references stored in a QSO -> list of {prog, ref}
  const out = [];
  for (const p of MAIN) for (const r of String(q[p.toLowerCase()] || "").split(/[\s,]+/).filter(Boolean)) out.push({ prog: p, ref: r.toUpperCase(), ok: true });
  if (q.sig) out.push({ prog: q.sig.toUpperCase(), ref: q.sig_info || "", ok: true });
  return out;
}
// activation location from the references (when an activation covers several parks, often one is large and another small,
// inside it — best take the smallest unit): QTH and locator from the catalogue; with several
// references — the smallest. Catalogues give no area, so the kind of area comes from the name (in WWFF also the IUCN category):
// SOTA summit, then LLOTA lake and nature reserve, nature-landscape complex, Natura 2000, landscape / national park,
// protected landscape area. Ties — programme order (SOTA, LLOTA, POTA, WWFF), then order in the field.
const PLACE_PROGS = ["SOTA", "LLOTA", "POTA", "WWFF"];
function placeRank(prog, n) {
  if (prog === "SOTA") return 0;
  if (prog === "LLOTA") return 1;
  const s = String(n[0] || ""), k = String(n[4] || "").toUpperCase();
  if (/biosphere|protected landscape|chronionego krajobrazu|national landscape|landschaftsschutz/i.test(s) || k === "V") return 5;
  if (/reserve|rezerwat|reservat|riserva|r[ée]serve|reserva|ecological|u[żz]ytek|pomnik|monument/i.test(s) || ["IA", "IB", "III", "IV"].includes(k)) return 1;
  if (/complex|zesp[óo][łl]|historic|city park/i.test(s)) return 2;
  if (/landscape park|nature park|national park|regional park|park krajobrazowy|park narodowy|naturpark|nationalpark|trail/i.test(s) || k === "II") return 4;
  return 3;   // Natura 2000 and the rest
}
// → {name, grid, prog, ref} | null — null: no reference with a location or catalogue not downloaded (QTH and locator unchanged);
// a reference not in the catalogue — empty (QTH and locator from the previous QSO would belong to another activation)
function refPlace(rs) {
  const cand = rs.filter(r => r.ok && PLACE_PROGS.includes(r.prog)).map((r, i) => ({ r, i, n: refNames.get(`${r.prog} ${String(r.ref).toUpperCase()}`) }));
  if (!cand.length) return null;
  const known = cand.filter(c => Array.isArray(c.n));
  if (!known.length) return cand.some(c => c.n === null) ? { name: "", grid: "", prog: "", ref: "" } : null;
  known.sort((a, b) => placeRank(a.r.prog, a.n) - placeRank(b.r.prog, b.n) || PLACE_PROGS.indexOf(a.r.prog) - PLACE_PROGS.indexOf(b.r.prog) || a.i - b.i);
  const { r, n } = known[0];
  return { name: n[0] || "", grid: n[3] || "", prog: r.prog, ref: r.ref };
}
// the spot the callsign came from: its locator (POTA gives the activator's location) takes precedence over the catalogue's
let spotCtx = { call: "", grid: "" };
function placeValues() {
  const p = refPlace(parseRefs($("ref").value));
  if (!p) return {};
  const sg = spotCtx.call && spotCtx.call === $("call").value.trim().toUpperCase() ? spotCtx.grid : "";
  return { qth: p.name, grid: sg || p.grid };
}
$("ref").addEventListener("input", () => {
  const rs = parseRefs($("ref").value);
  fetchRefNames(rs, () => $("ref").dispatchEvent(new Event("input")));
  autofill(autofill.last || {});
  $("reftags").innerHTML = rs.map(tag).join("") + (rs.some(r => !r.ok) ? ` <span class="meta">— ${esc([...new Set(rs.filter(r => !r.ok).map(r => r.why))].join("; "))}</span>` : "");
});

// ---------- state ----------
let nextId = 1;
let log = QSOS.map(q => ({ ...q, end_time: q.end_time || q.start_time, _id: nextId++, sync: q.sync || "ok" }));   // state from the database (in the mock-up missing = sent)
const sel = new Set(); let anchorId = null;
const visIds = () => filtered.map(q => q._id);   // visible after the filter (computed only when needed)
// log version: changes on every add / edit / delete — invalidates the incremental filter
let logVersion = 0; const logChanged = () => { logVersion++; };
let freshList = []; const markFresh = q => { q.fresh = true; freshList.push(q); };
let freq = 14.074, mode = "USB";
// ---------- operator (Operator → Callsign → Location) ----------
// Operator = a person with their Wavelog tokens: personal account (owner) and club tokens (the account's "Operator" field). A club station
// with several tokens (SN0LPU: two operators) — the QSO goes with the operator's token (sync.rs: route). Callsigns under an operator:
// their personal call, club calls and calls without an account; other people's personal calls never (there the operator is always the owner).
let ACCS = window.ACCS || [];
const accOp = a => String(a.operator || a.owner || "").toUpperCase();
function operatorsList() {
  const ops = [...new Set(ACCS.map(accOp).filter(Boolean))];
  const rank = o => { const i = PROFILES.indexOf(o); return i < 0 ? 1e6 : i; };   // like callsigns: by QSO count
  return ops.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
}
let OPERATORS = operatorsList();
let operator = (() => { const s = localStorage.getItem("log4wave-operator"); return OPERATORS.includes(s) ? s : OPERATORS[0] ?? null; })();
// Callsign-to-operator assignment (show only the selected operator's callsigns; an assignment list):
//   token — a callsign with this operator's Wavelog token (personal account or a club token with them as operator): ⇅, automatic;
//   foreign — someone else's personal call (the operator there is always the owner): never;
//   on / off — the rest (logger only, or a club token of another operator): by hand in Settings → Callsigns and locations,
//   initially from log history (who operated that call). Bar: only token + on; the "all callsigns" option — without foreign.
const accsOf = p => {
  const ids = new Set((LOCATIONS[p] || []).flatMap(l => l.accounts && l.accounts.length ? l.accounts : l.account_id != null ? [l.account_id] : []));
  return [...ids].map(id => ACCS.find(a => a.id === id)).filter(Boolean);
};
let OPASSIGN = JSON.parse(localStorage.getItem("log4wave-operator-calls") || "null");   // { operator: [callsign, …] }
let showAllCalls = localStorage.getItem("log4wave-all-calls") === "1";
function callCell(p, op) {
  const accs = accsOf(p);
  if (accs.some(a => accOp(a) === op)) return "token";
  if (accs.length && accs.every(a => !a.operator)) return "foreign";
  return (OPASSIGN?.[op] || []).includes(p) ? "on" : "off";
}
// first assignment from history: a callsign on which the operator has QSOs (excluding calls with their token and others' personal ones)
function seedAssign() {
  if (OPASSIGN || !OPERATORS.length) return;
  const seen = new Set((typeof QSOS !== "undefined" ? QSOS : window.QSOS || []).filter(q => q.operator && q.st).map(q => q.operator.toUpperCase() + "|" + q.st));
  OPASSIGN = {};
  for (const op of OPERATORS) OPASSIGN[op] = PROFILES.filter(p => seen.has(op + "|" + p) && !["token", "foreign"].includes(callCell(p, op)));
  localStorage.setItem("log4wave-operator-calls", JSON.stringify(OPASSIGN));
}
function setAssign(p, op, on) {
  OPASSIGN ??= {};
  const l = new Set(OPASSIGN[op] || []);
  on ? l.add(p) : l.delete(p);
  OPASSIGN[op] = [...l];
  localStorage.setItem("log4wave-operator-calls", JSON.stringify(OPASSIGN));
}
function profileAllowed(p, op = operator) {
  if (!op || !LOCATIONS[p]) return true;
  const c = callCell(p, op);
  return c !== "foreign" && (showAllCalls || c !== "off");
}
seedAssign();
const opProfiles = () => PROFILES.filter(p => profileAllowed(p));
// empty database (first start): no profile — the log works, saving a QSO waits for a profile
let profile = opProfiles()[0] ?? PROFILES[0] ?? null;
let locationId = profile ? LOCATIONS[profile].find(l => l.active).id : null;
const extras = new Map();   // callsign -> location id
let fields = new Set((JSON.parse(localStorage.getItem("log4wave-search-fields") || "null") || FIELDS_DEFAULT).filter(f => FIELDS[f]));

// ---------- radio: CAT or manual ----------
const bandOf = f => (BANDS.find(b => f >= b[0] && f <= b[1]) || [0, 0, "?"])[2];
const BAND_FREQ = { "2190m": 0.1365, "630m": 0.475, "4m": 70.2, "1.25m": 223.5, "23cm": 1296.2, "13cm": 2320.2, "160m": 1.84, "80m": 3.7, "60m": 5.354, "40m": 7.1, "30m": 10.136, "20m": 14.2, "17m": 18.13, "15m": 21.2,
                    "12m": 24.93, "10m": 28.5, "6m": 50.15, "2m": 145.5, "70cm": 433.5 };
// ADIF modes (adif/modes.js, from the specification): short name = submode or mode → pair [MODE, SUBMODE]
// (LSB → SSB/LSB, FT4 → MFSK/FT4, FT8 → FT8/—); old "import-only" names (PSK31 as MODE) → the proper pair
const ADIF_MAIN = new Map(window.ADIF_MODES.modes);
const EMIS = new Map();
for (const [m, subs] of window.ADIF_MODES.modes) { EMIS.set(m, [m, ""]); for (const x of subs) EMIS.set(x, [m, x]); }
const MODES = [...EMIS.keys()];
// pair from the database → ADIF-compliant pair (old name in MODE without a submode) or null when already compliant or unknown
function adifFix(m, sm) {
  if (ADIF_MAIN.has(m) && (!sm || ADIF_MAIN.get(m).includes(sm))) return null;
  const io = window.ADIF_MODES.import_only[m];
  return io && !sm ? io : null;
}
const adifValid = (m, sm) => ADIF_MAIN.has(m) && (!sm || ADIF_MAIN.get(m).includes(sm));
const DEF_MODES = ["USB", "LSB", "CW", "FM", "AM", "FT8", "FT4", "RTTY"];
let usedModes = new Set(JSON.parse(localStorage.getItem("log4wave-modes") || "null") || DEF_MODES);
const modeOptions = cur => optList(MODES, usedModes, cur);
// ---------- default reports by mode (5 59 599 595 should follow the mode) ----------
// Groups by ADIF MODE (FT4, Q65, JS8 — MFSK submodes) → report on HF and on VHF (from 6 m: repeaters — "5"). Initial
// values as in QLog's mode table (WSJT digital: -1, MFSK: +00, MSK144: 0); can be changed in ⚙ → Modes.
const RST_GROUPS = [["phone", ["SSB", "AM"], "59", "59"], ["fm", ["FM"], "59", "59"], ["dv", ["DIGITALVOICE"], "59", "5"],
  ["cw", ["CW"], "599", "599"], ["rtty", ["RTTY", "PSK"], "599", "599"], ["sstv", ["SSTV"], "595", "595"],
  ["wsjt", ["FT8", "JT65", "JT9"], "-1", "-1"], ["mfsk", ["MFSK"], "+00", "+00"], ["msk", ["MSK144"], "0", "0"],
  ["other", [], "59", "59"]];   // other modes: 59 by default
let rstCfg = JSON.parse(localStorage.getItem("log4wave-rst") || "{}");   // { group: [HF, VHF] } — only changed ones
const rstOf = g => rstCfg[g[0]] || [g[2], g[3]];
function rstDefault(m = mode, f = freq) {
  const M = adifMode(m)[0], g = RST_GROUPS.find(x => x[1].includes(M)) || RST_GROUPS.find(x => x[0] === "other");
  return rstOf(g)[f >= 50 ? 1 : 0];
}
// the report in the form follows mode and band as long as it holds the previous default or is empty (typed ones are left alone)
let rstLast = $("rs").value;
function applyRstDefault() {
  const d = rstDefault();
  if (d === rstLast) return;
  for (const id of ["rs", "rr"]) if ($(id).value === rstLast || $(id).value === "") $(id).value = d;
  rstLast = d;
}
let power = 100, catConnected = true, manual = false, manualForced = false;
// CAT in the app (cat.rs, rigctld): settings in ⚙ → Radio; until the first read — manual with a warning
// tune_ms: frequency is sent to the radio after this pause in turning (only the last one; while turning continuously at most every 1.5 s) —
// like QLog (250 ms); rigctld in wfweb 0.9.5 executes every "F" in turn, so many "F" = the radio steps through intermediate ones
// set_clock: radio clock from the computer (UTC) on connect and once a day — off by default (wfweb 0.9.6 handles
// set_clock wrongly; the fix has been requested)
// clock_mode: "local" — local time with the UTC offset (the radio knows both local and UTC), "utc" — UTC with offset 00:00
// source: "rigctld" — a running rigctld (host:port; wfweb); "usb" — Log4Wave starts its own rigctld for a radio on a
// serial port (rigctld.rs: Windows — Hamlib from the installer; model, COM port, speed 0 = model default)
const CAT_DEFAULT = { enabled: true, host: "127.0.0.1", port: 4532, poll_ms: 500, tune_ms: 250, set_clock: false, clock_mode: "local", ptt_max_s: 120,
  source: "rigctld", model: 0, serial: "", baud: 0 };
let catClock = null;   // last radio clock setting: { ok, error, at }
let catCfg = Object.assign({}, CAT_DEFAULT, JSON.parse(localStorage.getItem("log4wave-cat") || "{}"));
if (!catCfg.tune_v2) { catCfg.tune_ms = CAT_DEFAULT.tune_ms; catCfg.tune_v2 = 1; }   // the old "every N ms" ≠ the current "pause"
let catOff = false, catErr = "", catRig = "", lastTune = 0, rigModeRaw = "", lastPowerSet = 0;
if (APP) { catConnected = false; catOff = !catCfg.enabled; manual = true; manualForced = catCfg.enabled; }
// mode from the radio (rigctld) → mode in the logger; PKT* = radio data mode (FT8 etc. will come from WSJT-X — step 5)
const RIG_MODES = { USB: "USB", LSB: "LSB", CW: "CW", CWR: "CW", AM: "AM", SAM: "AM", FM: "FM", WFM: "FM", FMN: "FM", RTTY: "RTTY", RTTYR: "RTTY",
  PKTUSB: "USB", PKTLSB: "LSB", PKTFM: "FM", PKTAM: "AM" };
function fillRadioLists() { $("mband").innerHTML = bandOptions(bandOf(freq)); $("mmode").innerHTML = modeOptions(mode); }
function showRadio() {
  // digits as separate elements: the mouse wheel over a digit tunes by its value
  const hz = Math.round(freq * 1e6).toString(), n = hz.length;
  $("freq").innerHTML = [...hz].map((d, i) => { const k = n - 1 - i;
    return `<span class="d" data-step="${10 ** k}">${d}</span>` + (k > 0 && k % 3 === 0 ? "." : ""); }).join("");
  $("rmode").textContent = mode; $("rband").textContent = bandOf(freq) === "?" ? t("radio.outofband") : bandOf(freq); $("rpwr").textContent = power;
  $("radioview").hidden = manual; $("radioedit").hidden = !manual;
  if (manual) { fillRadioLists(); $("mpwr").value = power; }
  for (const id of ["rmode", "rband", "rpwrw"]) {   // power clickable together with "W"
  $(id).classList.toggle("click", APP && catConnected && !manual); $(id).title = APP && catConnected && !manual ? t(id === "rmode" ? "radio.mode.pick" : id === "rband" ? "radio.band.pick" : "radio.power.pick") : ""; }
  $("catdot").className = "dot" + (catOff ? " manual" : !catConnected ? " lost" : manual ? " manual" : "");
  $("catdot").title = !APP ? (catConnected ? t("radio.cat.connected") : t("radio.cat.lost"))
    : catOff ? t(catPaused ? "radio.cat.paused" : "radio.cat.off") : catConnected ? t("radio.cat.ok", { rig: catRig || catCfg.host }) : t("radio.cat.down", { err: catErr || "…" });
  showPower();   // also "radio off" (showOff)
  $("catmode").textContent = manual ? t("radio.manual") : t("radio.cat");
  $("catmode").disabled = !catConnected;
  $("catwarn").hidden = catConnected || catOff;
  if (APP) $("rrig").textContent = catOff ? t(catPaused ? "radio.rig.paused" : "radio.rig.manual") : catRig || `rigctld ${catCfg.host}:${catCfg.port}`;
  if (typeof dxcSuggest === "function" && typeof dxc !== "undefined") dxcSuggest();
  applyRstDefault();
}
// events from the CAT thread (cat.rs)
function onCat(p) {
  if (p.type === "state") {
    const back = manualForced || !catConnected;
    catConnected = true; catOff = false; catErr = ""; catRig = p.rig || "";
    if (p.rig_port && p.rig_port !== catRigPort) { catRigPort = p.rig_port; if (!$("setbg").hidden && $("catusbnote")) $("catusbnote").textContent = catUsbNote(); }
    if ((p.ptt_rig === true) !== rigPtt) { rigPtt = p.ptt_rig === true; showTx(); }
    catTx = Array.isArray(p.tx_ranges) ? p.tx_ranges : [];   // the radio's transmit ranges (\dump_state) — list of bands
    if (manualForced) { manual = false; manualForced = false; }   // connection is back — from the radio again
    if (!manual) {
      // freshly tuned — do not revert to an older read; after the connection returns always take the read
      if (back || Date.now() - lastTune > 700) freq = p.freq_hz / 1e6;
      mode = RIG_MODES[p.mode] || (MODES.includes(p.mode) ? p.mode : mode);
      rigModeRaw = p.mode || "";   // the radio's mode as reported (PKTUSB ≠ USB) — the sideband is switched only for plain USB/LSB
      if (p.power_w != null && Date.now() - lastPowerSet > 2500) power = Math.round(p.power_w);   // freshly set — no reverting
    }
  } else if (p.type === "lost") {
    catConnected = false; catErr = p.error || ""; pwr.on = null; pwr.pending = null;
    if (rigPtt) { rigPtt = false; showTx(); }   // without a connection the transmit state is unknown
    if (!manual) { manual = true; manualForced = true; }          // do not log a stale frequency
  } else if (p.type === "off") { catConnected = false; catOff = true; catErr = ""; manualForced = false; manual = true; }
  else if (p.type === "ptt") { onPtt(p); return; }
  else if (p.type === "power") { onPower(p); return; }
  else if (p.type === "clock") { catClock = p; if (!$("setbg").hidden && setSec === "cat" && $("catclock")) $("catclock").outerHTML = catClockHtml(); return; }
  if (!$("freq").querySelector("input")) showRadio();
  // with settings open only the status line — redrawing the whole section on every read (500 ms) wiped what was being typed
  if (!$("setbg").hidden && setSec === "cat" && $("catstatus")) { const [c, txt] = catStatus(); $("catstatus").style.color = `var(${c})`; $("catstatus").textContent = txt; }
}
function catClockHtml() {
  if (!catClock) return `<div class="note" id="catclock" hidden></div>`;
  const when = new Date(catClock.at).toISOString().slice(0, 16).replace("T", " ");
  const radio = catClock.read ? catClock.read.slice(11, 16) : "";
  const txt = !catClock.ok ? t("settings.cat.clock.err", { when, err: catClock.error || "" })
    : catClock.verified === true ? t("settings.cat.clock.ok", { when, radio }) : catClock.verified === false ? t("settings.cat.clock.diff", { when, radio })
    : t("settings.cat.clock.unchecked", { when });
  return `<div class="note" id="catclock" style="color:var(${catClock.ok && catClock.verified !== false ? "--ok" : "--bad"})">${esc(txt)}</div>`;
}
function catStatus() {
  return [!APP ? "--dim" : catOff ? "--dim" : catConnected ? "--ok" : "--bad", !APP ? t("settings.cat.mock")
    : catOff ? t(catPaused ? "radio.cat.paused" : "radio.cat.off") : catConnected ? t("settings.cat.status.ok", { rig: catRig, f: (freq).toFixed(6), mode }) : t("settings.cat.status.down", { err: catErr || "…" })];
}
// source for the settings window: manual (no CAT), rigctld or a radio over USB
const catSrc = () => !catCfg.enabled ? "manual" : catCfg.source === "usb" ? "usb" : "rigctld";
// Hamlib models (`rigctld -l` in the backend) and serial ports — fetched when the Radio section opens
const catModels = { list: [], error: "", asked: false };
let catPorts = [];
const catModelLabel = id => { if (!id) return ""; const m = catModels.list.find(x => x.id === id); return m ? `${m.mfg} ${m.model} (${m.id})` : String(id); };
const catModelId = v => { const m = String(v || "").match(/\((\d+)\)\s*$/) || String(v || "").match(/^\s*(\d+)\s*$/); return m ? Number(m[1]) : 0; };
async function catLists(force = false) {
  if (!APP) return;
  if (force || !catModels.asked) {
    catModels.asked = true;
    try { catModels.list = await api("cat_models"); catModels.error = ""; }
    catch (e) { catModels.list = []; catModels.error = OS !== "win" && /No such file|not found|os error 2/i.test(String(e)) ? t(CAT_OS_KEYS[OS].nohamlib) : String(e); }
  }
  try { catPorts = await api("cat_ports"); } catch (e) { catPorts = []; }
  // in place, without rebuilding the section — unsaved changes in the fields (e.g. source switched to USB) stay
  if ($("setbg").hidden || !$("catusb")) return;
  $("catmodels").innerHTML = catModels.list.map(m => `<option value="${esc(catModelLabel(m.id))}">`).join("");
  if (/^\d+$/.test($("catmodel").value.trim())) $("catmodel").value = catModelLabel(Number($("catmodel").value.trim()));
  $("catports").innerHTML = catPorts.map(p => `<option value="${esc(p.port)}" label="${esc(p.name || p.port)}">`).join("");
  $("catportsnote").textContent = catPortsNote(); $("catusbnote").textContent = catUsbNote();
}
// radio-over-USB texts depend on the OS (a Linux screenshot showed "COM5", "Windows driver"): ports, permissions,
// where rigctld comes from (Windows — in the installer; Linux / macOS — Hamlib from the system)
const OS = /Windows/i.test(navigator.userAgent) ? "win" : /Mac OS X|Macintosh/i.test(navigator.userAgent) ? "mac" : "linux";
const CAT_OS_KEYS = {
  win: { none: "settings.cat.serial.none", note: "settings.cat.usb.note", ph: "COM5" },
  linux: { none: "settings.cat.serial.none.linux", note: "settings.cat.usb.note.linux", nohamlib: "settings.cat.nohamlib.linux", ph: "/dev/ttyUSB0" },
  mac: { none: "settings.cat.serial.none.mac", note: "settings.cat.usb.note.mac", nohamlib: "settings.cat.nohamlib.mac", ph: "/dev/cu.SLAB_USBtoUART" },
};
const catPortsNote = () => catPorts.length ? t("settings.cat.serial.list", { list: catPorts.map(p => p.name ? `${p.port} — ${p.name}` : p.port).join("; ") }) : t(CAT_OS_KEYS[OS].none);
const catUsbNote = () => t(CAT_OS_KEYS[OS].note, { port: catRigPort || 4532 }) + (catModels.error ? " · " + catModels.error : "");
let catRigPort = 0;   // port of our own rigctld ("state" event → rig_port), for the WSJT-X hint
// catPaused: disconnected for a while from the radio bar menu (another program needs the radio; our own rigctld stops and
// frees the port) — not saved, the next start connects again; "Save" in ⚙ → Radio connects too
let catPaused = false;
function applyCat() {
  localStorage.setItem("log4wave-cat", JSON.stringify(catCfg));
  const on = catCfg.enabled && !catPaused;
  catOff = !on; catErr = ""; catRig = "";
  if (!on) { catConnected = false; manual = true; manualForced = false; }   // as the "off" event from cat.rs — at once
  else { catConnected = false; if (!manual) { manual = true; manualForced = true; } else manualForced = true; }
  if (APP) api("cat_config", { cfg: { ...catCfg, enabled: on } }).catch(e => { catErr = String(e); });
  showRadio();
}
// the same settings again — e.g. after restarting wfweb or reconnecting the radio's cable (cat.rs: Reconnect)
function reconnectCat() {
  catConnected = false; catErr = ""; if (!manual) { manual = true; manualForced = true; }
  api("cat_reconnect").catch(e => { catErr = String(e); showRadio(); });
  showRadio();
}
if (APP) { window.__TAURI__.event.listen("cat", ev => onCat(ev.payload)); setTimeout(applyCat, 0); }

// ---------- USB knob — knob.rs reads the device exclusively; turning it turns the knob
// in the bar (step from the field next to it, like the mouse wheel), a fast turn — a bigger step. Without the logger the knob goes back to input-remapper.
const KNOB_DEFAULT = { enabled: true, path: "/dev/input/by-id/usb-413d_553a-event-if01", remapper: "HID 413d:553a", press: "none", barClick: "none" };
let knobCfg = Object.assign({}, KNOB_DEFAULT, JSON.parse(localStorage.getItem("log4wave-knob") || "{}"));
const knob = { ok: false, off: false, error: "", lastT: -1e9, lastKey: null };
const KNOB_PRESS_CODES = [164, 113];   // KEY_PLAYPAUSE, KEY_MUTE — both modes of the 413d:553a knob
// acceleration: interval between detents (ms) → step multiplier
const knobAccel = dt => dt < 25 ? 10 : dt < 60 ? 4 : dt < 120 ? 2 : 1;
function onKnob(p) {
  if (p.type === "turn") { const dt = p.t - knob.lastT; knob.lastT = p.t; turnKnob(p.n * knobAccel(dt)); return; }
  // press: 164 = KEY_PLAYPAUSE or 113 = KEY_MUTE — after a few fast presses the knob switches mode and then sends
  // "mute" (turning tuned but pressing did nothing — the last key was 113)
  if (p.type === "key") { knob.lastKey = p.code; if (KNOB_PRESS_CODES.includes(p.code)) knobPress(); }
  if (p.type === "status") { Object.assign(knob, { ok: !!p.ok, off: !!p.off, error: p.error || "" }); if (!p.ok && pttOn && knobCfg.press === "ptt") setPtt(false); }
  if ($("knobstatus")) { const [c, txt] = knobStatus(); $("knobstatus").style.color = `var(${c})`; $("knobstatus").textContent = txt; }
}
function knobStatus() {
  if (!APP) return ["--dim", t("settings.knob.mock")];
  const key = knob.lastKey != null ? " " + t("settings.knob.key", { code: knob.lastKey }) : "";
  return knob.off ? ["--dim", t("settings.knob.off")] : knob.ok ? ["--ok", t("settings.knob.ok") + key] : ["--bad", t("settings.knob.down", { err: knob.error || "…" })];
}
function applyKnob() {
  localStorage.setItem("log4wave-knob", JSON.stringify(knobCfg));
  if (APP) api("knob_config", { cfg: knobCfg }).catch(e => { knob.error = String(e); });
}
if (APP) { window.__TAURI__.event.listen("knob", ev => onKnob(ev.payload)); setTimeout(applyKnob, 0); }

// ---------- radio power (the radio can be switched on through wfweb; power button showing the state by colour) ----
// with the radio off wfweb keeps reporting the frequency from memory — state from `\get_powerstat` (CAT thread, every 2 s).
const pwr = { on: null, pending: null, since: 0, unsupported: false };
// radio switched off (wfweb answers \get_powerstat 0) — wfweb still reports the frequency from its memory and accepts changes,
// but the radio does not follow them (5.12: turning while off, after switching on the radio caught up for a while) —
// so no tuning, mode or power changes from the logger, only a hint; frequency dimmed with "radio off"
const radioOff = () => catLive() && pwr.on === false;
let offTipTimer = null;
function offHint(key = "radio.off.tune") {
  let tip = $("offtip");
  if (!tip) { tip = document.createElement("div"); tip.id = "offtip"; tip.setAttribute("role", "status"); document.body.appendChild(tip); }
  tip.textContent = t(key);
  const r = $("freq").getBoundingClientRect(); tip.style.left = r.left + "px"; tip.style.top = (r.bottom + 6) + "px"; tip.hidden = false;
  clearTimeout(offTipTimer); offTipTimer = setTimeout(() => { tip.hidden = true; }, 3500);
}
function showOff() {
  const off = radioOff();
  $("freq").classList.toggle("off", off); $("pwroff").hidden = !off;
  if (!off && $("offtip")) $("offtip").hidden = true;
}
function showPower() {
  showOff();
  const b = $("pwrbtn"), live = APP && catConnected && !pwr.unsupported;
  b.hidden = !live; if (!live) return;
  const pend = pwr.pending !== null && Date.now() - pwr.since < 30000;
  b.className = pend || pwr.on === null ? "pending" : pwr.on ? "on" : "";
  b.title = pend ? t(pwr.pending ? "radio.pwr.turningon" : "radio.pwr.turningoff") : pwr.on === null ? t("radio.pwr.unknown")
    : t(pwr.on ? "radio.pwr.on" : "radio.pwr.off");
}
function onPower(p) {
  if (p.unsupported) pwr.unsupported = true;
  if (p.refused) offHint();   // wfweb refused a change: the radio is off (RPRT -20 — the state from \get_powerstat lagged behind)
  if (p.error) uiDialog({ title: t("radio.pwr.title"), message: String(p.error), cancel: null });
  if ("pending" in p && p.pending !== undefined && p.pending !== null) { pwr.pending = p.pending; pwr.since = Date.now(); }
  else if (p.on !== undefined && p.on !== null) { pwr.on = p.on; if (pwr.pending === p.on) pwr.pending = null; }
  showPower();
}
$("pwrbtn").addEventListener("click", async () => {
  if (pwr.on) {
    if (pttOn) { uiDialog({ title: t("radio.pwr.title"), message: t("radio.pwr.tx"), cancel: null }); return; }
    if (!await uiDialog({ title: t("radio.pwr.title"), message: t("radio.pwr.confirm"), ok: t("radio.pwr.offbtn"), danger: true })) return;
  }
  api("cat_set_powerstat", { on: !pwr.on }).catch(e => uiDialog({ title: t("radio.pwr.title"), message: String(e), cancel: null }));
  $("call").focus();
});
setInterval(() => { if (pwr.pending !== null) showPower(); }, 5000);   // after 30 s without confirmation — the radio's state again

// ---------- transmit — the USB knob sends only a click (pressed and released after
// 8 ms, regardless of holding), hence a toggle: click — transmit, click — receive. Safeguards: time limit in the CAT thread
// (ptt_max_s), Esc, knob disconnect, CAT settings change, closing the logger; state from the radio ("ptt" event), not from the click.
let pttOn = false, pttWait = false;
// the radio transmits according to the CAT read (`t`) — also from the microphone, WSJT-X or wfweb, not only from the logger
let rigPtt = false;
const pttAssigned = () => knobCfg.press === "ptt" || knobCfg.barClick === "ptt";
function showTx() {
  const tx = pttOn || rigPtt;
  $("knobtx").hidden = !pttAssigned() && !tx;
  $("knob").classList.toggle("hastx", !$("knobtx").hidden);
  $("knob").classList.toggle("txon", tx);
  $("knobtx").style.transform = `rotate(${-knobAngle}deg)`;
  $("knob").title = pttOn ? t("radio.ptt.on") : rigPtt ? t("radio.ptt.rig") : pttAssigned() ? t("radio.ptt.title") : t("radio.knob.title");
}
function setPtt(on) {
  // radio off: no transmitting (wfweb would accept "T 1" and the radio could carry it out after switching on); "T 0" always goes
  if (on && radioOff()) { offHint("radio.off.ptt"); return; }
  if (on && !catLive()) { uiDialog({ title: t("radio.ptt.err.title"), message: t("radio.ptt.nocat"), cancel: null }); return; }
  pttWait = true; api("cat_set_ptt", { on }).catch(e => { pttWait = false; uiDialog({ title: t("radio.ptt.err.title"), message: String(e), cancel: null }); });
}
function onPtt(p) {
  pttWait = false; pttOn = !!p.on; showTx();
  if (p.reason === "timeout") uiDialog({ title: t("radio.ptt.stop.title"), message: t("radio.ptt.timeout", { s: catCfg.ptt_max_s }), cancel: null });
  if (p.reason === "lost") uiDialog({ title: t("radio.ptt.err.title"), message: t("radio.ptt.lost"), cancel: null, danger: true });
  if (p.reason === "rig_off") offHint("radio.off.ptt");   // wfweb refused "T 1": the radio is off
}
function knobPress() {
  if (knobCfg.press === "ptt") setPtt(!pttOn);
  else if (knobCfg.press === "step") {
    const s = $("kstep"), i = (s.selectedIndex + 1) % s.options.length; s.selectedIndex = i; s.dispatchEvent(new Event("change"));
  }
}
// Esc ends transmitting before anything else
document.addEventListener("keydown", e => { if (e.key === "Escape" && pttOn) { e.preventDefault(); e.stopImmediatePropagation(); setPtt(false); } }, true);
setTimeout(showTx, 0);
$("catdot").addEventListener("click", () => {
  if (APP) { setSec = "cat"; openSettings(); return; }   // in the app: radio settings; in the mock-up — simulation
  catConnected = !catConnected;
  if (!catConnected) { if (!manual) { manual = true; manualForced = true; } }
  else if (manualForced) { manual = false; manualForced = false; }
  showRadio();
});
$("catmode").addEventListener("click", () => { manual = !manual; manualForced = false; showRadio(); $("call").focus(); });
$("mband").addEventListener("change", () => { const b = $("mband").value; if (bandOf(freq) !== b) freq = BAND_FREQ[b];
  if (["USB", "LSB"].includes(mode)) mode = freq < 10 ? "LSB" : "USB"; showRadio(); });
$("mmode").addEventListener("change", () => { mode = $("mmode").value; showRadio(); });
$("mpwr").addEventListener("change", () => { const v = parseFloat($("mpwr").value); if (v >= 0) power = v; showRadio(); });
// tuning: in CAT mode every change goes to the radio (rigctld "F <Hz>", in the real program rate-limited)
function tune(deltaHz) {
  const hz = Math.max(100000, Math.round(freq * 1e6) + deltaHz);
  setFreqHz(hz);
}
function setFreqHz(hz, keepMode = false) {
  if (radioOff()) { offHint(); showRadio(); return; }
  const oldBand = bandOf(freq);
  freq = hz / 1e6; lastTune = Date.now();
  if (APP && catConnected && !manual) api("cat_set_freq", { hz }).catch(() => {});   // the CAT thread coalesces changes (≤ 10/s)
  if (!keepMode && bandOf(freq) !== oldBand) autoSideband();
  showRadio();
}
// sideband on a band change FROM THE LOGGER: below 10 MHz LSB, above USB, 60 m USB — only when the mode is plain
// USB/LSB (data modes PKTUSB, CW, AM, FM unchanged); retuning on the radio does not go through here — the radio sets the sideband itself
const sidebandFor = f => (bandOf(f) === "60m" || f >= 10) ? "USB" : "LSB";
const catLive = () => APP && catConnected && !manual;
function autoSideband() {
  const cur = catLive() ? rigModeRaw : mode;
  if (!["USB", "LSB"].includes(cur)) return;
  const want = sidebandFor(freq);
  if (want === cur) return;
  mode = want; if (catLive()) { rigModeRaw = want; api("cat_set_mode", { mode: want }).catch(() => {}); }
}
// mode and band from the radio bar with CAT (so they can be changed from the logger)
const RIG_MODE_MENU = () => [["USB", "USB"], ["LSB", "LSB"], ["CW", "CW"], ["CW-R", "CWR"], ["AM", "AM"], ["FM", "FM"], ["RTTY", "RTTY"],
  [t("radio.mode.pktusb"), "PKTUSB"], [t("radio.mode.pktlsb"), "PKTLSB"]];
function radioMenu(anchor, items, cur, pick) {
  $("radiomenu")?.remove();
  const m = document.createElement("div"); m.id = "radiomenu";
  m.innerHTML = items.map(([label, v]) => `<div data-v="${esc(v)}"${v === cur ? ' class="on"' : ""}>${esc(label)}</div>`).join("");
  const r = anchor.getBoundingClientRect(); m.style.left = r.left + "px"; m.style.top = (r.bottom + 3) + "px";
  document.body.appendChild(m);
  const close = () => { m.remove(); document.removeEventListener("mousedown", out, true); document.removeEventListener("keydown", esc_, true); };
  const out = e => { if (!m.contains(e.target)) close(); };
  const esc_ = e => { if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); close(); } };
  m.addEventListener("click", e => { const v = e.target.dataset.v; if (v !== undefined) { close(); pick(v); } });
  setTimeout(() => { document.addEventListener("mousedown", out, true); document.addEventListener("keydown", esc_, true); }, 0);
}
// recent frequencies (radio bar menu): places where the radio stayed at least 10 s, with the radio's mode — a quick way back
// e.g. after jumping to a spot; newest first, saved (they are still useful after a restart)
const QSY_DWELL_MS = 10000, QSY_NEAR_HZ = 500, QSY_MAX = 8;
let qsyRecent = (() => { try { const a = JSON.parse(localStorage.getItem("log4wave-qsy") || "[]"); return Array.isArray(a) ? a.filter(x => x && x.hz > 0) : []; } catch (e) { return []; } })();
let qsyDwell = null;
function qsyTrack(now = Date.now()) {
  if (!catLive()) { qsyDwell = null; return; }
  const hz = Math.round(freq * 1e6);
  if (!qsyDwell || Math.abs(hz - qsyDwell.hz) > QSY_NEAR_HZ) { qsyDwell = { hz, since: now }; return; }
  if (now - qsyDwell.since < QSY_DWELL_MS) return;
  const e = { hz, mode: rigModeRaw || mode };
  const next = [e, ...qsyRecent.filter(x => Math.abs(x.hz - hz) > QSY_NEAR_HZ)].slice(0, QSY_MAX);
  if (JSON.stringify(next) === JSON.stringify(qsyRecent)) return;
  qsyRecent = next; localStorage.setItem("log4wave-qsy", JSON.stringify(qsyRecent));
}
setInterval(qsyTrack, 2000);
// MHz with at least 3 decimals, without trailing zeros: 14.074, 7.1535, 14.100
const fmtMHz = hz => { const [a, b] = (hz / 1e6).toFixed(6).split("."); const d = b.replace(/0+$/, ""); return `${a}.${d.length < 3 ? d.padEnd(3, "0") : d}`; };
const rigModeLabel = v => (RIG_MODE_MENU().find(x => x[1] === v) || [RIG_MODES[v] || v])[0].replace(/\s*\(.*\)$/, "");   // "USB-D (dane, FT8)" → "USB-D"
function qsyGo(e) {
  if (radioOff()) { offHint(); return; }
  if (e.mode && e.mode !== rigModeRaw) { rigModeRaw = e.mode; mode = RIG_MODES[e.mode] || e.mode; api("cat_set_mode", { mode: e.mode }).catch(() => {}); }
  setFreqHz(e.hz, true); $("call").focus();
}
// right-click on the radio bar: connection, frequency, knob step, CAT / manual, settings — only what works right now
function radioBarMenu(x, y) {
  const hz = Math.round(freq * 1e6), items = [];
  if (APP && catCfg.enabled) {
    if (!catPaused) items.push([t("radio.menu.reconnect"), reconnectCat], [t("radio.menu.pause"), () => { catPaused = true; applyCat(); }]);
    else items.push([t("radio.menu.resume"), () => { catPaused = false; applyCat(); }]);
  }
  const pend = pwr.pending !== null && Date.now() - pwr.since < 30000;
  if (!$("pwrbtn").hidden && !pend && pwr.on !== null) items.push([t(pwr.on ? "radio.menu.pwr.off" : "radio.menu.pwr.on"), () => $("pwrbtn").click()]);
  items.push("-", [t("radio.menu.copy", { f: fmtMHz(hz) }), () => copyText(fmtMHz(hz))]);
  if (APP && dxc.connected) {
    const call = $("call").value.trim().toUpperCase(), m = /^PKT/.test(rigModeRaw) && catLive() ? "" : ["USB", "LSB"].includes(mode) ? "SSB" : mode;
    items.push([t("radio.menu.spot", { f: (hz / 1000).toFixed(1) }), () => spotDialog({ freq: hz / 1e6, callsign: call, mode: m })]);
  }
  const recent = catLive() && !radioOff() ? qsyRecent.filter(e => Math.abs(e.hz - hz) > QSY_NEAR_HZ) : [];
  if (recent.length) items.push("-", [t("radio.menu.recent"), null],
    ...recent.map(e => [`   ${fmtMHz(e.hz)} · ${rigModeLabel(e.mode)} · ${bandOf(e.hz / 1e6)}`, () => qsyGo(e)]));
  const ks = $("kstep");
  items.push("-", [t("radio.menu.kstep"), null], ...[...ks.options].map(o => [(o.selected ? "✓ " : "   ") + o.textContent,
    () => { ks.value = o.value; ks.dispatchEvent(new Event("change")); }]));
  items.push("-");
  if (catConnected) items.push([t(manual ? "radio.menu.cat" : "radio.menu.manual"), () => $("catmode").click()]);
  if (APP) items.push([t("radio.menu.settings"), () => { setSec = "cat"; openSettings(); }]);
  ctxMenu(x, y, items.filter((it, i, a) => it !== "-" || (i > 0 && i < a.length - 1 && a[i - 1] !== "-")));
}
$("rmode").addEventListener("click", () => {
  if (!catLive()) return;
  if (radioOff()) { offHint(); return; }
  radioMenu($("rmode"), RIG_MODE_MENU(), rigModeRaw, v => { rigModeRaw = v; mode = RIG_MODES[v] || v; api("cat_set_mode", { mode: v }).catch(() => {}); lastTune = Date.now(); showRadio(); $("call").focus(); });
});
// power from the radio bar (can also change the power on the radio)
function setPower(w) {
  if (!(w >= 0 && w <= 2000)) return;
  power = w; lastPowerSet = Date.now();
  api("cat_set_power", { watts: w }).catch(() => {});
  showRadio(); $("call").focus();
}
$("rpwrw").addEventListener("click", async () => {
  if (!catLive()) return;
  if (radioOff()) { offHint(); return; }
  radioMenu($("rpwrw"), [5, 10, 20, 30, 50, 75, 100].map(w => [`${w} W`, String(w)]).concat([[t("radio.power.other"), "other"]]), String(power), async v => {
    if (v !== "other") { setPower(Number(v)); return; }
    const x = await uiDialog({ title: t("radio.power.title2"), message: t("radio.power.msg"), input: String(power) });
    if (x !== null) setPower(Math.round(Number(String(x).replace(",", ".")) * 10) / 10);
  });
});
// bands from the radio (via CAT): only those the radio can transmit on (ranges from rigctld),
// among those ticked in ⚙ → Bands; a radio without ranges — the ticked ones as before; nothing in common — all of the radio's bands
let catTx = [];
const rigHasBand = b => !catTx.length || catTx.some(([lo, hi]) => lo < b[1] * 1e6 && hi > b[0] * 1e6);
$("rband").addEventListener("click", () => {
  if (!catLive()) return;
  if (radioOff()) { offHint(); return; }
  let bands = BANDS.filter(b => usedBands.has(b[2]) && BAND_FREQ[b[2]] && rigHasBand(b));
  if (!bands.length) bands = BANDS.filter(b => BAND_FREQ[b[2]] && rigHasBand(b));
  const list = bands.map(b => [`${b[2]} · ${BAND_FREQ[b[2]].toFixed(3)} MHz`, b[2]]);
  radioMenu($("rband"), list, bandOf(freq), b => { setFreqHz(Math.round(BAND_FREQ[b] * 1e6)); $("call").focus(); });
});
$("freq").addEventListener("wheel", e => {
  const d = e.target.closest(".d"); if (!d) return;
  e.preventDefault(); tune((e.deltaY < 0 ? 1 : -1) * Number(d.dataset.step));
}, { passive: false });
let knobAngle = 0;
function turnKnob(steps) { if (radioOff()) { offHint(); return; } knobAngle += steps * 15; $("knob").style.transform = `rotate(${knobAngle}deg)`; $("knobtx").style.transform = `rotate(${-knobAngle}deg)`; tune(steps * Number($("kstep").value)); }
$("knob").addEventListener("wheel", e => { e.preventDefault(); turnKnob(e.deltaY < 0 ? 1 : -1); }, { passive: false });
$("knob").addEventListener("pointerdown", e => {
  if (e.button !== 0) return;   // right button — the radio bar menu, never transmitting; middle — nothing
  const r = $("knob").getBoundingClientRect(), cx = r.left + r.width / 2, cy = r.top + r.height / 2;
  let last = Math.atan2(e.clientY - cy, e.clientX - cx), acc = 0, turned = false;
  const x0 = e.clientX, y0 = e.clientY;
  $("knob").setPointerCapture(e.pointerId);
  const move = ev => {
    if (Math.hypot(ev.clientX - x0, ev.clientY - y0) > 3) turned = true;
    const a = Math.atan2(ev.clientY - cy, ev.clientX - cx); let d = a - last; last = a;
    if (d > Math.PI) d -= 2 * Math.PI; if (d < -Math.PI) d += 2 * Math.PI;
    acc += d * 180 / Math.PI; while (Math.abs(acc) >= 15) { const s = Math.sign(acc); turnKnob(s); acc -= 15 * s; }
  };
  const up = () => { $("knob").removeEventListener("pointermove", move); $("knob").removeEventListener("pointerup", up);
    if (!turned && knobCfg.barClick === "ptt") setPtt(!pttOn); };   // click without turning — transmit (when configured so)
  $("knob").addEventListener("pointermove", move); $("knob").addEventListener("pointerup", up);
});
$("freq").addEventListener("click", e => {
  if ($("freq").querySelector("input")) return;
  if (radioOff()) { offHint(); return; }
  const input = document.createElement("input"); input.value = freq.toFixed(4);
  $("freq").replaceChildren(input); input.focus(); input.select();
  const done = () => { const v = parseFloat(input.value.replace(",", "."));
    if (v > 0) { if (APP && catConnected && !manual) { setFreqHz(Math.round(v * 1e6)); return; }
      freq = v; if (["USB", "LSB"].includes(mode)) mode = freq < 10 ? "LSB" : "USB"; }
    showRadio(); };
  input.addEventListener("keydown", e => { if (e.key === "Enter") { done(); $("call").focus(); } if (e.key === "Escape") { showRadio(); $("call").focus(); } });
  input.addEventListener("blur", done);
});

// ---------- QSO time: Live or manual ----------
// ---------- date and time format (settings) — always UTC ----------
const DT_PRESETS = {   // label = translation key
  system: { label: "settings.fmt.system" },
  iso:    { label: "settings.fmt.iso", date: "%Y-%m-%d", time: "%H:%M:%S" },
  pl:     { label: "settings.fmt.pl", date: "%d.%m.%Y", time: "%H:%M:%S" },
  adif:   { label: "settings.fmt.adif", date: "%Y%m%d", time: "%H%M%S" },
  us:     { label: "settings.fmt.us", date: "%m/%d/%Y", time: "%I:%M:%S %p" },
  custom: { label: "settings.fmt.custom" },
  unix:   { label: "settings.fmt.unix", date: "%s", time: "" },
};
let dtCfg = Object.assign({ preset: "system", date: "%Y-%m-%d", time: "%H:%M:%S" }, JSON.parse(localStorage.getItem("log4wave-datetime") || "{}"));
// "from system": pattern from the PREFERRED browser language (navigator.languages[0]), always for UTC.
// The default JavaScript language is Chrome's UI language (from LANG), and the page cannot see LC_TIME — e.g. with
// LANG=en_US, LC_TIME=pl_PL, Chrome languages pl-PL,…: the default would give the US format.
const sysLocale = () => window.SYS_LOCALE || (navigator.languages && navigator.languages[0]) || navigator.language;   // in the app: from LC_TIME
function systemPatterns() {
  const map = { year: "%Y", month: "%m", day: "%d", hour: "%H", minute: "%M", second: "%S", dayPeriod: "%p" };
  const h12 = new Intl.DateTimeFormat(sysLocale(), { hour: "numeric", timeZone: "UTC" }).resolvedOptions().hour12;
  const pat = (opts, twelve) => new Intl.DateTimeFormat(sysLocale(), { timeZone: "UTC", ...opts })
    .formatToParts(new Date(Date.UTC(2026, 10, 19, 16, 4, 5)))
    .map(x => x.type === "literal" ? x.value.replace(/%/g, "%%") : x.type === "hour" && twelve ? "%I" : (map[x.type] || "")).join("");
  return { date: pat({ year: "numeric", month: "2-digit", day: "2-digit" }), time: pat({ hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: h12 }, h12) };
}
// cached pattern: systemPatterns() builds Intl objects — costly in WebKit, and called several times for every
// visible row on every keystroke (measured: ~250 ms per keystroke on the full log)
let patCache = null, patKey = null;
const patterns = () => {
  const key = JSON.stringify(dtCfg) + "|" + sysLocale();
  if (key !== patKey) { patKey = key; patCache = dtCfg.preset === "system" ? systemPatterns() : dtCfg.preset === "custom" ? { date: dtCfg.date, time: dtCfg.time } : DT_PRESETS[dtCfg.preset]; }
  return patCache;
};
const pad = (n, w = 2) => String(n).padStart(w, "0");
function strftime(d, pat) {
  return pat.replace(/%([YymdHIMSpsj%])/g, (_, c) => ({
    Y: d.getUTCFullYear(), y: pad(d.getUTCFullYear() % 100), m: pad(d.getUTCMonth() + 1), d: pad(d.getUTCDate()),
    H: pad(d.getUTCHours()), I: pad((d.getUTCHours() + 11) % 12 + 1), M: pad(d.getUTCMinutes()), S: pad(d.getUTCSeconds()),
    p: d.getUTCHours() < 12 ? "AM" : "PM", s: Math.floor(d.getTime() / 1000),
    j: pad(Math.floor((d - Date.UTC(d.getUTCFullYear(), 0, 1)) / 864e5) + 1, 3), "%": "%" }[c]));
}
function strptime(str, pat) {   // typed text → parts according to the pattern (null = no match)
  const keys = [];
  const rx = pat.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").replace(/%([YymdHIMSpsj%])/g, (_, c) => {
    if (c === "%") return "%"; keys.push(c);
    return { Y: "(\\d{4})", y: "(\\d{2})", m: "(\\d{1,2})", d: "(\\d{1,2})", H: "(\\d{1,2})", I: "(\\d{1,2})",
             M: "(\\d{1,2})", S: "(\\d{1,2})", p: "(AM|PM|am|pm)", s: "(\\d+)", j: "(\\d{1,3})" }[c];
  });
  const m = String(str ?? "").trim().match(new RegExp("^" + rx + "$")); if (!m) return null;
  const o = {}; keys.forEach((k, i) => o[k] = m[i + 1]); return o;
}
function partsToDate(o, base) {   // base: the date to take missing parts from (e.g. the day for a time alone)
  if (o.s !== undefined) return new Date(Number(o.s) * 1000);
  const Y = o.Y !== undefined ? +o.Y : o.y !== undefined ? 2000 + +o.y : base.getUTCFullYear();
  const mo = o.m !== undefined ? +o.m - 1 : base.getUTCMonth(), dd = o.d !== undefined ? +o.d : base.getUTCDate();
  const H = o.H !== undefined ? +o.H : o.I !== undefined ? (+o.I % 12) + (/pm/i.test(o.p || "") ? 12 : 0) : base.getUTCHours();
  const d = new Date(Date.UTC(Y, mo, dd, H, o.M !== undefined ? +o.M : 0, o.S !== undefined ? +o.S : 0));
  return isNaN(d) || d.getUTCDate() !== dd ? null : d;
}
// form fields: with a pattern without time (e.g. Unix) everything goes into the On / Off fields, the Date field is hidden
const fullMode = () => !patterns().time;
const fmtDate = d => fullMode() ? "" : strftime(d, patterns().date);
const fmtTime = d => strftime(d, fullMode() ? patterns().date : patterns().time);
function parseOnOff(dateStr, onStr, offStr) {   // → [start, end] or null; end < start = across midnight
  const P = patterns();
  if (fullMode()) {
    const a = strptime(onStr, P.date), on = a && partsToDate(a, new Date());
    if (!on) return null;
    if (!String(offStr).trim()) return [on, new Date(on)];
    const b = strptime(offStr, P.date), off = b && partsToDate(b, on); return off ? [on, off] : null;
  }
  const dp = strptime(dateStr, P.date), day = dp && partsToDate(dp, new Date(Date.UTC(2000, 0, 1)));
  const tp = strptime(onStr, P.time), on = day && tp && partsToDate(tp, day);
  if (!on) return null;
  if (!String(offStr).trim()) return [on, new Date(on)];
  const tq = strptime(offStr, P.time); let off = tq && partsToDate(tq, day);
  if (!off) return null;
  if (off < on) off = new Date(off.getTime() + 86400000);
  return [on, off];
}
function showDateField() { $("qdatelbl").hidden = $("e_datelbl").hidden = fullMode();
  const ph = fullMode() ? patterns().date : patterns().time;
  for (const id of ["qtime", "qtimeoff", "e_time", "e_timeoff"]) $(id).placeholder = ph;
  for (const id of ["qdate", "e_date"]) $(id).placeholder = patterns().date; }

// Live: start = the moment the callsign field is left (Tab / click elsewhere) with a callsign typed — typos while
// typing do not count; end = the moment of saving. Manual: On / Off fields, empty Off = same as On.
let qsoStart = null;
const fmtDur = ms => { const s = Math.max(0, Math.round(ms / 1000)); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };
function tickTime() {
  if (!$("live").checked) { manualDur(); return; }
  const n = new Date().toISOString();
  const st = qsoStart ? qsoStart.toISOString() : n;
  $("qdate").value = fmtDate(new Date(st)); $("qtime").value = fmtTime(new Date(st)); $("qtimeoff").value = fmtTime(new Date(n));
  $("qdur").value = qsoStart ? fmtDur(Date.now() - qsoStart) : "—";
}
setInterval(tickTime, 1000);
// first leaving of the callsign field (Tab or click elsewhere) — start; Tab with the callsign UNCHANGED — restart (calling took long, the station just
// answered); callsign CORRECTED — the clock keeps running (a correction during the QSO)
let callAtBlur = "";
function restartTimer() {
  qsoStart = new Date(); tickTime();
  $("qtime").classList.remove("flash"); void $("qtime").offsetWidth; $("qtime").classList.add("flash");
}
// restart only with Tab (on purpose) — clicking elsewhere after glancing into the callsign field does not reset the clock
let tabOut = false;
$("call").addEventListener("keydown", e => { tabOut = e.key === "Tab"; });
$("call").addEventListener("blur", () => {
  const c = $("call").value.trim().toUpperCase(); const viaTab = tabOut; tabOut = false;
  if (!c || !$("live").checked) return;
  if (!qsoStart || (viaTab && c === callAtBlur)) restartTimer();
  callAtBlur = c;
});
$("qrestart").addEventListener("click", () => { if ($("live").checked && $("call").value.trim()) restartTimer(); $("call").focus(); });
// double-click on "On" or "Duration" (a double-click on purpose — a single click is easy to make by accident)
for (const id of ["qtime", "qdur"]) $(id).addEventListener("dblclick", () => {
  if ($("live").checked && $("call").value.trim()) restartTimer(); $("call").focus();
});
$("live").addEventListener("change", () => {
  const live = $("live").checked;
  for (const id of ["qdate", "qtime", "qtimeoff"]) { $(id).readOnly = live; $(id).tabIndex = live ? -1 : 0; $(id).classList.toggle("ro", live); }
  $("timebox").classList.toggle("manualtime", !live);
  if (live) tickTime(); else { $("qtimeoff").value = ""; manualDur(); $("qtime").focus(); }
});
function manualTimes() {   // [start, end] from the manual fields (per the format from settings) or null
  const r = parseOnOff($("qdate").value, $("qtime").value, $("qtimeoff").value);
  const bad = !r && !$("live").checked;
  for (const id of ["qdate", "qtime", "qtimeoff"]) $(id).classList.toggle("badval", bad);
  return r;
}
function manualDur() { if ($("live").checked || !$("qtime").value) return; const r = manualTimes(); $("qdur").value = r ? fmtDur(r[1] - r[0]) : "?"; }
for (const id of ["qdate", "qtime", "qtimeoff"]) $(id).addEventListener("input", manualDur);
function qsoTimes() {      // [start, end] as ISO
  if (!$("live").checked) { const r = manualTimes(); return r ? r.map(d => d.toISOString()) : null; }
  const off = new Date(); return [(qsoStart || off).toISOString(), off.toISOString()];
}

// ---------- profile, location, extra callsigns ----------
const locOf = (call, id) => LOCATIONS[call].find(l => l.id === id);
// "bez lokatora" and "Aktywacja …" are names given by the program on the database side (db.rs) — data, not UI text
const locLabel = l => (l.name === l.grid || l.name === "bez lokatora" || l.name.startsWith("Aktywacja") ? "" : l.name + " · ") + (l.grid || t("loc.nogrid")) + (l.refs.length ? " · " + l.refs.map(r => r.join(" ")).join(", ") : "");
function matchLocation(call) {   // choosing a location for an extra callsign
  const main = locOf(profile, locationId), list = LOCATIONS[call];
  const key = l => l.refs.map(r => r.join(":")).sort().join("|");
  return (list.find(l => l.grid === main.grid && key(l) === key(main)) || list.find(l => l.grid === main.grid) || list.find(l => l.active)).id;
}
function showProfiles() {
  if (["operator", "profile", "location"].includes($("selpop")?.dataset.for)) closeSelPop();   // the list would show stale entries
  $("opbox").hidden = OPERATORS.length < 2;   // one operator — nothing to choose
  $("operator").innerHTML = OPERATORS.map(o => `<option${o === operator ? " selected" : ""}>${esc(o)}</option>`).join("");
  for (const id of ["profile", "location", "extrabtn"]) $(id).disabled = !profile;
  $("profile").classList.toggle("noprof", !profile);
  $("profile").title = profile ? "" : t("profile.none.title");
  if (!profile) {
    $("profile").innerHTML = `<option>${esc(t("profile.none"))}</option>`;
    $("location").innerHTML = `<option>—</option>`;
    $("extramenu").innerHTML = ""; $("extrabtn").textContent = "+"; $("extrabtn").classList.remove("on");
    $("extrabtn").title = t("profile.none.title");
    return;
  }
  const wl = p => operator && callCell(p, operator) === "token" ? " ⇅" : "";
  $("profile").innerHTML = opProfiles().map(p => `<option value="${esc(p)}"${p === profile ? " selected" : ""}>${esc(p + wl(p))}</option>`).join("");
  // tooltip on the "Callsign" label, not on the field — in WebKitGTK it covered the open list
  $("proflabel").title = t(operator ? "profile.title.op" : "profile.title", { op: operator || "" });
  $("location").innerHTML = LOCATIONS[profile].map(l => `<option value="${l.id}"${l.id === locationId ? " selected" : ""}>${esc(locLabel(l))}${l.active ? " ★" : ""}</option>`).join("") +
    `<option value="new">${esc(t("loc.new"))}</option><option value="edit">${esc(t("loc.edit"))}</option>`;
  $("extramenu").innerHTML = `<div class="meta" style="margin-bottom:4px">${esc(t("extra.head"))}</div>` +
    opProfiles().filter(p => p !== profile).map((p, i) => {
      const on = extras.has(p), loc = on ? extras.get(p) : matchLocation(p);
      return `<div class="row"><input type="checkbox" data-p="${p}"${on ? " checked" : ""}><span>${esc(p + wl(p))}</span>` +
        `<select data-loc="${p}"${on ? "" : " disabled"}>${LOCATIONS[p].map(l => `<option value="${l.id}"${l.id === loc ? " selected" : ""}>${esc(locLabel(l))}</option>`).join("")}</select>` +
        `<kbd>Ctrl+${i + 1}</kbd></div>`;
    }).join("");
  $("extrabtn").textContent = extras.size ? String(extras.size) : "+";
  $("extrabtn").classList.toggle("on", extras.size > 0);
  // button hint: to which callsigns and which locations the QSO will go
  $("extrabtn").title = extras.size
    ? t("extra.title.on", { list: [...extras].map(([c, id]) => `${c} (${locOf(c, id).name})`).join(", ") })
    : t("extra.title.off");
}
// ---- new location ----
// Stored in the database right away; the station in Wavelog is created by the upload (sync.rs: create_pending_stations) — an account with station:write,
// without network on the next one; a refusal (club token below officer) is shown once in a dialog, then in the "Wavelog" column in settings.
const LOC_ERR = { call: "loc.err.call", grid: "loc.err.grid", sig: "loc.err.sig", dup: "loc.err.dup", name: "loc.err.name", used: "loc.err.used" };
const locJustAdded = new Set();
const hasScope = (a, sc) => (a.scopes || "").split(/[\s,]+/).includes(sc);
function locDefaultAccount(call, accs) {   // the account that holds the callsign's other locations (SQ8BWM/P — like SQ8BWM)
  const base = call.split("/").reduce((a, b) => (b.length > a.length ? b : a), "");
  for (const c of [call, base]) {
    const ids = (LOCATIONS[c] || []).map(l => l.account_id).filter(id => id != null && accs.some(a => a.id === id));
    if (ids.length) return ids.sort((a, b) => ids.filter(x => x === b).length - ids.filter(x => x === a).length)[0];
  }
  return null;
}
// edit = { call, loc } — editing an existing one: name, QTH, ★; locator and references unchanged (another place = a new
// location + "Move to location…"); name and QTH go to Wavelog, ★ stays in the logger only
async function newLocationDialog(edit = null) {
  let accs = [];
  if (APP) { try { accs = await api("list_accounts"); } catch (e) { accs = []; } }
  const lab = (text, html) => `<label>${esc(text)} ${html}</label>`;
  const inp = (id, ph = "") => `<input id="${id}" spellcheck="false"${ph ? ` placeholder="${esc(ph)}"` : ""}>`;
  const bg = document.createElement("div");
  bg.id = "locdlg"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
  bg.innerHTML = `<div class="box" style="width:600px;display:grid;gap:4px">
    <h3 style="margin:0 0 4px">${esc(t(edit ? "loc.edit.title" : "loc.new.title"))}</h3>
    <div class="row2">${lab(t("loc.f.call"), inp("lc-call"))}${lab(t("loc.f.name"), inp("lc-name", t("loc.f.name.ph")))}</div>
    <div class="row2">${lab(t("field.grid"), inp("lc-grid", "KO11BB"))}${lab(t("field.qth"), inp("lc-qth"))}</div>
    <div class="row3">${lab("POTA", inp("lc-pota", "PL-0371"))}${lab("WWFF", inp("lc-wwff", "SPFF-0049"))}${lab("SOTA", inp("lc-sota", "SP/BZ-001"))}</div>
    <div class="row2">${lab("SIG", inp("lc-sig", "LLOTA"))}${lab("SIG_INFO", inp("lc-siginfo", "PL-0137"))}</div>
    ${lab(t("loc.f.account"), `<select id="lc-acc"><option value="">${esc(t("loc.f.account.none"))}</option>${accs.map(a => `<option value="${a.id}">${esc(a.name)}</option>`).join("")}</select>`)}
    <label class="inl"><input type="checkbox" id="lc-active"> ${esc(t("loc.f.active"))}</label>
    <div class="note" id="lc-info"></div>
    <div class="err" id="lc-err" hidden></div>
    <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:6px">
      ${edit && !edit.loc.qsos ? `<button id="lc-del" style="border-color:var(--bad);color:var(--bad);margin-right:auto">${esc(t("loc.del"))}</button>` : ""}
      <button id="lc-cancel">${esc(t("dialog.cancel"))}</button><button id="lc-ok" style="border-color:var(--accent)">${esc(t("loc.f.save"))}</button>
    </div></div>`;
  const prev = document.activeElement;
  document.body.appendChild(bg);
  const v = id => $(id).value.trim();
  $("lc-call").value = edit ? edit.call : profile || "";
  let accTouched = false;
  if (edit) {
    const L = edit.loc, ref = p => (L.refs.find(r => r[0] === p) || [])[1] || "", other = L.refs.find(r => !["POTA", "WWFF", "SOTA"].includes(r[0])) || ["", ""];
    for (const [id, val] of [["lc-name", L.name], ["lc-grid", L.grid], ["lc-qth", L.qth || ""], ["lc-pota", ref("POTA")], ["lc-wwff", ref("WWFF")],
                             ["lc-sota", ref("SOTA")], ["lc-sig", other[0]], ["lc-siginfo", other[1]]]) $(id).value = val;
    $("lc-acc").value = String(L.account_id ?? "");
    for (const id of ["lc-call", "lc-grid", "lc-pota", "lc-wwff", "lc-sota", "lc-sig", "lc-siginfo", "lc-acc"]) $(id).disabled = true;
    $("lc-active").checked = $("lc-active").disabled = !!L.active;
  }
  const info = () => {
    if (edit) {
      const L = edit.loc;
      $("lc-info").textContent = [t("loc.edit.fixed"), L.station_id ? t("loc.edit.wl", { id: L.station_id }) : t("loc.edit.nowl")].join("\n");
      return;
    }
    const call = v("lc-call").toUpperCase();
    if (!accTouched) $("lc-acc").value = String(locDefaultAccount(call, accs) ?? "");
    const a = accs.find(x => String(x.id) === $("lc-acc").value);
    const e = call && typeof ctyEnt === "function" && cty ? ctyEnt(call) : null;
    const first = call && !(LOCATIONS[call] || []).length;
    $("lc-active").checked = first || $("lc-active").checked; $("lc-active").disabled = !!first;
    $("lc-info").textContent = [
      e ? t("loc.f.country", { name: e[1], dxcc: e[2], cq: e[4], itu: e[5] }) : call ? t("loc.f.country.unknown") : "",
      !a ? t("loc.f.wl.none") : !hasScope(a, "station:write") ? t("loc.f.wl.noscope", { acc: a.name }) :
        a.operator ? t("loc.f.wl.club", { acc: a.name }) : t("loc.f.wl.create", { acc: a.name }),
    ].filter(Boolean).join("\n");
  };
  info();
  $("lc-call").addEventListener("input", info);
  $("lc-acc").addEventListener("change", () => { accTouched = true; info(); });
  const close = () => { bg.remove(); if (prev && prev.focus) prev.focus(); };
  const fail = msg => { $("lc-err").textContent = msg; $("lc-err").hidden = false; };
  const saveEdit = async () => {
    const L = edit.loc, name = v("lc-name"), qth = v("lc-qth"), active = $("lc-active").checked;
    let patch = false;
    if (APP) {
      try { patch = await api("update_location", { id: L.id, name, qth, active }); }
      catch (x) { const m = /loc\.err\.(\w+)\|(.*)$/.exec(String(x)); fail(m && LOC_ERR[m[1]] ? t(LOC_ERR[m[1]], { arg: m[2] }) : String(x)); return; }
    } else {
      if (!name) { fail(t("loc.err.name")); return; }
      if (active) for (const l of LOCATIONS[edit.call]) l.active = false;
      Object.assign(L, { name, qth, active: active || L.active });
    }
    close();
    await refreshLocations();
    showProfiles(); showInfo();
    if (patch) { locJustAdded.add(L.id); schedulePush(0); }
  };
  const save = async () => {
    if (edit) return saveEdit();
    const call = v("lc-call").toUpperCase(), acc = $("lc-acc").value ? Number($("lc-acc").value) : null;
    const e = call && cty ? ctyEnt(call) : null;
    const loc = { callsign: call, name: v("lc-name"), grid: v("lc-grid").toUpperCase(), qth: v("lc-qth"), pota: v("lc-pota"), wwff: v("lc-wwff"),
      sota: v("lc-sota"), sig: v("lc-sig"), sig_info: v("lc-siginfo"), active: $("lc-active").checked, account_id: acc,
      dxcc: e ? e[2] : null, cq: e ? e[4] : null, itu: e ? e[5] : null };
    let res;
    if (APP) {
      try { res = await api("add_location", { loc }); }
      catch (x) {
        const m = /loc\.err\.(\w+)\|(.*)$/.exec(String(x));
        fail(m && LOC_ERR[m[1]] ? t(LOC_ERR[m[1]], { arg: m[2] }) : String(x)); return;
      }
    } else {   // mock-up: only in page memory
      if (!/^[A-Z0-9/]*\d[A-Z0-9/]*$/.test(call)) { fail(t("loc.err.call", { arg: call })); return; }
      const id = Math.max(0, ...Object.values(LOCATIONS).flat().map(l => l.id)) + 1;
      const refs = [["POTA", loc.pota], ["WWFF", loc.wwff], ["SOTA", loc.sota], [loc.sig, loc.sig_info]].filter(r => r[0] && r[1]).map(r => [r[0].toUpperCase(), r[1].toUpperCase()]);
      if (loc.active) for (const l of LOCATIONS[call] || []) l.active = false;
      (LOCATIONS[call] ??= []).push({ id, name: loc.name || loc.grid, grid: loc.grid, qth: loc.qth, active: loc.active || !LOCATIONS[call].length, refs, qsos: 0,
        account_id: null, station_id: null, pending: false, note: "" });
      if (!PROFILES.includes(call)) PROFILES.push(call);
      res = { id, pending: false };
    }
    close();
    await refreshLocations();
    if (operator && !["token", "foreign"].includes(callCell(call, operator))) setAssign(call, operator, true);
    profile = call; locationId = res.id; extras.delete(call);
    for (const p of extras.keys()) extras.set(p, matchLocation(p));
    showProfiles(); showInfo(); $("call").focus();
    if (res.pending) { locJustAdded.add(res.id); schedulePush(0); }
  };
  $("lc-ok").addEventListener("click", save);
  // delete — only a location without QSOs (button shown only then); the station in Wavelog is left alone
  $("lc-del")?.addEventListener("click", async () => {
    const L = edit.loc;
    const go = await uiDialog({ title: t("loc.del.title"), ok: t("loc.del.ok"), danger: true,
      message: t("loc.del.msg", { name: L.name }) + (L.station_id ? "\n\n" + t("loc.del.wl", { id: L.station_id }) : "") });
    if (!go) return;
    if (APP) {
      try { await api("delete_location", { id: L.id }); }
      catch (x) { const m = /loc\.err\.(\w+)\|(.*)$/.exec(String(x)); fail(m && LOC_ERR[m[1]] ? t(LOC_ERR[m[1]], { arg: m[2] }) : String(x)); return; }
    } else {
      const list = LOCATIONS[edit.call]; list.splice(list.indexOf(L), 1);
      if (L.active && list.length) list[0].active = true;
      if (!list.length) { delete LOCATIONS[edit.call]; PROFILES.splice(PROFILES.indexOf(edit.call), 1); }
    }
    close();
    await refreshLocations();
    showProfiles(); showInfo();
  });
  $("lc-cancel").addEventListener("click", close);
  bg.addEventListener("click", e => e.stopPropagation());
  bg.addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.key === "Escape") { e.preventDefault(); close(); }
    if (e.key === "Enter" && e.target.tagName !== "BUTTON") { e.preventDefault(); save(); }
  });
  (profile || edit ? $("lc-name") : $("lc-call")).focus();
}
// ---- QSO location (it was not visible anywhere which location a QSO belongs to) ----
// as in sync (sync.rs find_location): callsign + 6 locator characters + references; MY_SIG repeating POTA/WWFF/SOTA
// is a duplicate. A new QSO before it is read back from the database — by location_id.
function locKey(call, grid, p, w, so, sig, info) {
  const u = x => String(x || "").trim().toUpperCase();
  [p, w, so, sig, info] = [p, w, so, sig, info].map(u);
  if ((sig === "POTA" && info === p) || (sig === "WWFF" && info === w) || (sig === "SOTA" && info === so)) sig = info = "";
  return [u(call), u(grid).slice(0, 6), p, w, so, sig, info].join("|");
}
let locIndex = { src: null, map: new Map() };
function qsoLoc(q) {
  if (q._locSrc === LOCATIONS) return q._loc;
  if (locIndex.src !== LOCATIONS) {
    const m = new Map();
    for (const [c, list] of Object.entries(LOCATIONS)) for (const l of list) {
      const r = p => (l.refs.find(x => x[0] === p) || [])[1] || "", o = l.refs.find(x => !["POTA", "WWFF", "SOTA"].includes(x[0])) || ["", ""];
      const k = locKey(c, l.grid, r("POTA"), r("WWFF"), r("SOTA"), o[0], o[1]);
      if (!m.has(k)) m.set(k, l);
    }
    locIndex = { src: LOCATIONS, map: m };
  }
  const byId = q.location_id != null ? (LOCATIONS[q.st] || []).find(l => l.id === q.location_id) : null;
  q._loc = byId || (q.my_grid === undefined ? null : locIndex.map.get(locKey(q.st, q.my_grid, q.my_pota, q.my_wwff, q.my_sota, q.my_sig, q.my_sig_info)) || null);
  q._locSrc = LOCATIONS;
  return q._loc;
}
const locFull = l => [l.name, l.grid, ...l.refs.map(r => r.join(" "))].filter(Boolean).join(" · ");
// text for the column and search: the location or (without a matching one) just the QSO's locator and references
function qsoLocText(q) {
  const l = qsoLoc(q); if (l) return locLabel(l);
  return [q.my_grid, q.my_pota && "POTA " + q.my_pota, q.my_wwff && "WWFF " + q.my_wwff, q.my_sota && "SOTA " + q.my_sota,
    q.my_sig && `${q.my_sig} ${q.my_sig_info || ""}`.trim()].filter(Boolean).join(" · ");
}
const editLocation = (call, id) => { const loc = (LOCATIONS[call] || []).find(l => l.id === id); if (loc) newLocationDialog({ call, loc }); };
// after an upload: stations created or refused — locations from the database; for a freshly added location a note once in a dialog
async function locationsAfterPush() {
  await refreshLocations();
  for (const id of [...locJustAdded]) {
    const l = Object.values(LOCATIONS).flat().find(x => x.id === id);
    if (!l || l.pending || l.patch) continue;   // still waiting (no network) — stays on the list
    locJustAdded.delete(id);
    if (l.note) uiDialog({ title: t("loc.wl.note.title"), message: t(l.station_id ? "loc.wl.note.linked" : "loc.wl.note.refused", { name: l.name, note: l.note }), cancel: null });
  }
}
const locWlState = l => l.station_id ? t("loc.wl.st", { id: l.station_id }) + (l.note ? " ⚠" : "") : l.pending ? t("loc.wl.pending")
  : l.account_id == null ? t("loc.wl.local") : t("loc.wl.nostation");
// Wavelog accounts linked to the location (location_account; previously only the main account was visible): one club station
// may be seen through several tokens (SN0LPU — two operators' tokens). Main one first.
const locWlAccounts = l => {
  const ids = [...new Set([l.account_id, ...(l.accounts || [])].filter(id => id != null))];
  return ids.map(id => (ACCS.find(a => a.id === id) || {}).name).filter(Boolean);
};
function toggleExtra(p) { extras.has(p) ? extras.delete(p) : extras.set(p, matchLocation(p)); showProfiles(); }
// ---- drop-down lists on the bar (menu tall enough to avoid scrolling) ----
// WebKitGTK opens a <select> as a GTK list: height outside CSS (scrolls with a few items), system colours. So the window opens it:
// the <select> stays (value, "change" event, keyboard without opening), a click opens our own list at the full height needed
// (down to the window edge, upwards — when there is too little room below).
function closeSelPop() { $("selpop")?.remove(); }
function openSelPop(sel) {
  closeSelPop();
  const opts = [...sel.options];
  if (!opts.length) return;
  const m = document.createElement("div"); m.id = "selpop"; m.dataset.for = sel.id;
  m.innerHTML = opts.map((o, i) => `<div class="opt${o.selected ? " on hl" : ""}${o.disabled ? " dis" : ""}" data-i="${i}">${esc(o.textContent)}</div>`).join("");
  document.body.appendChild(m);
  const r = sel.getBoundingClientRect(), h = m.scrollHeight, below = innerHeight - r.bottom - 8, above = r.top - 8;
  const up = h > below && above > below;
  m.style.minWidth = r.width + "px";
  m.style.maxHeight = (up ? above : below) + "px";
  m.style.left = Math.max(4, Math.min(r.left, innerWidth - m.offsetWidth - 4)) + "px";
  m.style.top = (up ? Math.max(8, r.top - 2 - Math.min(h, above)) : r.bottom + 2) + "px";
  m.querySelector(".on")?.scrollIntoView({ block: "nearest" });
  const pick = i => { closeSelPop(); if (opts[i].disabled) return; if (sel.selectedIndex !== i) { sel.selectedIndex = i; sel.dispatchEvent(new Event("change", { bubbles: true })); } else sel.focus(); };
  m.addEventListener("mousedown", e => e.preventDefault());   // focus stays on the list
  m.addEventListener("click", e => { const o = e.target.closest(".opt"); if (o) pick(Number(o.dataset.i)); });
  m.addEventListener("mousemove", e => { const o = e.target.closest(".opt"); if (o) { m.querySelector(".hl")?.classList.remove("hl"); o.classList.add("hl"); } });
  m.keys = e => {   // arrows, Enter, Esc — while the list is open
    const cur = m.querySelector(".hl"), all = [...m.querySelectorAll(".opt:not(.dis)")], k = all.indexOf(cur);
    if (e.key === "Escape") { closeSelPop(); sel.focus(); }
    else if (e.key === "Enter") { if (cur) pick(Number(cur.dataset.i)); }
    else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      const n = all[Math.max(0, Math.min(all.length - 1, k + (e.key === "ArrowDown" ? 1 : -1)))];
      cur?.classList.remove("hl"); n.classList.add("hl"); n.scrollIntoView({ block: "nearest" });
    } else return;
    e.preventDefault(); e.stopImmediatePropagation();
  };
}
document.addEventListener("keydown", e => { const m = $("selpop"); if (m) m.keys(e); }, true);
document.addEventListener("mousedown", e => {   // a click elsewhere closes; a click on the same field — closed by its own handler below
  const m = $("selpop"); if (m && !e.target.closest("#selpop") && e.target.id !== m.dataset.for) closeSelPop();
}, true);
window.addEventListener("resize", closeSelPop);
// scrolling closes the list only when it moves its field (the page or an ancestor of the field) — not when something next to it scrolls
// (lists used to close after a few seconds — refreshing the spot list sets its scroll position)
document.addEventListener("scroll", e => {
  const m = $("selpop"); if (!m || e.target.closest?.("#selpop")) return;
  const sel = $(m.dataset.for || "");
  if (!sel || e.target === document || e.target === document.documentElement || e.target.contains?.(sel)) closeSelPop();
}, true);
// also band and mode in the radio bar's manual mode (all lists look the same), knob step, the QSO edit dialog, bulk edit
// and the move dialog (the window list has z-layer 62 — above dialogs, below menus; Esc closes the list itself first)
function winList(el) {
  const id = el.id;
  el.addEventListener("mousedown", e => {
    if (e.button !== 0 || e.currentTarget.disabled) return;
    e.preventDefault(); e.stopPropagation();
    const open = $("selpop")?.dataset.for === id;
    closeSelPop();
    if (!open) { e.currentTarget.focus(); openSelPop(e.currentTarget); $("selpop") && ($("selpop").dataset.for = id); }
  });
  // from the keyboard: space, Alt+↓, F4 — the same list instead of the native one
  el.addEventListener("keydown", e => {
    if ($("selpop") || !(e.key === " " || e.key === "F4" || (e.altKey && e.key === "ArrowDown"))) return;
    e.preventDefault(); openSelPop(e.currentTarget); $("selpop") && ($("selpop").dataset.for = id);
  });
}
for (const id of ["operator", "profile", "location", "mband", "mmode", "kstep", "e_band", "e_mode", "e_submode", "e_st", "e_loc", "e_op", "b_field"]) winList($(id));
$("profile").addEventListener("change", e => {
  profile = e.target.value; extras.delete(profile); locationId = LOCATIONS[profile].find(l => l.active).id;
  for (const p of extras.keys()) extras.set(p, matchLocation(p)); showProfiles(); $("call").focus();
});
// callsign not available to the new operator (someone else's personal call) — the first available one; extra callsigns too
function fitProfile() {
  if (profile && !profileAllowed(profile)) {
    profile = opProfiles()[0] ?? null;
    locationId = profile ? LOCATIONS[profile].find(l => l.active).id : null;
  }
  for (const p of [...extras.keys()]) if (!profileAllowed(p) || p === profile) extras.delete(p);
}
$("operator").addEventListener("change", e => {
  operator = e.target.value; localStorage.setItem("log4wave-operator", operator);
  fitProfile(); showProfiles(); $("call").focus();
});
// Settings → Callsigns and locations: who logs on which callsign (rows — callsigns, columns — operators)
function opAssignHtml() {
  if (!OPERATORS.length || !PROFILES.length) return "";
  const cell = (p, op) => {
    const c = callCell(p, op);
    return c === "token" ? `<td class="c" title="${esc(t("settings.opas.token"))}">⇅</td>`
      : c === "foreign" ? `<td class="c meta" title="${esc(t("settings.opas.foreign"))}">—</td>`
      : `<td class="c"><input type="checkbox" data-assign="${esc(p + "|" + op)}"${c === "on" ? " checked" : ""}></td>`;
  };
  return `<h4 style="margin-top:14px">${esc(t("settings.opas.head"))}</h4><div class="note">${esc(t("settings.opas.note"))}</div>
    <table class="st opas"><tr><th>${esc(t("settings.prof.call"))}</th>${OPERATORS.map(o => `<th class="c">${esc(o)}</th>`).join("")}</tr>` +
    PROFILES.map(p => `<tr><td><b>${esc(p)}</b></td>${OPERATORS.map(o => cell(p, o)).join("")}</tr>`).join("") + `</table>
    <label style="flex-direction:row;gap:6px;color:var(--text);margin-top:6px"><input type="checkbox" id="allcalls" style="width:auto"${showAllCalls ? " checked" : ""}> ${esc(t("settings.opas.all"))}</label>`;
}
// accounts changed (added, removed, operator, sync) — rebuild the operators on the bar
async function refreshOperators() {
  if (!APP) return;
  try { ACCS = await api("list_accounts"); } catch (e) { return; }
  OPERATORS = operatorsList();
  if (!OPERATORS.includes(operator)) operator = OPERATORS[0] ?? null;
  seedAssign();
  fitProfile(); showProfiles();
}
$("location").addEventListener("change", e => {
  if (e.target.value === "new") { showProfiles(); newLocationDialog(); return; }
  if (e.target.value === "edit") { showProfiles(); editLocation(profile, locationId); return; }
  locationId = Number(e.target.value); for (const p of extras.keys()) extras.set(p, matchLocation(p)); showProfiles(); $("call").focus();
});
$("extrabtn").addEventListener("click", () => $("extramenu").classList.toggle("open"));
$("extramenu").addEventListener("change", e => {
  if (e.target.dataset.p) toggleExtra(e.target.dataset.p);
  else if (e.target.dataset.loc) { extras.set(e.target.dataset.loc, Number(e.target.value)); showProfiles(); }
  $("extramenu").classList.add("open");
});

// ---------- search: field choice with an All option ----------
function showFieldMenu() {
  const all = fields.size === Object.keys(FIELDS).length;
  $("fieldmenu").innerHTML = `<label><input type="checkbox" data-f="__all"${all ? " checked" : ""}> <b>${esc(t("search.all"))}</b></label>` +
    Object.entries(FIELDS).map(([k, v]) => `<label><input type="checkbox" data-f="${k}"${fields.has(k) ? " checked" : ""}> ${esc(t(v))}</label>`).join("");
  const def = fields.size === FIELDS_DEFAULT.length && FIELDS_DEFAULT.every(f => fields.has(f));
  $("fieldbtn").textContent = all || def ? t("search.fields") : t("search.fields.n", { n: fields.size });
  $("fieldbtn").title = t("search.fields.title", { list: all ? t("search.all") : [...fields].map(f => t(FIELDS[f])).join(", ") || "—" });
}
$("fieldbtn").addEventListener("click", () => $("fieldmenu").classList.toggle("open"));
// ✕ next to "Fields" — both log filters at once: the search is cleared, the callsign stays in the form, only the log stops being
// filtered by it (until the callsign changes, a save or a form clear); the cursor returns to the callsign
$("clrfilter").addEventListener("click", () => {
  $("search").value = "";
  callFilterOff = $("call").value.trim().toUpperCase();
  render(); $("call").focus();
});
$("fieldmenu").addEventListener("change", e => {
  const f = e.target.dataset.f;
  if (f === "__all") fields = e.target.checked ? new Set(Object.keys(FIELDS)) : new Set();
  else e.target.checked ? fields.add(f) : fields.delete(f);
  localStorage.setItem("log4wave-search-fields", JSON.stringify([...fields]));
  showFieldMenu(); render();
});
// composedPath: the path at click time — works even when the menu was rebuilt and the clicked element is gone
const clickedIn = (e, id) => e.composedPath().includes($(id));
document.addEventListener("click", e => {
  if (!clickedIn(e, "fieldsel")) $("fieldmenu").classList.remove("open");
  if (!clickedIn(e, "extrasel")) $("extramenu").classList.remove("open");
});
$("search").addEventListener("input", render);

// ---------- log + resizable columns ----------
const COLS = [   // [field, header translation key, default width]
  ["date", "field.date", 92], ["time", "field.time", 52], ["call", "field.call", 110], ["band", "field.band", 58], ["mode", "field.mode", 82],
  ["mhz", "field.mhz", 70], ["rst", "field.rst", 66], ["st", "field.st", 82], ["loc", "field.loc", 150], ["name", "field.name", 170], ["qth", "field.qth", 170],
  ["grid", "field.grid", 70], ["refs", "field.refs", 190], ["comment", "field.comment", 160], ["wl", "field.wl", 66],
];
// column order and visibility (user settings); callsign always visible; new columns go to their default position
const COL_KEYS = COLS.map(c => c[0]);
let colLayout = JSON.parse(localStorage.getItem("log4wave-columns-layout") || "{}"), VCOLS = COLS;
function colOrder() {
  const o = (colLayout.order || []).filter(k => COL_KEYS.includes(k));
  COL_KEYS.forEach((k, i) => { if (!o.includes(k)) o.splice(Math.min(i, o.length), 0, k); });
  return o;
}
function applyCols() {
  const hid = new Set(colLayout.hidden || []); hid.delete("call");
  VCOLS = colOrder().filter(k => !hid.has(k)).map(k => COLS.find(c => c[0] === k));
}
applyCols();
const tableWidth = () => VCOLS.reduce((s, c) => s + widths[c[0]], 0) + "px";
// widths: defaults (date and time computed from the format in settings) + set by hand by dragging (take precedence)
let customW = JSON.parse(localStorage.getItem("log4wave-columns") || "{}");
// text width in the log cell font — measured with a page element (same layout as the table), not a canvas:
// in WebKit with view zoom the text in the table came out wider than the canvas measurement and the date got cut off
function textWidth(t) {
  const s = textWidth.s || (textWidth.s = Object.assign(document.createElement("span"), { style: "position:absolute;visibility:hidden;white-space:nowrap;font-size:13px;left:-9999px;top:0" }));
  if (!s.isConnected) document.body.appendChild(s);
  s.textContent = t; return Math.ceil(s.getBoundingClientRect().width);
}
function defaultWidths() {
  const w = Object.fromEntries(COLS.map(c => [c[0], c[2]])), d = new Date(Date.UTC(2026, 10, 28, 23, 58, 58));
  w.date = Math.max(70, textWidth(fullMode() ? fmtTime(d) : fmtDate(d)) + 22);
  w.time = fullMode() ? 40 : Math.max(46, textWidth(fmtTime(d)) + 22);
  return w;
}
let widths = { ...defaultWidths(), ...customW };
function showHead() {
  $("head").innerHTML = VCOLS.map(([k, label]) =>
    `<th data-k="${k}" style="width:${widths[k]}px" title="${esc((k === "wl" ? t("log.wl.title") + "\n" : "") + t("cols.head.title"))}">${esc(t(label))}<span class="grip" data-k="${k}"></span></th>`).join("");
  $("logtable").style.width = tableWidth();
  $("logtable").classList.add("fixed");
}
$("head").addEventListener("mousedown", e => {
  const k = e.target.dataset.k; if (!e.target.classList.contains("grip")) return;
  e.preventDefault(); const x0 = e.clientX, w0 = widths[k]; e.target.classList.add("drag");
  const move = ev => { widths[k] = Math.max(36, w0 + ev.clientX - x0);
    document.querySelector(`th[data-k="${k}"]`).style.width = widths[k] + "px";
    $("logtable").style.width = tableWidth(); };
  const up = () => { document.removeEventListener("mousemove", move); document.removeEventListener("mouseup", up);
    e.target.classList.remove("drag"); customW[k] = widths[k]; localStorage.setItem("log4wave-columns", JSON.stringify(customW)); };
  document.addEventListener("mousemove", move); document.addEventListener("mouseup", up);
});
// dragging the header (outside the width handle) changes the column order
$("head").addEventListener("mousedown", e => {
  const th = e.target.closest("th"); if (e.button !== 0 || !th || e.target.classList.contains("grip")) return;
  e.preventDefault();
  const k = th.dataset.k, x0 = e.clientX; let drag = false, target = null;
  const clear = () => document.querySelectorAll("#head th").forEach(h => h.classList.remove("dropl", "dropr"));
  const move = ev => {
    if (!drag && Math.abs(ev.clientX - x0) < 6) return;
    if (!drag) { drag = true; th.classList.add("dragcol"); document.body.classList.add("colmove"); }
    clear(); target = null;
    for (const h of document.querySelectorAll("#head th")) {
      const r = h.getBoundingClientRect();
      if (h !== th && ev.clientX >= r.left && ev.clientX < r.right) {
        const after = ev.clientX > r.left + r.width / 2; h.classList.add(after ? "dropr" : "dropl"); target = [h.dataset.k, after];
      }
    }
  };
  const up = () => {
    document.removeEventListener("mousemove", move); document.removeEventListener("mouseup", up);
    th.classList.remove("dragcol"); document.body.classList.remove("colmove"); clear();
    if (drag && target) { const o = colOrder().filter(x => x !== k); o.splice(o.indexOf(target[0]) + (target[1] ? 1 : 0), 0, k); colLayout.order = o; saveCols(); }
  };
  document.addEventListener("mousemove", move); document.addEventListener("mouseup", up);
});
// double-click on the handle: width = the longest value among the visible rows (and the header). Only the content is measured
// (Range), because the cell clips the text — its width says how much room it has, not how much it needs (otherwise it could not shrink)
$("head").addEventListener("dblclick", e => {
  if (!e.target.classList.contains("grip")) return;
  const k = e.target.dataset.k, i = VCOLS.findIndex(c => c[0] === k); if (i < 0) return;
  const range = document.createRange(), view = $("tablewrap").getBoundingClientRect();
  const natural = node => { range.selectNodeContents(node); return range.getBoundingClientRect().width; };
  const th = e.target.closest("th");
  let w = th.firstChild && th.firstChild.nodeType === 3 ? natural(th.firstChild) : 0;
  for (const tr of $("rows").rows) {
    const r = tr.getBoundingClientRect(); if (r.bottom < view.top || r.top > view.bottom) continue;   // only the ones seen
    const td = tr.cells[i]; if (td) w = Math.max(w, natural(td));
  }
  widths[k] = Math.max(36, Math.ceil(w) + 18);   // + cell padding (2 × 8 px) and a margin
  customW[k] = widths[k]; localStorage.setItem("log4wave-columns", JSON.stringify(customW)); showHead();
});
function saveCols() {
  localStorage.setItem("log4wave-columns-layout", JSON.stringify(colLayout));
  applyCols(); showHead(); renderWindow(); if ($("colsmenu").classList.contains("open")) showColsMenu();
}
function showColsMenu() {
  const hid = new Set(colLayout.hidden || []), o = colOrder();
  $("colsmenu").innerHTML = `<div class="meta">${esc(t("cols.menu.hint"))}</div>` + o.map((k, i) => {
    const c = COLS.find(x => x[0] === k), on = k === "call" || !hid.has(k);
    return `<div class="colrow" data-k="${k}"><label><input type="checkbox"${on ? " checked" : ""}${k === "call" ? " disabled" : ""}> ${esc(t(c[1]))}</label>` +
      `<span><button data-mv="-1"${i ? "" : " disabled"}>↑</button> <button data-mv="1"${i < o.length - 1 ? "" : " disabled"}>↓</button></span></div>`;
  }).join("") + `<div class="btns"><button id="colswidths" title="${esc(t("cols.reset.title"))}">${esc(t("cols.widths"))}</button> <button id="colsdefault">${esc(t("cols.default"))}</button></div>`;
}
function openColsMenu(x, y) {   // right-click on the header (replaced "Columns ▾" and "Widths ↺")
  showColsMenu(); const m = $("colsmenu"); m.classList.add("open", "at");
  const r = m.getBoundingClientRect();
  m.style.left = Math.max(4, Math.min(x, innerWidth - r.width - 4)) + "px"; m.style.top = Math.max(4, Math.min(y, innerHeight - r.height - 4)) + "px";
}
document.addEventListener("keydown", e => { if (e.key === "Escape" && $("colsmenu").classList.contains("open")) { e.preventDefault(); e.stopPropagation(); $("colsmenu").classList.remove("open"); } }, true);
$("colsmenu").addEventListener("change", e => {
  const k = e.target.closest(".colrow")?.dataset.k; if (!k) return;
  const hid = new Set(colLayout.hidden || []); if (e.target.checked) hid.delete(k); else hid.add(k);
  colLayout.hidden = [...hid]; saveCols();
});
$("colsmenu").addEventListener("click", e => {
  if (e.target.dataset.mv) {
    const k = e.target.closest(".colrow").dataset.k, o = colOrder(), i = o.indexOf(k), j = i + Number(e.target.dataset.mv);
    [o[i], o[j]] = [o[j], o[i]]; colLayout.order = o; saveCols();
  } else if (e.target.id === "colsdefault") { colLayout = {}; saveCols(); }
  else if (e.target.id === "colswidths") { localStorage.removeItem("log4wave-columns"); customW = {}; widths = defaultWidths(); showHead(); }
});
document.addEventListener("click", e => { if (!clickedIn(e, "colsel")) $("colsmenu").classList.remove("open"); });

function hl(text, needle) {
  const t = String(text ?? ""); if (!needle) return esc(t);
  const i = t.toUpperCase().indexOf(needle.toUpperCase()); if (i < 0) return esc(t);
  return esc(t.slice(0, i)) + "<mark>" + esc(t.slice(i, i + needle.length)) + "</mark>" + esc(t.slice(i + needle.length));
}
const refsText = q => refsOf(q).map(r => r.prog + " " + r.ref).join(" ");
function timeTip(q) {
  const d = new Date(q.end_time || q.start_time) - new Date(q.start_time);
  return t("log.timetip", { on: fmtTime(new Date(q.start_time)), off: fmtTime(new Date(q.end_time || q.start_time)), dur: fmtDur(d) });
}
// Virtual list: only rows in view (+ a margin) are drawn, the rest is empty space
// of the right height (table margin above and padding below). With 50k QSOs the table always holds
// a few dozen rows — WebKit (Tauri on Linux) took > 20 s to draw a full table of 5000 rows.
let filtered = [], hlFrag = "", hlSearch = "", rowH = 27;
let callFilterOff = "";   // the callsign for which ✕ turned off log filtering (another callsign — the filter comes back)
const OVERSCAN = 15;
function rowHtml(q) {
  const s = hlSearch, frag = hlFrag, hs = f => (s && fields.has(f)) ? s : "";
  const m = q.submode ? `${q.mode}/${q.submode}` : q.mode;
  const why = q.sync_error ? ` — ${q.sync_error}` : "";   // description of an error or conflict from sync
  const sync = q.sync === "err" ? `<span style="color:var(--bad)" title="${esc(t("log.sync.err") + why)}">✗</span>`
    : q.sync === "conflict" ? `<span style="color:var(--warn)" title="${esc(t("log.sync.conflict") + why)}">⚠</span>`
    : q.sync === "hold" ? `<span style="color:var(--warn)" title="${esc(t("log.sync.hold") + why)}">?</span>` : q.sync === "wait" ? `<span class="sync-wait" title="${esc(t("log.sync.wait"))}">⏳</span>` : q.sync === "off" ? `<span title="${esc(t("log.sync.off"))}">—</span>` : q.sync === "noacc" ? `<span title="${esc(t("log.sync.noacc", { st: q.st }))}">—</span>` : `<span class="sync-ok" title="${esc(t("log.sync.ok"))}">✓</span>`;
  const refs = refsOf(q), refHit = hs("refs") && refsText(q).toUpperCase().includes(s);
  const C = {
    date: () => `<td>${hl(dispDate(q), hs("date"))}</td>`,
    time: () => `<td title="${esc(timeTip(q))}">${hl(dispTime(q), hs("time"))}</td>`,
    call: () => `<td class="call">${hl(q.callsign, frag || hs("call"))}</td>`,
    band: () => `<td>${hl(q.band, hs("band"))}</td>`, mode: () => `<td>${hl(m, hs("emis"))}</td>`,
    mhz: () => `<td>${q.freq ? Number(q.freq).toFixed(3) : ""}</td>`, rst: () => `<td>${esc(q.rs)}/${esc(q.rr)}</td>`,
    st: () => `<td>${hl(q.st, hs("st"))}</td>`, name: () => `<td>${hl(q.name, hs("name"))}</td>`, qth: () => `<td>${hl(q.qth, hs("qth"))}</td>`,
    grid: () => `<td>${hl(q.grid, hs("grid"))}</td>`,
    refs: () => `<td title="${esc(refsText(q))}"${refHit ? ' style="outline:1px solid var(--hit)"' : ""}>${refs.map(tag).join(" ")}</td>`,
    comment: () => `<td>${hl(q.comment, hs("comment"))}</td>`, wl: () => `<td>${sync}</td>`,
    loc: () => { const l = qsoLoc(q), txt = qsoLocText(q);
      return `<td${l ? "" : ' class="loc-none"'} title="${esc(l ? locFull(l) : txt ? t("loc.col.none") : "")}">${hl(txt, hs("loc"))}</td>`; },
  };
  return `<tr data-id="${q._id}" class="${q.fresh ? "fresh" : ""}${sel.has(q._id) ? " sel" : ""}">` + VCOLS.map(c => C[c[0]]()).join("") + `</tr>`;
}
function renderWindow() {
  const wrap = $("tablewrap"), n = filtered.length;
  const first = Math.max(0, Math.floor(wrap.scrollTop / rowH) - OVERSCAN);
  const last = Math.min(n, first + Math.ceil(wrap.clientHeight / rowH) + 2 * OVERSCAN);
  $("logtable").style.marginTop = first * rowH + "px";
  $("vfill").style.height = (n - last) * rowH + "px";
  $("rows").innerHTML = filtered.slice(first, last).map(rowHtml).join("");
  fillRefTitles($("rows"));
  const r = $("rows").firstElementChild;   // the actual row height (depends on the font)
  if (r) { const h = r.getBoundingClientRect().height; if (h > 0 && Math.abs(h - rowH) > 0.5) { rowH = h; renderWindow(); } }
}
let scrollPending = false;
$("tablewrap").addEventListener("scroll", () => {
  if (scrollPending) return; scrollPending = true;
  requestAnimationFrame(() => { scrollPending = false; renderWindow(); });
});
// date and time as in the log columns (format from settings) — cached on the QSO until the format changes (search across 50k)
let dtKey = "";   // date/time format — computed once per render (patterns() with 50k QSOs would be slow)
function dispDT(q) {
  const k = dtKey || (dtKey = patterns().date + "|" + patterns().time + "|" + fullMode());
  if (q._dk !== k) { const d = new Date(q.start_time); q._dk = k; q._dd = fullMode() ? fmtTime(d) : fmtDate(d); q._dt = fullMode() ? "" : fmtTime(d); }
}
const dispDate = q => (dispDT(q), q._dd), dispTime = q => (dispDT(q), q._dt);
function render() {
  dtKey = patterns().date + "|" + patterns().time + "|" + fullMode();
  // ✕ leaves the callsign in the form but turns off log filtering by it — until the callsign changes
  const callNow = $("call").value.trim().toUpperCase();
  if (callFilterOff && callNow !== callFilterOff) callFilterOff = "";
  const frag = callFilterOff ? "" : callNow;
  const s = $("search").value.trim().toUpperCase();
  const fk = [...fields].join() + (fields.has("date") || fields.has("time") ? "|" + dtKey : "");
  const val = (q, f) => f === "call" ? q.callsign : f === "refs" ? refsText(q) : f === "loc" ? qsoLocText(q) : f === "emis" ? (q.submode ? `${q.mode}/${q.submode}` : q.mode)
    : f === "date" ? dispDate(q) : f === "time" ? dispTime(q) : q[f];
  const fragOk = q => (q._cu ??= q.callsign.toUpperCase()).includes(frag);
  const searchOk = q => [...fields].some(f => String(val(q, f) ?? "").toUpperCase().includes(s));
  // Incremental filter: adding a letter can only narrow the result — search the previous result, not the whole log
  // (WebKit: a full filter of 50k QSOs ~330 ms per keystroke → letters lagged while typing).
  const c = render.cache;
  let rows;
  if (c && c.ver === logVersion && c.fk === fk && frag.includes(c.frag) && s.includes(c.s) && (c.frag || c.s || true)) {
    rows = c.rows;
    if (frag && frag !== c.frag) rows = rows.filter(fragOk);
    if (s && s !== c.s) rows = rows.filter(searchOk);
  } else {
    rows = log;
    if (frag) rows = rows.filter(fragOk);
    if (s) rows = rows.filter(searchOk);
  }
  render.cache = { frag, s, fk, ver: logVersion, rows };
  filtered = rows; hlFrag = frag; hlSearch = s;
  // only visible rows can be selected — otherwise bulk edit / delete would affect entries hidden by the filter
  if (sel.size) { const vis = new Set(visIds()); for (const id of [...sel]) if (!vis.has(id)) sel.delete(id); }
  renderWindow();
  for (const q of freshList) q.fresh = false; freshList = [];
  $("filterinfo").textContent = (frag || s) ? t("log.filter", { n: rows.length, total: log.length }) : "";
  $("clrfilter").hidden = !(frag || s);
  $("count").textContent = t("status.count", { n: log.length });
  showSelBar();
}

// ---------- contact information ----------
// callsign base as in QLog (Callsign::getBase): of the parts split by "/" the one that looks like a callsign
function baseCall(call) {
  const parts = call.toUpperCase().split("/").filter(x => /[A-Z]/.test(x) && /\d/.test(x));
  return parts.sort((a, b) => b.length - a.length)[0] || call.toUpperCase();
}
// auto-filled fields: we remember what the program filled in itself, so that on a callsign change
// only its own entries are replaced — values typed by hand stay untouched
const autoFilled = { name: "", qth: "", grid: "" };
let keepForm = false;   // panel recomputed after filling the form from a clicked row — without overwriting those values
function autofill(values) {
  autofill.last = values;
  if (keepForm) return;
  // a reference with a location (park, summit, lake) — QTH and locator from it, not from the previous QSO or the callbook
  // (39 QSOs in the log had QTH and locator from an earlier activation by the same station)
  const v = { ...values, ...placeValues() };
  for (const id of Object.keys(autoFilled)) {
    const cur = $(id).value, mine = autoFilled[id];
    if (cur === "" || cur === mine) { $(id).value = v[id] || ""; autoFilled[id] = v[id] || ""; }
  }
}
// Maidenhead locator (2–8 characters) → centre of the square [latitude, longitude]
function gridLatLon(g) {
  g = String(g || "").trim().toUpperCase();
  if (!/^[A-R]{2}(\d{2}([A-X]{2}(\d{2})?)?)?$/.test(g)) return null;
  let lon = (g.charCodeAt(0) - 65) * 20 - 180, lat = (g.charCodeAt(1) - 65) * 10 - 90, w = 20, h = 10;
  if (g.length >= 4) { lon += +g[2] * 2; lat += +g[3]; w = 2; h = 1; }
  if (g.length >= 6) { lon += (g.charCodeAt(4) - 65) * 5 / 60; lat += (g.charCodeAt(5) - 65) * 2.5 / 60; w = 5 / 60; h = 2.5 / 60; }
  if (g.length >= 8) { lon += +g[6] * 0.5 / 60; lat += +g[7] * 0.25 / 60; w = 0.5 / 60; h = 0.25 / 60; }
  return [lat + h / 2, lon + w / 2];
}
// great-circle distance (km) and short-path azimuth (°) — a, b: [latitude, longitude]
function greatCircle(a, b) {
  const r = Math.PI / 180, [p1, l1] = a.map(x => x * r), [p2, l2] = b.map(x => x * r);
  const km = 2 * 6371 * Math.asin(Math.sqrt(Math.sin((p2 - p1) / 2) ** 2 + Math.cos(p1) * Math.cos(p2) * Math.sin((l2 - l1) / 2) ** 2));
  const az = (Math.atan2(Math.sin(l2 - l1) * Math.cos(p2), Math.cos(p1) * Math.sin(p2) - Math.sin(p1) * Math.cos(p2) * Math.cos(l2 - l1)) / r + 360) % 360;
  return { km, az };
}
const myGrid = () => ((LOCATIONS[profile] || []).find(l => l.id === locationId) || {}).grid || "";
// path to the contact: from the locator in the form (typed or suggested), from the locator of the selected location
function pathInfo() {
  const mine = myGrid(), their = $("grid").value.trim(), a = gridLatLon(mine), b = gridLatLon(their);
  if (!a || !b) return null;
  const g = greatCircle(a, b), approx = Math.min(mine.length, their.length) < 6;   // 4-character square: ±~100 km
  return { ...g, lp: (g.az + 180) % 360, approx };
}
function distRow(p) {
  return p ? `<tr><td>${esc(t("info.dist"))}</td><td>${esc((p.approx ? "≈ " : "") + t("info.dist.val",
    { km: Math.round(p.km).toLocaleString(LANG), az: Math.round(p.az), lp: Math.round(p.lp) }))}</td></tr>` : "";
}
function showMap(p) {
  if (mapSrc() === "osm") { osmMap(); return; }
  $("map").classList.remove("osm");
  if (!p) { $("map").innerHTML = `<div>${esc(t(myGrid() ? "info.map.nogrid" : profile ? "info.map.nomygrid" : "info.map.noprofile"))}</div>`; return; }
  const pt = (az, len) => { const a = (az - 90) * Math.PI / 180; return [50 + len * Math.cos(a), 50 + len * Math.sin(a)].map(v => v.toFixed(1)); };
  const [x, y] = pt(p.az, 40), [lx, ly] = pt(p.lp, 40);
  $("map").innerHTML = `<svg viewBox="0 0 100 100" role="img" aria-label="${esc(t("info.dist"))}"><circle cx="50" cy="50" r="44"/><circle cx="50" cy="50" r="22"/>` +
    `<text x="50" y="3">N</text><text x="97" y="50">E</text><text x="50" y="97">S</text><text x="3" y="50">W</text>` +
    `<line class="lp" x1="50" y1="50" x2="${lx}" y2="${ly}"/><line class="path" x1="50" y1="50" x2="${x}" y2="${y}"/><circle class="me" cx="50" cy="50" r="2.5"/></svg>` +
    `<div class="dir">${Math.round(p.az)}° · ${(p.approx ? "≈" : "") + Math.round(p.km).toLocaleString(LANG)} km</div><div>${esc(t("info.map.soon"))}</div>`;
}
// ---------- OpenStreetMap map (OSM chosen; an offline version later) ----------
// Tiles are fetched by the program (tiles.rs: disk cache, OSM policy). Mercator projection, wheel zoom, mouse pan,
// double-click — fit. Layers (⚙ → Map, each can be turned off): grey line, my QSOs (period, band), cluster spots,
// me + contact + great-circle path. Position without a locator — country centre from cty.csv (hollow circle, "≈").
const mapSrc = () => localStorage.getItem("log4wave-map") || "osm";
const MAP_LAYERS_DEFAULT = { path: true, spots: true, qsos: true, grey: true, range: "30d", from: "", to: "", band: false, look: "auto", dim: 90 };
// dark map: OSM has no dark tiles (the standard layer is light only, also on openstreetmap.org);
// like Dark Reader for openstreetmap.org: invert(100%) hue-rotate(180deg) — light ↔ dark, hues stay (sea
// blue, forests green) — plus brightness from the slider and 90% contrast. Layers (dots, path) unfiltered, in their own colours.
const mapDark = () => mapLayers.look === "dark" || (mapLayers.look !== "light" && document.documentElement.style.colorScheme === "dark");
const mapFilter = () => mapDark() ? `invert(100%) hue-rotate(180deg) brightness(${mapLayers.dim}%) contrast(90%)` : "none";
let mapLayers = Object.assign({}, MAP_LAYERS_DEFAULT, JSON.parse(localStorage.getItem("log4wave-map-layers") || "{}"));
const TILE = 256;
const mv = { z: 4, cx: 0, cy: 0, key: null, user: false, tiles: new Map(), hits: [], w: 0, h: 0 };
const worldW = z => TILE * 2 ** z;
const toPx = (lat, lon, z) => { const s = Math.sin(Math.max(-85.05, Math.min(85.05, lat)) * Math.PI / 180);
  return [(lon + 180) / 360 * worldW(z), (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * worldW(z)]; };
const ctyLL = call => { const e = typeof ctyEnt === "function" && cty ? ctyEnt(call) : null; return e && e[6] != null ? [e[6], e[7]] : null; };
// contact position: locator from the form, otherwise the country from the callsign
function dxPos() {
  const g = gridLatLon($("grid").value.trim()); if (g) return { ll: g, approx: false };
  const c = $("call").value.trim(); const ll = c.length >= 3 ? ctyLL(c) : null;
  return ll ? { ll, approx: true } : null;
}
// great-circle points (a → b), [lat, lon]
function gcPoints(a, b, n = 96) {
  const r = Math.PI / 180, v = ([la, lo]) => [Math.cos(la * r) * Math.cos(lo * r), Math.cos(la * r) * Math.sin(lo * r), Math.sin(la * r)];
  const A = v(a), B = v(b), d = Math.acos(Math.max(-1, Math.min(1, A[0] * B[0] + A[1] * B[1] + A[2] * B[2])));
  if (d < 1e-9) return [a, b];
  const out = [];
  for (let i = 0; i <= n; i++) {
    const f = i / n, k1 = Math.sin((1 - f) * d) / Math.sin(d), k2 = Math.sin(f * d) / Math.sin(d);
    const x = k1 * A[0] + k2 * B[0], y = k1 * A[1] + k2 * B[1], zz = k1 * A[2] + k2 * B[2];
    out.push([Math.atan2(zz, Math.hypot(x, y)) / r, Math.atan2(y, x) / r]);
  }
  return out;
}
// sun position (NOAA, approximate): declination and longitude of the subsolar point (°)
function sunPos(d = new Date()) {
  const jd = d.getTime() / 86400000 + 2440587.5, n = jd - 2451545.0;
  const L = (280.46 + 0.9856474 * n) % 360, g = ((357.528 + 0.9856003 * n) % 360) * Math.PI / 180;
  const lam = (L + 1.915 * Math.sin(g) + 0.02 * Math.sin(2 * g)) * Math.PI / 180, eps = (23.439 - 4e-7 * n) * Math.PI / 180;
  const dec = Math.asin(Math.sin(eps) * Math.sin(lam)) * 180 / Math.PI;
  const ra = Math.atan2(Math.cos(eps) * Math.sin(lam), Math.cos(lam)) * 180 / Math.PI;
  const gmst = (280.46061837 + 360.98564736629 * n) % 360;
  let lon = ((ra - gmst) % 360 + 540) % 360 - 180;
  return { dec, lon };
}
// spot position (the dot sat in the country centre and the line "jumped" once data arrived): the current callsign
// from the form (locator after lookup), locator from the comment (FT8: "JN55mj -> JO22" — after the arrow), from my log, from the
// lookup cache (cached_grids — no network), finally the country centre (≈). A comment locator far from the callsign's country — rejected.
const spotGridCache = new Map(); let spotGridAsked = new Set(), spotGridAskedAt = Date.now();
function commentGrid(c, call) {
  const up = String(c || "").toUpperCase(), parts = up.split(/->|=>|>/), part = parts[parts.length - 1];
  const m = (part.match(/\b[A-R]{2}\d{2}(?:[A-X]{2})?\b/g) || []).filter(g => !/^CQ\d\d$/.test(g));
  const g = m[m.length - 1]; if (!g) return null;
  const ctr = ctyLL(call), ll = gridLatLon(g);
  return !ctr || greatCircle(ctr, ll).km < 4000 ? g : null;
}
let logGridMemo = { ver: -1, map: new Map() };
function logGrid(call) {   // locator from the newest QSO with this callsign that has one
  if (logGridMemo.ver !== logVersion) {
    const m = new Map();
    for (const q of log) if (q.grid && gridLatLon(q.grid)) { const c = q.callsign.toUpperCase(), p = m.get(c);
      if (!p || q.start_time > p.t) m.set(c, { g: q.grid, t: q.start_time }); }
    logGridMemo = { ver: logVersion, map: m };
  }
  return logGridMemo.map.get(call.toUpperCase())?.g || null;
}
function spotPos(s) {
  const call = s.call.toUpperCase();
  const g = (call === $("call").value.trim().toUpperCase() && gridLatLon($("grid").value.trim()) ? $("grid").value.trim() : null)
    || commentGrid(s.comment, call) || logGrid(call) || spotGridCache.get(call);
  const ll = g && gridLatLon(g); if (ll) return { ll, approx: false, grid: g.toUpperCase() };
  const c = ctyLL(call); return c ? { ll: c, approx: true } : null;
}
function askSpotGrids() {
  if (!APP) return;
  if (Date.now() - spotGridAskedAt > 600000) { spotGridAsked = new Set(); spotGridAskedAt = Date.now(); }   // every 10 min afresh — new lookups
  const calls = [...new Set(visibleSpots().map(s => s.call.toUpperCase()))].filter(c => !spotGridAsked.has(c) && !spotGridCache.has(c));
  if (!calls.length) return;
  calls.forEach(c => spotGridAsked.add(c));
  api("cached_grids", { calls }).then(m => { let n = 0; for (const [c, g] of Object.entries(m || {})) { spotGridCache.set(c, g); n++; } if (n) osmMap(); }).catch(() => {});
}
// QSOs on the map: current profile, period (30 days / 12 months / from–to / all), optionally the current band
let mapQsoMemo = { key: "" , pts: [] };
function mapQsos() {
  const key = [logVersion, profile, mapLayers.range, mapLayers.from, mapLayers.to, mapLayers.band ? bandOf(freq) : "", !!cty].join("|");
  if (mapQsoMemo.key === key) return mapQsoMemo.pts;
  const now = Date.now(), r = mapLayers.range;
  const from = r === "30d" ? now - 30 * 864e5 : r === "12m" ? now - 365 * 864e5 : r === "custom" && mapLayers.from ? Date.parse(mapLayers.from + "T00:00:00Z") : -Infinity;
  const to = r === "custom" && mapLayers.to ? Date.parse(mapLayers.to + "T23:59:59Z") : Infinity;
  const band = mapLayers.band ? bandOf(freq) : null, pts = [];
  for (const q of log) {
    if (q.st !== profile || (band && q.band !== band)) continue;
    const tm = Date.parse(q.start_time); if (!(tm >= from && tm <= to)) continue;
    const g = gridLatLon(q.grid), ll = g || ctyLL(q.callsign); if (!ll) continue;
    pts.push({ ll, approx: !g, label: `${q.callsign} · ${fmtDate(new Date(q.start_time))} · ${q.band} ${q.mode}` });
  }
  mapQsoMemo = { key, pts };
  return pts;
}
function mapBuild() {
  const el = $("map"); if (el.classList.contains("osm")) return;
  el.classList.add("osm");
  el.innerHTML = `<div class="tiles"></div><canvas></canvas><div class="mapinfo"></div><div class="maptip" hidden></div>` +
    `<a class="attr" href="#" title="openstreetmap.org/copyright">© OpenStreetMap</a>`;
  el.querySelector(".attr").addEventListener("click", e => { e.preventDefault(); openUrl("https://www.openstreetmap.org/copyright"); });
}
// view fitted to me and the contact (or me in the centre) until the user pans / zooms
function mapFit(me, dx) {
  const W = mv.w || 300, H = mv.h || 200;
  if (!me && !dx) { mv.z = 2; [mv.cx, mv.cy] = toPx(30, 15, 2); return; }
  if (!dx || !me) { const p = (me || dx).ll || me; mv.z = 5; [mv.cx, mv.cy] = toPx(p[0], p[1], 5); return; }
  const pts = gcPoints(me, dx.ll, 24);
  let z = 12;
  for (; z > 1; z--) {
    const ps = pts.map(p => toPx(p[0], p[1], z)), ww = worldW(z);
    for (let i = 1; i < ps.length; i++) { while (ps[i][0] - ps[i - 1][0] > ww / 2) ps[i][0] -= ww; while (ps[i - 1][0] - ps[i][0] > ww / 2) ps[i][0] += ww; }
    const xs = ps.map(p => p[0]), ys = ps.map(p => p[1]);
    if (Math.max(...xs) - Math.min(...xs) < W - 40 && Math.max(...ys) - Math.min(...ys) < H - 40) {
      mv.z = z; mv.cx = (Math.max(...xs) + Math.min(...xs)) / 2; mv.cy = (Math.max(...ys) + Math.min(...ys)) / 2; return;
    }
  }
  mv.z = 1; [mv.cx, mv.cy] = toPx(20, 0, 1);
}
function osmMap() {
  mapBuild();
  const el = $("map"), cv = el.querySelector("canvas");
  mv.w = el.clientWidth; mv.h = el.clientHeight;
  if (!mv.w || !mv.h) return;   // panel hidden (tab) — will be drawn when shown
  const me = gridLatLon(myGrid()), dx = dxPos();
  const key = `${myGrid()}|${dx ? dx.ll.join(",") : ""}`;
  if (key !== mv.key) { mv.key = key; mv.user = false; }
  if (!mv.user) mapFit(me, dx);
  el.querySelector(".tiles").style.filter = mapFilter(); el.classList.toggle("dark", mapDark());
  mapTiles();
  mapDraw(cv, me, dx);
  const p = pathInfo();
  el.querySelector(".mapinfo").textContent = p ? `${Math.round(p.az)}° · ${(p.approx ? "≈" : "") + Math.round(p.km).toLocaleString(LANG)} km`
    : dx && me ? (() => { const g = greatCircle(me, dx.ll); return `≈ ${Math.round(g.az)}° · ≈ ${Math.round(g.km).toLocaleString(LANG)} km`; })()
    : me ? "" : t(profile ? "info.map.nomygrid" : "info.map.noprofile");
}
function mapTiles() {
  const layer = $("map").querySelector(".tiles"), z = mv.z, n = 2 ** z, x0 = mv.cx - mv.w / 2, y0 = mv.cy - mv.h / 2;
  const want = [];
  for (let ty = Math.floor(y0 / TILE); ty <= Math.floor((y0 + mv.h) / TILE); ty++) {
    if (ty < 0 || ty >= n) continue;
    for (let tx = Math.floor(x0 / TILE); tx <= Math.floor((x0 + mv.w) / TILE); tx++) want.push([tx, ty, ((tx % n) + n) % n]);
  }
  layer.innerHTML = want.map(([tx, ty, wx]) => {
    const k = `${z}/${wx}/${ty}`, src = mv.tiles.get(k);
    return `<img data-k="${k}" style="left:${Math.round(tx * TILE - x0)}px;top:${Math.round(ty * TILE - y0)}px"${typeof src === "string" ? ` src="${src}"` : ""} alt="">`;
  }).join("");
  if (!APP) return;   // mock-up: no tiles (background and layers)
  for (const [, ty, wx] of want) {
    const k = `${z}/${wx}/${ty}`;
    if (mv.tiles.has(k)) continue;
    mv.tiles.set(k, null);   // in flight
    api("map_tile", { z, x: wx, y: ty }).then(src => {
      mv.tiles.set(k, src);
      for (const img of $("map").querySelectorAll(`img[data-k="${k}"]`)) img.src = src;
    }).catch(() => { mv.tiles.delete(k); mv.tileErr = true; });
  }
}
function mapDraw(cv, me, dx) {
  const dpr = window.devicePixelRatio || 1, W = mv.w, H = mv.h, z = mv.z, ww = worldW(z), x0 = mv.cx - W / 2, y0 = mv.cy - H / 2;
  cv.width = W * dpr; cv.height = H * dpr; cv.style.width = W + "px"; cv.style.height = H + "px";
  const c = cv.getContext("2d"); c.setTransform(dpr, 0, 0, dpr, 0, 0); c.clearRect(0, 0, W, H);
  const css = v => getComputedStyle(document.body).getPropertyValue(v).trim() || "#888";
  const at = ll => { const [x, y] = toPx(ll[0], ll[1], z); return [x - x0, y - y0]; };
  const copies = x => [x - ww, x, x + ww].filter(v => v > -20 && v < W + 20);
  mv.hits = [];
  // grey line: night from the terminator line to the pole on the night side
  if (mapLayers.grey) {
    const s = sunPos(), dec = Math.abs(s.dec) < 0.05 ? 0.05 : s.dec, r = Math.PI / 180, pole = dec > 0 ? -85 : 85;
    c.fillStyle = "rgba(0, 0, 30, 0.28)";
    for (const off of [-ww, 0, ww]) {
      c.beginPath();
      for (let lon = -180; lon <= 180; lon += 2) {
        const lat = Math.atan(-Math.cos((lon - s.lon) * r) / Math.tan(dec * r)) / r;
        const [x, y] = at([lat, lon]); lon === -180 ? c.moveTo(x + off, y) : c.lineTo(x + off, y);
      }
      const [xe, ye] = at([pole, 180]), [xs] = at([pole, -180]); c.lineTo(xe + off, ye); c.lineTo(xs + off, ye); c.closePath(); c.fill();
    }
  }
  const dot = (ll, color, rad, hollow, hit, shape = "circle") => {
    const [x, y] = at(ll);
    for (const cx of copies(x)) {
      if (y < -10 || y > H + 10) continue;
      c.beginPath();
      if (shape === "diamond") { const d = rad * 1.35; c.moveTo(cx, y - d); c.lineTo(cx + d, y); c.lineTo(cx, y + d); c.lineTo(cx - d, y); c.closePath(); }
      else c.arc(cx, y, rad, 0, 2 * Math.PI);
      if (hollow) { c.strokeStyle = color; c.lineWidth = 1.5; c.stroke(); } else { c.fillStyle = color; c.fill(); c.strokeStyle = "rgba(0,0,0,.6)"; c.lineWidth = 1; c.stroke(); }
      if (hit) mv.hits.push({ x: cx, y, ...hit });
    }
  };
  if (mapLayers.qsos) for (const p of mapQsos()) dot(p.ll, css("--accent"), 3, p.approx, { label: p.label + (p.approx ? " " + t("map.approx") : "") });
  if (mapLayers.spots && typeof spotsOn === "function" && spotsOn()) {
    const col = { new: css("--bad"), band: css("--warn"), ok: css("--dim") };
    for (const s of visibleSpots()) {
      const pos = spotPos(s); if (!pos) continue;
      const st = spotDxcc(s)?.st;
      dot(pos.ll, col[st] || css("--text"), 4.5, pos.approx, { label: `${s.call}${pos.grid ? " · " + pos.grid : " " + t("map.approx")} · ${(s.freq_khz / 1000).toFixed(3)} MHz · ${s.comment || ""}`.trim(), spot: s }, "diamond");
    }
  }
  if (mapLayers.path && me && dx) {
    const pts = gcPoints(me, dx.ll).map(at);
    for (let i = 1; i < pts.length; i++) { while (pts[i][0] - pts[i - 1][0] > ww / 2) pts[i][0] -= ww; while (pts[i - 1][0] - pts[i][0] > ww / 2) pts[i][0] += ww; }
    for (const off of [-ww, 0, ww]) {
      c.beginPath(); pts.forEach(([x, y], i) => i ? c.lineTo(x + off, y) : c.moveTo(x + off, y));
      c.strokeStyle = css("--hit"); c.lineWidth = 2.5; c.setLineDash(dx.approx ? [6, 4] : []); c.stroke(); c.setLineDash([]);
    }
  }
  if (mapLayers.path) {
    if (dx) dot(dx.ll, css("--hit"), 6, dx.approx, { label: $("call").value.trim().toUpperCase() + (dx.approx ? " " + t("map.approx") : ` · ${$("grid").value.trim().toUpperCase()}`) });
    if (me) dot(me, css("--ok"), 6, false, { label: `${profile} · ${myGrid()}` });
  }
}
function mapResetView() { mv.user = false; osmMap(); }
function saveMapLayers() { localStorage.setItem("log4wave-map-layers", JSON.stringify(mapLayers)); osmMap();
  if (!$("setbg").hidden && setSec === "map") showSettings(); }
// right-click on the map: layers, look, brightness — applied right on the map; same as ⚙ → Map
function openMapMenu(x, y) {
  $("mapmenu")?.remove();
  const m = document.createElement("div"); m.id = "mapmenu";
  const chk = (k, l) => `<label><input type="checkbox" data-mlayer="${k}"${mapLayers[k] ? " checked" : ""}> ${esc(t(l))}</label>`;
  m.innerHTML = chk("path", "map.menu.path") + chk("spots", "map.menu.spots") + chk("qsos", "map.menu.qsos") + chk("grey", "map.menu.grey") + "<hr>" +
    [["auto", "settings.map.look.auto"], ["dark", "settings.map.look.dark"], ["light", "settings.map.look.light"]].map(([k, l]) =>
      `<label><input type="radio" name="mmlook" value="${k}"${mapLayers.look === k ? " checked" : ""}> ${esc(t(l))}</label>`).join("") +
    `<div class="dim"${mapDark() ? "" : " hidden"}><span>${esc(t("settings.map.dim"))}</span><input type="range" id="mmdim" min="50" max="200" step="5" value="${mapLayers.dim}"><b>${mapLayers.dim}%</b></div><hr>` +
    `<div class="legend">${esc(t("map.legend"))}</div><hr>` +
    `<div class="act" data-act="fit">${esc(t("map.menu.fit"))}</div><div class="act" data-act="settings">${esc(t("map.menu.settings"))}</div>`;
  document.body.appendChild(m);
  const r = m.getBoundingClientRect();
  m.style.left = Math.min(x, innerWidth - r.width - 4) + "px"; m.style.top = Math.max(4, Math.min(y, innerHeight - r.height - 4)) + "px";
  const close = () => { m.remove(); document.removeEventListener("mousedown", out, true); document.removeEventListener("keydown", key, true); };
  const out = e => { if (!m.contains(e.target)) close(); };
  const key = e => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); } };
  m.addEventListener("change", e => {
    if (e.target.dataset.mlayer) mapLayers[e.target.dataset.mlayer] = e.target.checked;
    if (e.target.name === "mmlook") { mapLayers.look = e.target.value; m.querySelector(".dim").hidden = !mapDark(); }
    saveMapLayers();
  });
  m.addEventListener("input", e => { if (e.target.id !== "mmdim") return;
    mapLayers.dim = Number(e.target.value); m.querySelector(".dim b").textContent = mapLayers.dim + "%"; saveMapLayers(); });
  m.addEventListener("click", e => { const a = e.target.dataset.act; if (!a) return; close();
    if (a === "fit") mapResetView(); else { setSec = "map"; openSettings(); } });
  setTimeout(() => { document.addEventListener("mousedown", out, true); document.addEventListener("keydown", key, true); }, 0);
}
// wheel zoom around the cursor, mouse pan, double-click — fit
$("map").addEventListener("wheel", e => {
  if (!$("map").classList.contains("osm")) return;
  e.preventDefault();
  const r = $("map").getBoundingClientRect(), mx = e.clientX - r.left - mv.w / 2, my = e.clientY - r.top - mv.h / 2;
  const nz = Math.max(1, Math.min(17, mv.z + (e.deltaY < 0 ? 1 : -1))); if (nz === mv.z) return;
  const k = 2 ** (nz - mv.z);
  mv.cx = (mv.cx + mx) * k - mx; mv.cy = (mv.cy + my) * k - my; mv.z = nz; mv.user = true; osmMap();
}, { passive: false });
$("map").addEventListener("pointerdown", e => {
  if (!$("map").classList.contains("osm") || e.button !== 0 || e.target.closest(".attr")) return;
  const x0 = e.clientX, y0 = e.clientY, cx0 = mv.cx, cy0 = mv.cy; let moved = false;
  $("map").setPointerCapture(e.pointerId);
  const move = ev => { const dx = ev.clientX - x0, dy = ev.clientY - y0; if (!moved && Math.hypot(dx, dy) < 4) return;
    moved = true; $("map").classList.add("drag"); mv.cx = cx0 - dx; mv.cy = Math.max(0, Math.min(worldW(mv.z), cy0 - dy)); mv.user = true; osmMap(); };
  const up = ev => { $("map").removeEventListener("pointermove", move); $("map").removeEventListener("pointerup", up); $("map").classList.remove("drag");
    if (!moved) { const h = mapHit(ev); if (h && h.spot) useSpot(h.spot); } };
  $("map").addEventListener("pointermove", move); $("map").addEventListener("pointerup", up);
});
$("map").addEventListener("dblclick", e => { if ($("map").classList.contains("osm")) { e.preventDefault(); mapResetView(); } });
function mapHit(e) {
  const r = $("map").getBoundingClientRect(), x = e.clientX - r.left, y = e.clientY - r.top;
  let best = null, bd = 49;
  for (const h of mv.hits) { const d = (h.x - x) ** 2 + (h.y - y) ** 2; if (d <= bd) { bd = d; best = h; } }
  return best;
}
$("map").addEventListener("mousemove", e => {
  if (!$("map").classList.contains("osm")) return;
  const tip = $("map").querySelector(".maptip"), h = mapHit(e); if (!tip) return;
  if (!h) { tip.hidden = true; $("map").classList.remove("hot"); return; }
  const r = $("map").getBoundingClientRect();
  tip.textContent = h.label; tip.hidden = false; $("map").classList.toggle("hot", !!h.spot);
  tip.style.left = Math.min(e.clientX - r.left + 12, mv.w - tip.offsetWidth - 4) + "px"; tip.style.top = Math.max(2, e.clientY - r.top - 26) + "px";
});
$("map").addEventListener("mouseleave", () => { const tip = $("map").querySelector(".maptip"); if (tip) tip.hidden = true; });
// panel size (splitters, window) and every minute (grey line, spot age)
new ResizeObserver(() => { if ($("map").classList.contains("osm")) osmMap(); }).observe($("map"));
setInterval(() => { if ($("map").classList.contains("osm")) osmMap(); }, 60000);
function showInfo() { showSaveBtn(); showInfoLocal(); fillRefTitles($("info")); lookupAfter(); }
function showInfoLocal() {
  const c = $("call").value.trim().toUpperCase();
  if (!c) { autofill({}); $("info").innerHTML = `<div class="sub">${esc(t("info.empty"))}</div>`; showMap(pathInfo()); return; }
  const map = "";
  const base = baseCall(c);
  // upper case and callsign base computed once per QSO (q._cu, q._base), not on every keystroke for the whole log
  const exact = log.filter(q => (q._cu ??= q.callsign.toUpperCase()) === c);
  const related = /\d/.test(base) ? log.filter(q => q._cu !== c && (q._base ??= baseCall(q.callsign)) === base) : [];
  const uniq = a => [...new Set(a.filter(Boolean))].join(", ");
  const when = q => `${esc((fmtDate(new Date(q.start_time)) + " " + fmtTime(new Date(q.start_time))).trim())} · ${esc(q.band)} ${esc(q.submode || q.mode)}`;
  const relatedBlock = related.length ? `<div class="sub" style="margin-top:8px">` + t("info.variants_html", {
    list: Object.entries(related.reduce((m, q) => (m[q.callsign] = (m[q.callsign] || 0) + 1, m), {}))
      .map(([k, n]) => `<b>${esc(k)}</b> — ${n}`).join(", "), when: when(related[0]) }) + `</div>` : "";
  if (exact.length) {
    // each field from the newest QSO that has it (FT8 QSOs often lack name and locator)
    const last = exact[0], pick = f => (exact.find(q => q[f]) || {})[f] || "";
    autofill({ name: pick("name"), qth: pick("qth"), grid: pick("grid") });
    $("info").innerHTML = `<h2>${esc(c)}</h2><div class="sub">${[pick("name"), pick("qth"), pick("country")].filter(Boolean).map(esc).join(" · ")}</div>` +
      `<table><tr><td>${esc(t("info.qsos"))}</td><td>${exact.length}</td></tr><tr><td>${esc(t("info.last"))}</td><td>${when(last)}</td></tr>` +
      `<tr><td>${esc(t("info.bands"))}</td><td>${esc(uniq(exact.map(q => q.band)))}</td></tr><tr><td>${esc(t("info.modes"))}</td><td>${esc(uniq(exact.map(q => q.submode || q.mode)))}</td></tr>` +
      `<tr><td>${esc(t("info.mycalls"))}</td><td>${esc(uniq(exact.map(q => q.st)))}</td></tr><tr><td>${esc(t("field.grid"))}</td><td>${esc(pick("grid"))}</td></tr>` +
      (refsOf(last).length ? `<tr><td>${esc(t("field.refs"))}</td><td>${refsOf(last).map(tag).join(" ")}</td></tr>` : "") + distRow(pathInfo()) + `</table>` + relatedBlock + map;
    showMap(pathInfo()); return;
  }
  if (related.length) {
    const last = related[0];
    autofill({ name: last.name });   // same operator, different location: QTH, locator and references are not carried over
    $("info").innerHTML = `<h2>${esc(c)}</h2><div class="sub">${esc(last.name)}${last.country ? " · " + esc(last.country) : ""}</div>` +
      `<div class="new" style="color:var(--accent)">${esc(t("info.firstvariant"))}</div>` + relatedBlock +
      `<div class="sub">${esc(t("info.nameonly"))}</div>` + (pathInfo() ? `<table>${distRow(pathInfo())}</table>` : "") + map;
    showMap(pathInfo()); return;
  }
  autofill({});
  const similar = new Set(filtered.map(q => q.callsign)).size;   // = the fragment filter result (already computed)
  $("info").innerHTML = `<h2>${esc(c)}</h2>` + (similar
    ? `<div class="sub">${esc(t("info.similar", { n: similar }))}</div>`
    : `<div class="new">${esc(t("info.new"))}</div>`) + (pathInfo() ? `<table>${distRow(pathInfo())}</table>` : "") + map;
  showMap(pathInfo());
}
// ---------- contact data from Wavelog (lookup.rs: /api/v2/lookup with the server's callbook — HamQTH here) ----------
// Wavelog is always asked (photo, DXCC, zones, LoTW — the log has none of that; the server caches HamQTH results 10 days, the logger —
// per setting); name, QTH and locator from the log take precedence, the callbook only fills gaps.
// Photo: thumbnail in the panel, click — full size in a separate window.
const lk = { memo: {}, photos: {}, timer: null, asked: {} };
const lookupOn = () => APP && lookupOrder().some(x => x.k === "wavelog" && x.on);
// complete callsign: the base (the part with a digit, e.g. SP9JMP in DL/SP9JMP/P) ends with a letter after a digit — "SQ8" while typing
// does not (HamQTH knew "SQ8" and the form got someone else's data)
const looksLikeCall = c => {
  if (!/^[A-Z0-9/]{3,}$/.test(c)) return false;
  const core = c.split("/").filter(x => /\d/.test(x)).sort((a, b) => b.length - a.length)[0] || "";
  return core.length >= 3 && /^[A-Z0-9]*[0-9][A-Z]+$/.test(core) && /[A-Z]/.test(core.slice(0, -1) + "");
};
function lookupAfter(now = false) {
  const c = $("call").value.trim().toUpperCase();
  if (!lookupOn() || !looksLikeCall(c)) return;
  const r = lk.memo[c];
  if (!r) {
    clearTimeout(lk.timer);
    const cfg = lookupCfg();
    if (!now && cfg.trigger === "blur") return;   // lookup only after leaving the callsign field
    lk.timer = setTimeout(() => {
      if (lk.asked[c]) return;
      lk.asked[c] = true;
      api("lookup_call", { call: c, cacheDays: lookupCfg().cacheDays })
        .then(res => { lk.memo[c] = res || { none: true }; })
        .catch(e => { lk.memo[c] = { error: String(e) }; })
        .finally(() => { delete lk.asked[c]; if ($("call").value.trim().toUpperCase() === c) showInfo(); });
    }, now ? 0 : Math.max(200, Math.min(5000, Number(lookupCfg().pauseMs) || 700)));
    return;
  }
  // block only once: lookupAfter is also called on leaving the callsign field (without redrawing the panel) — a copy used to be added on every Tab
  for (const old of $("info").querySelectorAll("#lkbox")) old.remove();
  $("info").insertAdjacentHTML("beforeend", lookupHtml(c, r));
  const cb = r.callbook;
  if (cb) {
    // gaps in the form filled from the callbook (what the log did not provide); locator → distance and bearing right away
    const loc = autofill.last || {}, before = $("grid").value;
    autofill({ name: loc.name || cb.name || "", qth: loc.qth || cb.qth || "", grid: loc.grid || cb.grid || "" });
    autofill.last = loc;
    if ($("grid").value !== before && pathInfo()) { showMap(pathInfo()); $("lkdist").innerHTML = distRow(pathInfo()); }
    if (cb.photo && !lk.photos[cb.photo]) {
      lk.photos[cb.photo] = "…";
      api("lookup_photo", { url: cb.photo }).then(d => { lk.photos[cb.photo] = d; }).catch(() => { lk.photos[cb.photo] = "x"; })
        .finally(() => { if ($("call").value.trim().toUpperCase() === c) showInfo(); });
    }
  }
}
function lookupHtml(c, r) {
  if (r.none) return "";
  if (r.noaccount) return `<div id="lkbox"><div class="meta">${esc(t("lookup.noaccount"))}</div></div>`;
  if (r.error) return `<div id="lkbox"><div class="meta">${esc(t("lookup.error", { err: r.error }))}</div></div>`;
  const cb = r.callbook, ph = cb && cb.photo && lk.photos[cb.photo];
  const img = ph && ph.startsWith("data:") ? `<img class="thumb" id="lkphoto" src="${ph}" alt="${esc(c)}" title="${esc(t("lookup.photo.open"))}">` : "";
  const geo = [[r.flag, r.dxcc].filter(Boolean).join(" "), r.cont, r.cqz ? `CQ ${r.cqz}` : "", r.ituz ? `ITU ${r.ituz}` : ""].filter(Boolean).join(" · ");
  const row = (k, v) => v ? `<tr><td>${esc(t(k))}</td><td>${esc(v)}</td></tr>` : "";
  const src = cb ? t("lookup.src.via", { src: cb.source || "callbook", acc: r.account }) : t("lookup.src.wl", { acc: r.account });
  return `<div id="lkbox">${img}<div class="sub" style="margin-bottom:4px">${esc(geo)}</div>` +
    (cb ? `<table>${row("field.name", cb.name)}${row("field.qth", cb.qth)}${row("field.grid", cb.grid)}${row("lookup.lbl.address", cb.address)}` +
      `${row("lookup.lbl.email", cb.email)}</table>` : `<div class="meta">${esc(t("lookup.nocallbook"))}</div>`) +
    (r.lotw_days !== null && r.lotw_days !== undefined ? `<div>${esc(t("lookup.lotw", { n: r.lotw_days }))}</div>` : "") +
    `<table id="lkdist"></table><div class="meta">${esc(src)}${r.cached ? " · " + esc(t("lookup.cached", { when: fmtDate(new Date(r.fetched_at)) })) : ""}</div></div>`;
}
function showPhoto(src, caption) {
  const bg = document.createElement("div");
  bg.id = "photobg"; bg.tabIndex = -1;
  bg.innerHTML = `<img src="${src}" alt="${esc(caption)}"><div>${esc(caption)} · ${esc(t("lookup.photo.close"))}</div>`;
  const prev = document.activeElement;
  const close = () => { bg.remove(); if (prev && prev.focus) prev.focus(); };
  bg.addEventListener("click", close);
  bg.addEventListener("keydown", e => { e.stopPropagation(); e.preventDefault(); if (e.key === "Escape" || e.key === "Enter" || e.key === " ") close(); });
  document.body.appendChild(bg); bg.focus();
}
// leaving the field — only when there is no result yet (with a result, rebuilding the block at click time lost a click on the photo)
$("call").addEventListener("blur", () => { if (!lk.memo[$("call").value.trim().toUpperCase()]) lookupAfter(true); });
$("info").addEventListener("click", e => {
  if (e.target.id === "lkphoto") showPhoto(e.target.src, [$("call").value.trim().toUpperCase(), (lk.memo[$("call").value.trim().toUpperCase()]?.callbook || {}).name].filter(Boolean).join(" — "));
});

// distance refreshed while typing the locator and on a location change; panel tabs (when the panel is narrow)
$("grid").addEventListener("input", () => showInfo());
for (const id of ["location", "profile"]) $(id).addEventListener("change", () => showInfo());
// map and azimuth area in the contact panel (⚙ → Map) — without it the data spans the whole panel width,
// distance and azimuth stay in the data table
const mapOn = () => localStorage.getItem("log4wave-panel-map") !== "0";
function applyMapPanel() {
  $("infowrap").classList.toggle("nomap", !mapOn()); $("infotabs").classList.toggle("nomap", !mapOn());
  if (!mapOn() && $("infowrap").classList.contains("tab-map")) setInfoTab("info");
}
function setInfoTab(tab) {
  if (tab === "spots" && (!spotsOn() || dxcCfg.place !== "tab")) tab = "map";
  if (tab === "map" && !mapOn()) tab = "info";
  $("infowrap").classList.toggle("tab-map", tab === "map");
  $("infowrap").classList.toggle("tab-spots", tab === "spots");
  if (tab === "spots") renderSpots();
  for (const b of document.querySelectorAll("#infotabs button")) b.classList.toggle("on", b.dataset.tab === tab);
  localStorage.setItem("log4wave-panel", tab);
}
$("infotabs").addEventListener("click", e => { if (e.target.dataset.tab) setInfoTab(e.target.dataset.tab); });
setTimeout(() => { applyMapPanel(); setInfoTab(["map", "spots"].includes(localStorage.getItem("log4wave-panel")) ? localStorage.getItem("log4wave-panel") : "info"); }, 0);
$("call").addEventListener("input", () => {
  const t0 = performance.now(); render(); const t1 = performance.now(); showInfo(); const t2 = performance.now();
  if (APP && t2 - t0 > 30) api("js_log", { msg: `callsign "${$("call").value}": filter ${Math.round(t1 - t0)} ms, panel ${Math.round(t2 - t1)} ms` }).catch(() => {});
  window.__lastKeyMs = [Math.round(t1 - t0), Math.round(t2 - t1)];
});

// ---------- save / clear ----------
// "Clear" button next to "Live" (before, there was only the Esc key) — same as Esc in the form
$("qclear").addEventListener("click", () => clearForm());
$("qsave").addEventListener("click", () => { save(); if ($("call").value.trim()) $("call").focus(); });
// 💾 only when there is a callsign — saving is possible (no dead buttons); visibility without a layout change
function showSaveBtn() { $("qsave").style.visibility = $("call").value.trim() ? "" : "hidden"; }
function clearForm() {
  for (const id of ["call", "name", "qth", "grid", "ref", "comment"]) $(id).value = "";
  for (const k of Object.keys(autoFilled)) autoFilled[k] = "";
  $("reftags").innerHTML = ""; $("rs").value = $("rr").value = rstLast = rstDefault();
  qsoStart = null; callAtBlur = ""; tickTime();
  render(); showInfo(); $("call").focus();
}
// mode from the radio / list → MODE and SUBMODE in ADIF
function adifMode(m) { return EMIS.get(m) || [m, ""]; }
// saving without a profile is impossible (a QSO must have a station callsign) — an explanation instead of silently doing nothing
function noProfile() {
  uiDialog({ title: t("profile.none.title"), message: t("profile.none.message"), ok: t("profile.none.settings"), cancel: t("dialog.close") })
    .then(go => { if (go) { setSec = "profiles"; openSettings(); } });
}
function save() {
  const c = $("call").value.trim().toUpperCase(); if (!c) return;
  if (!profile) { noProfile(); return; }   // the form stays filled
  const refs = parseRefs($("ref").value);
  if (refs.some(r => !r.ok)) { $("ref").focus(); $("reftags").scrollIntoView({ block: "nearest" }); return; }
  const times = qsoTimes();
  if (!times) { $("qtime").focus(); return; }   // manual time does not match the format from settings
  const [now, off] = times, base = {};
  for (const p of MAIN) base[p.toLowerCase()] = refs.filter(r => r.prog === p).map(r => r.ref).join(",");
  const sg = sigSplit(refs, $("comment").value);
  const group = extras.size ? (crypto.randomUUID ? crypto.randomUUID() : String(Date.now())) : null;   // shared QSO
  for (const [st, locId] of [[profile, locationId], ...extras]) {
    const [qm, qsm] = adifMode(mode);
    const q = { _id: nextId++, start_time: now, end_time: off, callsign: c, band: bandOf(freq), mode: qm, submode: qsm, freq, tx_pwr: power, rs: $("rs").value, rr: $("rr").value, st,
      name: $("name").value, qth: $("qth").value, grid: $("grid").value.toUpperCase(), country: "",
      ...base, sig: sg.sig, sig_info: sg.sig_info,
      comment: sg.comment, sync: $("sync").checked ? "wait" : "off", group_uuid: group, location_id: locId, operator: operator || "" };
    log.unshift(q); markFresh(q);
    if (APP) dbw("add_qso", { q: toDb(q) }).then(uuid => { q.uuid = uuid; }).catch(e => { q.sync = "err"; render(); dbError(t("db.add", { call: q.callsign, st: q.st }), e); });
    else if ($("sync").checked) setTimeout(() => { q.sync = "ok"; render(); }, 1200 + Math.random() * 1200);
  }
  log.sort((a, b) => b.start_time.localeCompare(a.start_time));   // a QSO added after the fact lands in its place
  logChanged(); clearForm();
}
// change in the database; ⏳ right away, the actual upload state from the response (e.g. "do not upload" and decisions stay)
// → Promise: true when saved (the edit dialog then moves the QSO, if asked)
function storeEdit(q) {
  if (q.sync === "ok") q.sync = "wait";
  return dbw("update_qso", { uuid: q.uuid, q: toDb(q) }).then(st => { q.sync = st; render(); return true; })
    .catch(e => { q.sync = "err"; render(); dbError(t("db.update", { call: q.callsign }), e); return false; });
}
// ---------- top bar in one row ----------
// No wrapping; when something still sticks out after the location list narrows (CSS) — wrap (.wrap) as before. Checked on
// window resize and when the width of a bar part changes (radio: CAT / manual, radio name; operator, UDP, item count appear…).
function fitTop() {
  const t = $("top"); t.classList.remove("wrap");
  if (t.scrollWidth > t.clientWidth + 1) t.classList.add("wrap");
}
addEventListener("resize", fitTop);
if (window.ResizeObserver) {
  const ro = new ResizeObserver(() => fitTop());
  for (const e of [$("radio"), ...$("profiles").children]) ro.observe(e);
}
setTimeout(fitTop, 0);
// ---------- selecting and editing entries ----------
// selection without rebuilding the table (a rebuild between clicks would break double-click)
function paintSel() { $("rows").querySelectorAll("tr").forEach(r => r.classList.toggle("sel", sel.has(Number(r.dataset.id)))); showSelBar(); }
function showSelBar() {
  if (sel.size) { const ids = new Set(log.map(q => q._id)); for (const id of [...sel]) if (!ids.has(id)) sel.delete(id); }
  $("selinfo").textContent = sel.size > 1 ? t("sel.info", { n: sel.size }) : "";
  $("bulkbtn").hidden = sel.size < 2; $("selclear").hidden = sel.size === 0;
  $("bulkbtn").textContent = t("sel.bulk", { n: sel.size });
  // only when one of the selected QSOs has somewhere to go (a button that does nothing clutters the UI;
  // also the targets' station callsigns — SQ8BWM QSOs with a target only for SQ8BWA go nowhere)
  $("udpbtn").hidden = !APP || sel.size === 0 || !udpPlan(log.filter(x => sel.has(x._id))).targets.length;
  $("udpbtn").textContent = t("sel.udp", { n: sel.size }); $("udpbtn").title = t("sel.udp.title");
  // moving (callsign, location, operator): any selection, when there is a location to move to
  const mc = moveCall();
  $("movebtn").hidden = !mc; $("movebtn").textContent = t("move.btn", { n: sel.size }); $("movebtn").title = t("ctx.move", { n: sel.size });
  $("bulkbtn").title = t("ctx.bulk", { n: sel.size });
  $("adifimpbtn").hidden = !APP;   // import — always (no selection needed); not in the browser mock-up
  // ADIF export: the selected QSOs, or the visible ones while searching the log (not while typing a callsign in the form)
  const ax = adifScope();
  $("adifbtn").hidden = !APP || !ax || !ax.qs.length;
  if (ax) { $("adifbtn").textContent = t("adif.btn", { n: ax.qs.length }); $("adifbtn").title = t(ax.kind === "sel" ? "adif.btn.title.sel" : "adif.btn.title.filter"); }
  $("dxspotbtn").hidden = !APP || sel.size !== 1 || !(typeof dxc !== "undefined" && dxc.connected);
  $("dxspotbtn").textContent = t("dxc.spot.btn"); $("dxspotbtn").title = t("dxc.spot.sel.title");
}
$("rows").addEventListener("click", e => {
  const tr = e.target.closest("tr"); if (!tr) return;
  const id = Number(tr.dataset.id);
  const ids = e.shiftKey ? visIds() : null;
  if (e.shiftKey && anchorId !== null && ids.includes(anchorId)) {
    const [a, b] = [ids.indexOf(anchorId), ids.indexOf(id)].sort((x, y) => x - y);
    if (!e.ctrlKey) sel.clear();
    ids.slice(a, b + 1).forEach(x => sel.add(x));
  } else if (e.ctrlKey) { sel.has(id) ? sel.delete(id) : sel.add(id); anchorId = id; }
  else { sel.clear(); sel.add(id); anchorId = id; }
  paintSel();
  // typed callsign fragment + plain click = picking a candidate: data from this row into the form.
  // Delayed: the transfer redraws the log, and a redraw between clicks breaks double-click (edit).
  clearTimeout(fillTimer);
  if (!e.ctrlKey && !e.shiftKey && $("call").value.trim() && e.detail === 1)
    fillTimer = setTimeout(() => fillFromRow(log.find(q => q._id === id)), 250);
});
let fillTimer = null;
function fillFromRow(q) {
  if (!q) return;
  $("call").value = q.callsign; render(); showInfo();
  // name, QTH, locator from the clicked QSO (not from the latest) — with the same protection of manual entries
  autofill({ name: q.name, qth: q.qth, grid: q.grid });
  keepForm = true; showInfo(); keepForm = false;   // distance from the clicked QSO's locator
  $("call").focus(); $("call").setSelectionRange(q.callsign.length, q.callsign.length);
}
const selectAll = () => { sel.clear(); visIds().forEach(x => sel.add(x)); paintSel(); };
const clearSel = () => { sel.clear(); paintSel(); };
$("selall").addEventListener("click", selectAll);
$("selclear").addEventListener("click", clearSel);

// ---------- moving QSOs: callsign, location, operator ----------
// One mechanism (sync::move_qsos) for the "Move…" dialog and for the edit dialog: a location of any callsign plus, optionally,
// another operator. First a dry run (reads the upload and confirmation state from Wavelog), then for real. Unsent — locally;
// sent without uploads and confirmations — to the new station first, then deleted from the old one (the same station, only
// the operator changes: deleted and sent again); with confirmations — left alone.
// someone's personal callsign (accounts without an operator): the operator of its QSOs is always the owner
const personalOwner = call => { const a = accsOf(call); return a.length && a.every(x => !x.operator) ? String(a[0].owner || call).toUpperCase() : null; };
const moveCalls = () => [...new Set([...PROFILES, ...Object.keys(LOCATIONS)])].filter(c => (LOCATIONS[c] || []).length);
const moveTargets = () => moveCalls().flatMap(c => LOCATIONS[c].map(l => ({ call: c, l })));
// operator list for a target callsign: personal — only the owner (locked); otherwise "unchanged" or one of the operators
// `empty` — label of the first option with an empty value ("unchanged" in the dialog; "—" in the edit dialog for a QSO without
// an operator); `cur` — the selected one
function fillMoveOp(selEl, call, cur, empty) {
  const owner = personalOwner(call);
  if (owner) { selEl.innerHTML = `<option value="">${esc(owner)}</option>`; selEl.disabled = true; selEl.title = t("move.op.personal", { call }); return; }
  const ops = [...new Set([...OPERATORS, ...(cur ? [cur] : [])])];
  selEl.innerHTML = (empty ? `<option value="">${esc(empty)}</option>` : "") +
    ops.map(o => `<option value="${esc(o)}"${o === cur ? " selected" : ""}>${esc(o)}</option>`).join("");
  selEl.disabled = false; selEl.title = "";
}
// the plan of a move: HTML (the dialog) or plain text (uiDialog)
function movePlan(r, html) {
  const h = html ? esc : x => x;
  const list = (title, items) => items.length ? (html ? `<b>${h(title)} (${items.length})</b>` : `${title} (${items.length}):`) + "\n" +
    items.slice(0, 8).map(x => "  " + h(x)).join("\n") + (items.length > 8 ? "\n  " + h(t("sync.r.more", { n: items.length - 8 })) : "") : "";
  return [list(t("move.local"), r.local), list(t("move.wavelog"), r.wavelog), list(t("move.same"), r.same),
    list(t("move.blocked"), r.blocked.map(b => `${b[1]} — ${b[2]}`))].filter(Boolean).join("\n\n") || h(t("move.nothing"));
}
async function moveDone(r) {
  try { await reloadFromDb(); } catch (e) { dbError(t("sync.reload.err"), e); }
  schedulePush(0);
  const parts = [r.blocked.length ? t("move.result", { done: r.done }) + "\n" + r.blocked.map(b => `${b[1]} — ${b[2]}`).join("\n") : "",
    (r.notes || []).length ? t("move.notes") + "\n" + r.notes.join("\n") : ""].filter(Boolean);
  if (parts.length) uiDialog({ title: t("move.result.title"), cancel: null, message: (r.blocked.length ? "" : t("move.result.done", { done: r.done }) + "\n\n") + parts.join("\n\n") });
}
function moveCall() { return APP && sel.size > 0 && moveTargets().length > 0; }
async function openMove() {
  if (!moveCall()) return;
  const qs = log.filter(q => sel.has(q._id)), uuids = qs.map(q => q.uuid);
  const targets = moveTargets();
  const bg = document.createElement("div");
  bg.id = "movedlg"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
  bg.innerHTML = `<div class="box" style="width:680px;display:grid;gap:6px">
    <h3 style="margin:0 0 4px">${esc(t("move.title", { n: uuids.length }))}</h3>
    <label>${esc(t("move.to"))} <select id="mv-loc">${targets.map(x => `<option value="${x.l.id}">${esc(x.call)} · ${esc(locLabel(x.l))}${x.l.active ? " ★" : ""}</option>`).join("")}</select></label>
    <label>${esc(t("op.label"))} <select id="mv-op"></select></label>
    <div class="note" id="mv-plan">${esc(t("move.checking"))}</div>
    <div style="display:flex;gap:8px;justify-content:flex-end;margin-top:6px">
      <button id="mv-cancel">${esc(t("dialog.cancel"))}</button><button id="mv-ok" style="border-color:var(--accent)" disabled>${esc(t("move.go", { n: 0 }))}</button>
    </div></div>`;
  const prev = document.activeElement;
  document.body.appendChild(bg);
  winList($("mv-loc")); winList($("mv-op"));
  // default: QSOs of one callsign — its first location other than the default ★ (typical mistake: an activation saved as
  // home); several callsigns — the active location of the first one
  const calls = [...new Set(qs.map(q => q.st))];
  const own = calls.length === 1 ? targets.filter(x => x.call === calls[0]) : [];
  $("mv-loc").value = String(((own.length > 1 ? own.find(x => !x.l.active) : null) || own[0] || targets.find(x => x.l.active) || targets[0]).l.id);
  const target = () => targets.find(x => String(x.l.id) === $("mv-loc").value);
  const fillOp = () => fillMoveOp($("mv-op"), target().call, "", t("move.op.keep"));
  fillOp();
  let gen = 0, ready = 0;
  const args = dryRun => ({ uuids, locationId: Number($("mv-loc").value), operator: $("mv-op").disabled ? null : $("mv-op").value || null, dryRun });
  const check = async () => {
    const my = ++gen; ready = 0; $("mv-ok").disabled = true; $("mv-plan").textContent = t("move.checking");
    let r;
    try { r = await api("move_qsos", args(true)); }
    catch (x) { if (my === gen) $("mv-plan").textContent = String(x); return; }
    if (my !== gen) return;
    ready = r.local.length + r.wavelog.length;
    $("mv-plan").innerHTML = movePlan(r, true);
    $("mv-ok").textContent = t("move.go", { n: ready }); $("mv-ok").disabled = !ready;
  };
  const close = () => { gen++; closeSelPop(); bg.remove(); if (prev && prev.focus) prev.focus(); };
  const go = async () => {
    if (!ready) return;
    $("mv-ok").disabled = true; $("mv-plan").textContent = t("move.working");
    let r;
    try { r = await api("move_qsos", args(false)); }
    catch (x) { $("mv-plan").textContent = String(x); return; }
    close();
    await moveDone(r);
  };
  $("mv-loc").addEventListener("change", () => { fillOp(); check(); });
  $("mv-op").addEventListener("change", check);
  $("mv-ok").addEventListener("click", go);
  $("mv-cancel").addEventListener("click", close);
  bg.addEventListener("click", e => e.stopPropagation());
  bg.addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.key === "Escape") { e.preventDefault(); close(); }
    if (e.key === "Enter" && e.target.tagName !== "BUTTON") { e.preventDefault(); go(); }
  });
  $("mv-loc").focus();
  check();
}
$("movebtn").addEventListener("click", openMove);

// ---------- ADIF export ----------
// From the selected QSOs or — with nothing selected and a search in the log — from the visible ones. Field sets: all fields,
// activation (what POTA / WWFF / SOTA / LLOTA activation logs need) and own sets of chosen fields, stored under a name.
// The file is written by the backend (adif_file.rs) to a place chosen in the system "Save as" window.
const ADIF_ACTIVATION = ["CALL", "QSO_DATE", "TIME_ON", "BAND", "FREQ", "MODE", "SUBMODE", "RST_SENT", "RST_RCVD", "TX_PWR",
  "STATION_CALLSIGN", "OPERATOR", "MY_GRIDSQUARE", "MY_POTA_REF", "MY_WWFF_REF", "MY_SOTA_REF", "MY_SIG", "MY_SIG_INFO",
  "POTA_REF", "WWFF_REF", "SOTA_REF", "SIG", "SIG_INFO"];
let adifCfg = (() => { try { return JSON.parse(localStorage.getItem("log4wave-adif-export") || "{}"); } catch (e) { return {}; } })();
const adifSave = () => localStorage.setItem("log4wave-adif-export", JSON.stringify(adifCfg));
function adifScope() {
  if (sel.size) return { qs: log.filter(q => sel.has(q._id)), kind: "sel" };
  if (hlSearch) return { qs: filtered.slice(), kind: "filter" };
  return null;
}
// file name without spaces, dates as YYYYmmdd, the export time (UTC) as YYYYmmdd-HHMM —
// "SQ8BWM@PL-0371_20261119_6-QSO_20261203-1015.adi" for one callsign, one activation reference and one day; otherwise
// the callsign (several — "log4wave") and the dates ("20260802-20261112")
function adifFileName(qs, now = new Date()) {
  const day = q => String(q.start_time || "").slice(0, 10).replace(/-/g, "");
  const calls = [...new Set(qs.map(q => String(q.st || "").toUpperCase()))];
  const ref = q => q.my_pota || q.my_wwff || q.my_sota || q.my_sig_info || "";
  const refs = [...new Set(qs.map(ref))], days = [...new Set(qs.map(day))].sort();
  const when = days.length === 1 ? days[0] : `${days[0]}-${days.at(-1)}`;
  const who = calls.length === 1 ? calls[0] : "log4wave";
  const head = calls.length === 1 && refs.length === 1 && refs[0] && days.length === 1 ? `${who}@${refs[0].toUpperCase()}` : who;
  const made = now.toISOString().slice(0, 16).replace(/[-:]/g, "").replace("T", "-");
  return `${head}_${when}_${qs.length}-QSO_${made}`.replace(/[\/\\:*?"<>|\s]+/g, "-") + ".adi";
}
async function openAdifExport() {
  const sc = adifScope(); if (!sc || !sc.qs.length) return;
  const uuids = sc.qs.map(q => q.uuid).filter(Boolean), n = uuids.length;
  // several station callsigns — optionally a separate file for each (in a folder chosen in the system window)
  const byCall = new Map();
  for (const q of sc.qs.filter(q => q.uuid)) { const c = String(q.st || "").toUpperCase(); if (!byCall.has(c)) byCall.set(c, []); byCall.get(c).push(q); }
  const calls = [...byCall.keys()].sort();
  const own = adifCfg.own || {};
  let cur = adifCfg.set && (adifCfg.set === "full" || adifCfg.set === "act" || own[adifCfg.set.slice(4)]) ? adifCfg.set : "full";
  let counts = null;   // fields of these QSOs with counts — loaded when an own set is shown
  const bg = document.createElement("div");
  bg.id = "adifdlg"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
  const opts = () => [["full", t("adif.set.full")], ["act", t("adif.set.act")], ...Object.keys(own).sort().map(k => ["own:" + k, t("adif.set.own", { name: k })]),
    ["new", t("adif.set.new")]].map(([v, l]) => `<option value="${esc(v)}">${esc(l)}</option>`).join("");
  bg.innerHTML = `<div class="box" style="width:680px;max-height:90vh;display:grid;gap:8px;grid-template-rows:auto">
    <h3 style="margin:0">${esc(t("adif.title", { n }))}</h3>
    <div class="note">${esc(sc.kind === "sel" ? t("adif.scope.sel") : t("adif.scope.filter", { s: hlSearch }))}</div>
    <div style="display:flex;gap:8px;align-items:center"><label style="flex-direction:row;align-items:center;gap:6px">${esc(t("adif.set"))}
      <select id="ax-set">${opts()}</select></label><button id="ax-del" hidden>${esc(t("adif.set.del"))}</button></div>
    <div class="note" id="ax-note"></div>
    <div id="ax-fields" hidden style="border:1px solid var(--line);padding:6px;max-height:40vh;overflow:auto">
      <div style="display:flex;gap:6px;margin-bottom:4px"><button id="ax-all">${esc(t("adif.fields.all"))}</button><button id="ax-none">${esc(t("adif.fields.none"))}</button>
        <span class="note" style="align-self:center">${esc(t("adif.fields.note"))}</span></div>
      <div id="ax-list" style="display:grid;grid-template-columns:repeat(3,1fr);gap:2px 10px;font-family:var(--font-mono)"></div></div>
    <label style="flex-direction:row;align-items:center;gap:6px"><input type="radio" name="ax-cs" value="ascii" style="width:auto"> ${esc(t("adif.cs.ascii"))}</label>
    <label style="flex-direction:row;align-items:center;gap:6px"><input type="radio" name="ax-cs" value="utf8" style="width:auto"> ${esc(t("adif.cs.utf8"))}</label>
    ${calls.length > 1 ? `<label style="flex-direction:row;align-items:center;gap:6px"><input type="checkbox" id="ax-split" style="width:auto"${adifCfg.split ? " checked" : ""}>
      ${esc(t("adif.split", { n: calls.length, calls: calls.join(", ") }))}</label>` : ""}
    <div class="note" id="ax-msg" style="color:var(--warn)"></div>
    <div style="display:flex;gap:8px;justify-content:flex-end">
      <button id="ax-cancel">${esc(t("dialog.cancel"))}</button><button id="ax-ok" style="border-color:var(--accent)">${esc(t("adif.save"))}</button></div></div>`;
  const prev = document.activeElement;
  document.body.appendChild(bg);
  bg.querySelector(`input[name=ax-cs][value=${adifCfg.utf8 ? "utf8" : "ascii"}]`).checked = true;
  const close = () => { bg.remove(); if (prev && prev.focus) prev.focus(); };
  const split = () => !!$("ax-split")?.checked;
  const okText = () => { $("ax-ok").textContent = t(split() ? "adif.save.split" : "adif.save"); };
  $("ax-split")?.addEventListener("change", () => { adifCfg.split = split(); adifSave(); okText(); });
  okText();
  const ownName = () => cur.startsWith("own:") ? cur.slice(4) : null;
  const chosen = () => cur === "full" ? null : cur === "act" ? ADIF_ACTIVATION : own[ownName()] || [];
  const drawList = () => {
    const set = new Set(own[ownName()] || []);
    const all = [...counts.map(c => c[0]), ...[...set].filter(f => !counts.some(c => c[0] === f))];
    const cnt = Object.fromEntries(counts);
    $("ax-list").innerHTML = all.map(f => `<label style="flex-direction:row;align-items:center;gap:4px;white-space:nowrap" title="${esc(f)}">
      <input type="checkbox" data-axf="${esc(f)}" style="width:auto"${set.has(f) ? " checked" : ""}> ${esc(f)} <span class="note">${cnt[f] || 0}</span></label>`).join("");
  };
  const show = async () => {
    $("ax-set").value = cur;
    $("ax-del").hidden = !ownName();
    $("ax-fields").hidden = !ownName();
    $("ax-msg").textContent = "";
    $("ax-note").textContent = cur === "full" ? t("adif.set.full.note") : cur === "act" ? t("adif.set.act.note", { fields: ADIF_ACTIVATION.join(", ") }) : "";
    if (!ownName()) return;
    if (!counts) {
      $("ax-list").textContent = t("adif.fields.loading");
      try { counts = await api("adif_fields", { uuids }); } catch (e) { $("ax-list").textContent = String(e); return; }
    }
    drawList();
  };
  const storeOwn = () => {
    own[ownName()] = [...$("ax-list").querySelectorAll("input[data-axf]:checked")].map(x => x.dataset.axf);
    adifCfg.own = own; adifSave();
  };
  $("ax-set").addEventListener("change", async () => {
    const v = $("ax-set").value;
    if (v === "new") {
      const name = ((await uiDialog({ title: t("adif.set.new.title"), input: "" })) || "").trim();
      if (name) { own[name] = own[name] || ADIF_ACTIVATION.slice(); adifCfg.own = own; adifSave(); cur = "own:" + name; $("ax-set").innerHTML = opts(); }
    } else cur = v;
    adifCfg.set = cur; adifSave(); show();
  });
  $("ax-del").addEventListener("click", async () => {
    const name = ownName(); if (!name) return;
    if (!(await uiDialog({ title: t("adif.set.del.title", { name }), ok: t("adif.set.del"), danger: true }))) return;
    delete own[name]; adifCfg.own = own; cur = "full"; adifCfg.set = cur; adifSave(); $("ax-set").innerHTML = opts(); show();
    $("ax-set").focus();   // the button had the focus and is hidden now — Esc and Enter must still reach the dialog
  });
  $("ax-list").addEventListener("change", storeOwn);
  $("ax-all").addEventListener("click", () => { $("ax-list").querySelectorAll("input[data-axf]").forEach(x => { x.checked = true; }); storeOwn(); });
  $("ax-none").addEventListener("click", () => { $("ax-list").querySelectorAll("input[data-axf]").forEach(x => { x.checked = false; }); storeOwn(); });
  bg.querySelectorAll("input[name=ax-cs]").forEach(x => x.addEventListener("change", () => { adifCfg.utf8 = x.value === "utf8" && x.checked; adifSave(); }));
  let busy = false;
  const go = async () => {
    if (busy) return;
    const fields = chosen();
    if (fields && !fields.length) { $("ax-msg").textContent = t("adif.nofields"); return; }
    busy = true; $("ax-ok").disabled = true; $("ax-msg").textContent = t("adif.saving");
    let r;
    const set = $("ax-set").selectedOptions[0]?.textContent || "";
    const now = new Date();
    const parts = calls.map(c => ({ name: adifFileName(byCall.get(c), now), uuids: byCall.get(c).map(q => q.uuid) }));
    try {
      r = split() ? await api("adif_export_split", { parts, fields, utf8: !!adifCfg.utf8, dir: adifCfg.dir || null, set })
        : await api("adif_export", { uuids, fields, utf8: !!adifCfg.utf8, name: adifFileName(sc.qs, now), dir: adifCfg.dir || null, set });
    } catch (e) { busy = false; $("ax-ok").disabled = false; $("ax-msg").textContent = t("adif.err", { err: String(e) }); return; }
    busy = false; $("ax-ok").disabled = false;
    if (!r) { $("ax-msg").textContent = ""; return; }   // the system window was cancelled — the dialog stays
    adifCfg.dir = r.dir || r.path.replace(/[\/\\][^\/\\]*$/, ""); adifSave();
    close();
    const message = r.files ? t("adif.done.split", { dir: r.dir, list: r.files.map(f => t("adif.done.file", { n: f.count, name: f.name })).join("\n") })
      : t("adif.done", { n: r.count, path: r.path });
    uiDialog({ title: t("adif.done.title"), message, cancel: null });
  };
  $("ax-ok").addEventListener("click", go);
  $("ax-cancel").addEventListener("click", close);
  bg.addEventListener("click", e => e.stopPropagation());
  bg.addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.key === "Escape") { e.preventDefault(); close(); }
    if (e.key === "Enter" && e.target.tagName !== "BUTTON" && e.target.tagName !== "SELECT") { e.preventDefault(); go(); }
  });
  $("ax-set").focus();
  show();
}
$("adifbtn").addEventListener("click", openAdifExport);

// ---------- ADIF import ----------
// A file from another program (e.g. Ham2K PoLo on a phone): first the plan from the backend (adif_import.rs — nothing is
// written), then the import. In the dialog: the station callsign for all QSOs, the location of each group of QSOs
// (existing, or a new one made from the file's locator and references), field overrides (always / only when empty /
// append), "append to comment", and whether to send to Wavelog. Every change asks the backend for a new plan.
const ADIF_IMPORT_FIELDS = ["COMMENT", "NOTES", "OPERATOR", "TX_PWR", "MY_GRIDSQUARE", "MY_POTA_REF", "MY_WWFF_REF", "MY_SOTA_REF", "MY_SIG",
  "MY_SIG_INFO", "RST_SENT", "RST_RCVD", "BAND", "MODE", "NAME", "QTH"];
async function openAdifImport() {
  if (!APP) return;
  let path;
  try { path = await api("adif_import_pick", { dir: adifCfg.importDir || null }); } catch (e) { uiDialog({ title: t("adif.imp.title", { file: "" }), message: String(e), cancel: null }); return; }
  if (!path) return;
  adifCfg.importDir = path.replace(/[\/\\][^\/\\]*$/, ""); adifSave();
  const file = path.replace(/^.*[\/\\]/, "");
  const st = { station: "", comment: "", overrides: [], locations: {}, wavelog: true };
  let plan = null, gen = 0, busy = false;
  const bg = document.createElement("div");
  bg.id = "adifimp"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
  bg.innerHTML = `<div class="box" style="width:820px;max-height:92vh;overflow:auto;display:grid;gap:8px">
    <h3 style="margin:0">${esc(t("adif.imp.title", { file }))}</h3>
    <div class="note" id="ai-sum">${esc(t("adif.imp.reading"))}</div>
    <div style="display:flex;gap:8px;align-items:center;flex-wrap:wrap">
      <label style="flex-direction:row;align-items:center;gap:6px">${esc(t("adif.imp.station"))} <select id="ai-st"></select></label>
      <label style="flex-direction:row;align-items:center;gap:6px;flex:1">${esc(t("adif.imp.comment"))} <input id="ai-comment" spellcheck="false" style="flex:1"></label></div>
    <div id="ai-groups"></div>
    <div><div class="meta">${esc(t("adif.imp.fields"))}</div><div id="ai-ov" style="display:grid;gap:4px"></div>
      <button id="ai-addov" style="margin-top:4px">${esc(t("adif.imp.fields.add"))}</button></div>
    <label style="flex-direction:row;align-items:center;gap:6px"><input type="checkbox" id="ai-wl" style="width:auto" checked> ${esc(t("adif.imp.wavelog"))}</label>
    <div class="note" id="ai-ex" style="white-space:pre-line"></div>
    <div class="note" id="ai-msg" style="color:var(--warn)"></div>
    <div style="display:flex;gap:8px;justify-content:flex-end">
      <button id="ai-cancel">${esc(t("dialog.cancel"))}</button><button id="ai-ok" style="border-color:var(--accent)" disabled>${esc(t("adif.imp.go", { n: 0 }))}</button></div></div>`;
  const prev = document.activeElement;
  document.body.appendChild(bg);
  $("ai-st").innerHTML = `<option value="">${esc(t("adif.imp.station.file"))}</option>` + PROFILES.map(p => `<option value="${esc(p)}">${esc(p)}</option>`).join("");
  const close = () => { gen++; bg.remove(); if (prev && prev.focus) prev.focus(); };
  const opts = () => ({ overrides: [...(st.station ? [{ field: "STATION_CALLSIGN", value: st.station, mode: "always" }] : []),
    ...st.overrides.filter(o => o.field && (o.value || o.mode === "always")), ...(st.comment.trim() ? [{ field: "COMMENT", value: st.comment.trim(), mode: "append" }] : [])],
    locations: st.locations, wavelog: st.wavelog });
  const list = (title, items, more) => items.length ? `${title}\n` + items.map(x => "  " + x).join("\n") + (more > items.length ? "\n  " + t("sync.r.more", { n: more - items.length }) : "") : "";
  const drawGroups = () => {
    const gs = plan.groups;
    $("ai-groups").innerHTML = !gs.length ? "" : `<div class="meta">${esc(t("adif.imp.locs"))}</div><table class="log" style="width:100%"><tbody>${gs.map((g, i) => `<tr>
      <td style="white-space:nowrap">${esc(g.callsign || "?")}</td><td>${esc([g.grid, ...g.refs].filter(Boolean).join(" · ") || "—")}</td>
      <td style="text-align:right">${g.n}</td><td><select data-aig="${i}" style="width:100%">
        ${g.matched === null ? `<option value="0">${esc(t("adif.imp.loc.new", { name: g.refs.length ? "Aktywacja " + g.refs.join(" · ") : g.grid || "bez lokatora" }))}</option>` : ""}
        ${g.choices.map(([id, n]) => `<option value="${id}">${esc(n)}${id === g.matched ? " " + esc(t("adif.imp.loc.match")) : ""}</option>`).join("")}</select></td></tr>`).join("")}</tbody></table>`;
    gs.forEach((g, i) => { bg.querySelector(`select[data-aig="${i}"]`).value = String(g.location ?? 0); });
  };
  const drawOv = () => {
    const names = [...new Set([...ADIF_IMPORT_FIELDS, ...(plan ? plan.fields.map(f => f[0]) : [])])].filter(f => !["STATION_CALLSIGN", "CALL", "QSO_DATE", "TIME_ON"].includes(f)).sort();
    $("ai-ov").innerHTML = st.overrides.map((o, i) => `<div style="display:flex;gap:6px;align-items:center">
      <select data-aio="${i}" data-k="field" style="font-family:var(--font-mono)">${names.map(n => `<option${n === o.field ? " selected" : ""}>${esc(n)}</option>`).join("")}</select>
      <input data-aio="${i}" data-k="value" value="${esc(o.value)}" spellcheck="false" style="flex:1">
      <select data-aio="${i}" data-k="mode">${["always", "empty", "append"].map(m => `<option value="${m}"${m === o.mode ? " selected" : ""}>${esc({ always: t("adif.imp.mode.always"), empty: t("adif.imp.mode.empty"), append: t("adif.imp.mode.append") }[m])}</option>`).join("")}</select>
      <button data-aiodel="${i}" title="${esc(t("adif.imp.fields.del"))}">✕</button></div>`).join("");
  };
  const draw = () => {
    const p = plan;
    const prog = [p.program, p.encoding].filter(Boolean).join(", ");
    $("ai-sum").textContent = t("adif.imp.sum", { n: p.rows, prog }) + (p.merged ? " " + t("adif.imp.merged", { n: p.merged }) : "") + "\n" +
      t("adif.imp.counts", { n: p.new, d: p.dups, e: p.errors });
    $("ai-sum").style.whiteSpace = "pre-line";
    drawGroups();
    $("ai-ex").textContent = [list(t("adif.imp.ex.new", { n: p.new }), p.ex_new, p.new), list(t("adif.imp.ex.dup", { n: p.dups }), p.ex_dup, p.dups),
      list(t("adif.imp.ex.err", { n: p.errors }), p.ex_err, p.errors)].filter(Boolean).join("\n\n");
    // nothing new — no Import button (it would do nothing); "Cancel" becomes "Close". A change of the station callsign or
    // of the fields may give new QSOs — then the button is back.
    $("ai-ok").textContent = t("adif.imp.go", { n: p.new }); $("ai-ok").disabled = !p.new || busy; $("ai-ok").hidden = !p.new;
    $("ai-cancel").textContent = t(p.new ? "dialog.cancel" : "dialog.close");
  };
  const replan = async () => {
    const my = ++gen;
    $("ai-ok").disabled = true; $("ai-msg").textContent = plan ? t("adif.imp.checking") : "";
    let p;
    try { p = await api("adif_import", { path, opts: opts(), write: false }); }
    catch (e) { if (my === gen) { $("ai-msg").textContent = String(e); if (!plan) $("ai-sum").textContent = String(e); } return; }
    if (my !== gen) return;
    const first = !plan;
    plan = p; $("ai-msg").textContent = ""; draw(); if (first) drawOv();
  };
  let timer = null;
  const later = () => { clearTimeout(timer); timer = setTimeout(replan, 350); };
  $("ai-st").addEventListener("change", () => { st.station = $("ai-st").value; st.locations = {}; replan(); });
  $("ai-comment").addEventListener("input", () => { st.comment = $("ai-comment").value; later(); });
  $("ai-wl").addEventListener("change", () => { st.wavelog = $("ai-wl").checked; });
  $("ai-groups").addEventListener("change", e => { const i = e.target.dataset.aig; if (i === undefined) return; st.locations[plan.groups[i].key] = Number(e.target.value); replan(); });
  $("ai-addov").addEventListener("click", () => { st.overrides.push({ field: "OPERATOR", value: "", mode: "empty" }); drawOv(); bg.querySelector(`input[data-aio="${st.overrides.length - 1}"]`).focus(); });
  const ovChange = e => { const i = e.target.dataset.aio; if (i === undefined) return; st.overrides[i][e.target.dataset.k] = e.target.value; st.locations = {}; later(); };
  $("ai-ov").addEventListener("input", ovChange); $("ai-ov").addEventListener("change", ovChange);
  $("ai-ov").addEventListener("click", e => { const i = e.target.dataset.aiodel; if (i === undefined) return; st.overrides.splice(Number(i), 1); drawOv(); replan(); });
  const go = async () => {
    if (!plan || !plan.new || busy) return;
    busy = true; clearTimeout(timer); gen++; $("ai-ok").disabled = true; $("ai-msg").textContent = t("adif.imp.working");
    let r;
    try { r = await api("adif_import", { path, opts: opts(), write: true }); }
    catch (e) { busy = false; $("ai-msg").textContent = t("adif.imp.err", { err: String(e) }); replan(); return; }
    close();
    try { await reloadFromDb(); } catch (e) { dbError(t("sync.reload.err"), e); }
    if (st.wavelog) schedulePush(0);
    uiDialog({ title: t("adif.imp.done.title"), cancel: null, message: t("adif.imp.done", { n: r.added, d: r.dups, e: r.errors }) +
      (r.locations_created.length ? "\n\n" + t("adif.imp.done.locs") + "\n" + r.locations_created.map(x => "  " + x).join("\n") : "") });
  };
  $("ai-ok").addEventListener("click", go);
  $("ai-cancel").addEventListener("click", close);
  bg.addEventListener("click", e => e.stopPropagation());
  bg.addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.key === "Escape") { e.preventDefault(); close(); }
  });
  $("ai-cancel").focus();
  replan();
}
$("adifimpbtn").addEventListener("click", openAdifImport);

// ---------- bulk edit ----------
// station callsign, location and operator — "Move…" (sync::move_qsos: also QSOs already in Wavelog)
const BULK_FIELDS = [["band", "field.band"], ["emis", "field.mode"], ["rs", "field.rs"],
  ["rr", "field.rr"], ["name", "field.name"], ["qth", "field.qth"], ["grid", "field.grid"], ["refs", "field.refs"], ["comment", "field.comment"]];
const APPENDABLE = ["refs", "comment"];
// plural forms by number (1 entry, 2 entries, 5 entries) — in the language files, via t(key, { n })
function showBulkFields() { const f = $("b_field").value;
  $("b_field").innerHTML = BULK_FIELDS.map(([k, l]) => `<option value="${k}">${esc(t(l))}</option>`).join(""); if (f) $("b_field").value = f; }
showBulkFields();
function bulkValueInput() {
  const f = $("b_field").value;
  $("b_valwrap").innerHTML = f === "band" ? `<select id="b_val">${bandOptions()}</select>`
    : f === "emis" ? `<select id="b_val">${modeOptions()}</select>`
    : `<input id="b_val" spellcheck="false"${f === "refs" ? ' style="text-transform:uppercase;font-family:var(--font-mono)"' : ""}>`;
  $("b_moderow").hidden = !APPENDABLE.includes(f);
  $("b_val").addEventListener("input", bulkPreview); $("b_val").addEventListener("change", bulkPreview);
  bulkPreview();
}
function bulkPreview() {
  const f = $("b_field").value, v = $("b_val").value;
  const label = t(BULK_FIELDS.find(x => x[0] === f)[1]);
  const append = APPENDABLE.includes(f) && document.querySelector('input[name="b_mode"]:checked').value === "append";
  let bad = false;
  if (f === "refs") { const rs = parseRefs(v); bad = rs.some(r => !r.ok); $("b_tags").innerHTML = rs.map(tag).join(" "); }
  else $("b_tags").innerHTML = "";
  $("b_apply").disabled = bad;
  $("b_preview").innerHTML = bad ? `<span style="color:var(--bad)">${esc(t("refs.fix"))}</span>`
    : t("bulk.preview_html", { n: sel.size, field: esc(label), op: esc(append ? t("bulk.op.append") : t("bulk.op.set")), value: esc(v) }) +
      ($("sync").checked ? esc(t("bulk.resend")) : "");
}
$("b_field").addEventListener("change", bulkValueInput);
$("bulkbox").addEventListener("change", e => { if (e.target.name === "b_mode") bulkPreview(); });
function openBulk() { if (sel.size < 2) return; $("b_title").textContent = t("bulk.title", { n: sel.size }); bulkValueInput(); $("bulkbg").hidden = false; $("b_field").focus(); }
function closeBulk() { $("bulkbg").hidden = true; $("call").focus(); }
function applyBulk() {
  if ($("b_apply").disabled) return;
  const f = $("b_field").value, v = $("b_val").value;
  const append = APPENDABLE.includes(f) && document.querySelector('input[name="b_mode"]:checked').value === "append";
  for (const q of log.filter(x => sel.has(x._id))) {
    if (f === "refs") {
      const rs = [...(append ? refsOf(q) : []), ...parseRefs(v)];
      for (const p of MAIN) q[p.toLowerCase()] = [...new Set(rs.filter(r => r.prog === p).map(r => r.ref))].join(",");
      ({ sig: q.sig, sig_info: q.sig_info, comment: q.comment } = sigSplit(rs, q.comment));
    } else if (f === "comment" && append) q.comment = [q.comment, v].filter(Boolean).join(" ");
    else if (f === "emis") [q.mode, q.submode] = adifMode(v);   // mode from the list → MODE/SUBMODE pair
    else q[f] = f === "grid" ? v.toUpperCase() : v;
    markFresh(q);
    if (APP) storeEdit(q);   // the upload state after the change comes from the database (matches Wavelog → waits; decisions and "do not upload" stay)
    else { q.sync = $("sync").checked ? "wait" : "off"; if ($("sync").checked) setTimeout(() => { q.sync = "ok"; render(); }, 1200 + Math.random() * 1500); }
  }
  logChanged(); closeBulk(); render();
}
$("bulkbtn").addEventListener("click", openBulk);
$("b_cancel").addEventListener("click", closeBulk);
$("b_apply").addEventListener("click", applyBulk);
$("bulkbg").addEventListener("keydown", e => {
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeBulk(); }
  if (e.key === "Enter" && e.target.tagName !== "BUTTON") { e.preventDefault(); e.stopPropagation(); applyBulk(); }
}, true);
$("rows").addEventListener("dblclick", e => { clearTimeout(fillTimer); const tr = e.target.closest("tr"); if (tr) openEdit(Number(tr.dataset.id)); });
$("e_band").innerHTML = bandOptions();
let editing = null;
function refsToText(q) { return refsOf(q).map(r => MAIN.includes(r.prog) ? r.ref : r.prog + ":" + r.ref).join(" "); }
function showEditTags() {
  const rs = parseRefs($("e_ref").value);
  fetchRefNames(rs, showEditTags);
  $("e_reftags").innerHTML = rs.map(tag).join("") + (rs.some(r => !r.ok) ? ` <span class="meta">— ${esc([...new Set(rs.filter(r => !r.ok).map(r => r.why))].join("; "))}</span>` : "");
}
$("e_ref").addEventListener("input", showEditTags);
// mode lists in edit: all ADIF main modes and the submodes of the selected one; a non-ADIF value stays, marked
function fillModeSelects(m, sm) {
  const mark = x => `${esc(x)} ⚠ ${esc(t("mode.nonadif"))}`;
  m = m || ""; sm = sm || "";
  $("e_mode").innerHTML = (ADIF_MAIN.has(m) || !m ? "" : `<option value="${esc(m)}" selected>${mark(m)}</option>`) +
    [...ADIF_MAIN.keys()].map(x => `<option${x === m ? " selected" : ""}>${esc(x)}</option>`).join("");
  const subs = ADIF_MAIN.get(m) || [];
  $("e_submode").innerHTML = `<option value="">—</option>` + (sm && !subs.includes(sm) ? `<option value="${esc(sm)}" selected>${mark(sm)}</option>` : "") +
    subs.map(x => `<option${x === sm ? " selected" : ""}>${esc(x)}</option>`).join("");
}
$("e_mode").addEventListener("change", () => fillModeSelects($("e_mode").value, ""));
function openEdit(id) {
  const q = log.find(x => x._id === id); if (!q) return; editing = q; sel.clear(); sel.add(id); anchorId = id;
  const on = new Date(q.start_time);
  $("e_date").value = fmtDate(on); $("e_time").value = fmtTime(on);
  $("e_timeoff").value = fmtTime(new Date(q.end_time || q.start_time));
  for (const id of ["e_date", "e_time", "e_timeoff"]) $(id).classList.remove("badval");
  const set = (id, v) => $(id).value = v ?? "";
  $("e_band").innerHTML = bandOptions(q.band);
  const fix = adifFix(q.mode, q.submode);   // old name (e.g. PSK31 as MODE) → proposed ADIF pair
  fillModeSelects(fix ? fix[0] : q.mode, fix ? fix[1] : q.submode);
  set("e_call", q.callsign);
  set("e_freq", q.freq ? Number(q.freq).toFixed(4) : ""); set("e_rs", q.rs); set("e_rr", q.rr);
  // callsign → location → operator: a change goes through the move (sync::move_qsos — also for QSOs already in Wavelog)
  $("e_st").innerHTML = [...new Set([...(APP ? moveCalls() : PROFILES), q.st])].map(p => `<option${p === q.st ? " selected" : ""}>${esc(p)}</option>`).join("");
  fillEditLoc(q.st);
  set("e_name", q.name); set("e_qth", q.qth); set("e_grid", q.grid); set("e_ref", refsToText(q)); set("e_comment", q.comment);
  showEditTags(); $("e_note").textContent = fix ? t("edit.modefixed", { old: q.mode, mode: fix.filter(Boolean).join("/") }) : "";
  $("editbg").hidden = false; $("e_call").focus();
}
// locations of the chosen callsign: the QSO's own callsign — its current location (none matching — an extra first entry
// "no change"); another callsign — its default ★. Operator as in the "Move…" dialog (personal callsign — the owner, locked).
function fillEditLoc(call) {
  const q = editing, list = LOCATIONS[call] || [], own = q && q.st === call;
  const cur = own ? qsoLoc(q) : null;
  const none = own && !cur ? `<option value="">${esc(t("edit.loc.nomatch", { text: qsoLocText(q) || t("loc.col.unknown") }))}</option>` : "";
  $("e_loc").innerHTML = none + list.map(l => `<option value="${l.id}">${esc(locLabel(l))}${l.active ? " ★" : ""}</option>`).join("");
  $("e_loc").value = cur ? String(cur.id) : none ? "" : String((list.find(l => l.active) || list[0] || { id: "" }).id);
  const op = String(q?.operator || "").toUpperCase();
  fillMoveOp($("e_op"), call, op, op ? null : "—");
}
$("e_st").addEventListener("change", () => fillEditLoc($("e_st").value));
// after saving the other fields: the move to another callsign / location / operator — a plan to confirm when the QSO is
// in Wavelog (it goes to another account or is deleted and sent again), at once when it is only here
async function editMove(q, to) {
  const args = dryRun => ({ uuids: [q.uuid], locationId: to.locationId, operator: to.operator, dryRun });
  let r;
  try { r = await api("move_qsos", args(true)); }
  catch (x) { uiDialog({ title: t("edit.move.title"), message: String(x), cancel: null }); return; }
  const n = r.local.length + r.wavelog.length;
  if (!n) { if (r.blocked.length) uiDialog({ title: t("edit.move.title"), message: movePlan(r, false), cancel: null }); return; }
  if (r.wavelog.length && !await uiDialog({ title: t("edit.move.title"), message: movePlan(r, false), ok: t("move.go", { n }) })) return;
  try { r = await api("move_qsos", args(false)); }
  catch (x) { uiDialog({ title: t("edit.move.title"), message: String(x), cancel: null }); return; }
  await moveDone(r);
}
function closeEdit() { $("editbg").hidden = true; editing = null; render(); $("call").focus(); }
function saveEdit() {
  const q = editing; if (!q) return;
  const refs = parseRefs($("e_ref").value);
  if (refs.some(r => !r.ok)) { $("e_note").textContent = t("refs.fix"); $("e_ref").focus(); return; }
  const times = parseOnOff($("e_date").value, $("e_time").value, $("e_timeoff").value);
  for (const id of ["e_date", "e_time", "e_timeoff"]) $(id).classList.toggle("badval", !times);
  if (!times) { $("e_note").textContent = t("edit.badtime", { fmt: fullMode() ? patterns().date : patterns().date + " " + patterns().time }); $("e_time").focus(); return; }
  const [on, off] = times;
  q.start_time = on.toISOString(); q.end_time = off.toISOString();
  q.callsign = $("e_call").value.trim().toUpperCase(); q.band = $("e_band").value;
  q.mode = $("e_mode").value; q.submode = $("e_submode").value;
  q.freq = parseFloat($("e_freq").value.replace(",", ".")) || q.freq;
  q.rs = $("e_rs").value; q.rr = $("e_rr").value;
  // callsign, location, operator — the move after saving (the station callsign stays until then)
  const st = $("e_st").value, locSel = $("e_loc").value, opSel = $("e_op").disabled ? null : $("e_op").value;
  if (st !== q.st && !locSel) { $("e_note").textContent = t("edit.move.pick", { call: st }); $("e_loc").focus(); return; }
  const moveTo = locSel && (st !== q.st || Number(locSel) !== qsoLoc(q)?.id || (opSel !== null && opSel !== String(q.operator || "").toUpperCase()))
    ? { locationId: Number(locSel), operator: opSel || null } : null;
  if (!APP) q.st = st;
  q.name = $("e_name").value; q.qth = $("e_qth").value; q.grid = $("e_grid").value.toUpperCase(); q.comment = $("e_comment").value;
  for (const p of MAIN) q[p.toLowerCase()] = refs.filter(r => r.prog === p).map(r => r.ref).join(",");
  ({ sig: q.sig, sig_info: q.sig_info, comment: q.comment } = sigSplit(refs, q.comment));
  markFresh(q); q._cu = q._base = undefined;
  if (APP) { const w = storeEdit(q); if (moveTo) w.then(ok => { if (ok) editMove(q, moveTo); }); }
  else { q.sync = $("sync").checked ? "wait" : "off"; if ($("sync").checked) setTimeout(() => { q.sync = "ok"; render(); }, 1200 + Math.random() * 1200); }
  log.sort((a, b) => b.start_time.localeCompare(a.start_time));
  logChanged(); closeEdit();
}
async function deleteQso(id) {
  const q = log.find(x => x._id === id); if (!q) return;
  if (!await uiDialog({ title: t("qso.delete.title"), ok: t("qso.delete.ok"), danger: true,
        message: `${q.callsign} — ${(fmtDate(new Date(q.start_time)) + " " + fmtTime(new Date(q.start_time))).trim()} UTC (${q.st})` +
                 ($("sync").checked ? "\n" + t("qso.delete.wavelog") : "") })) return;
  if (APP) dbw("delete_qsos", { uuids: [q.uuid] }).catch(e => dbError(t("db.delete", { call: q.callsign }), e));
  log = log.filter(x => x._id !== id); logChanged(); sel.delete(id); $("editbg").hidden = true; editing = null; render(); $("call").focus();
}
// ---------- right-click menu (the default WebKit menu — Back/Reload/Inspect — is useless, and "Reload"
// wipes an unsaved form). On a QSO in the log: logger actions (only those that work right now); in text fields
// the system edit menu (Cut / Copy / Paste); elsewhere — no menu.
function copyText(s) {
  const ta = document.createElement("textarea"); ta.value = s; ta.style.cssText = "position:fixed;left:-9999px";
  document.body.appendChild(ta); ta.select(); try { document.execCommand("copy"); } finally { ta.remove(); }
}
const qsoLine = q => [fmtDate(new Date(q.start_time)), fmtTime(new Date(q.start_time)), q.callsign, q.band, q.submode ? `${q.mode}/${q.submode}` : q.mode,
  q.freq ? Number(q.freq).toFixed(3) : "", `${q.rs}/${q.rr}`, q.st].join("\t");
const openUrl = url => (APP ? api("open_url", { url }) : Promise.resolve(window.open(url, "_blank"))).catch(e => uiDialog({ title: t("ctx.open.err"), message: String(e), cancel: null }));
function ctxMenu(x, y, items) {
  $("ctxmenu")?.remove();
  const m = document.createElement("div"); m.id = "ctxmenu";
  // [label, null] — a heading row, not clickable (e.g. "Knob step" above its values)
  m.innerHTML = items.map((it, i) => it === "-" ? "<hr>" : !it[1] ? `<div class="hdr">${esc(it[0])}</div>` : `<div data-i="${i}"${it[2] ? ' class="danger"' : ""}>${esc(it[0])}</div>`).join("");
  document.body.appendChild(m);
  const r = m.getBoundingClientRect();
  m.style.left = Math.min(x, innerWidth - r.width - 4) + "px"; m.style.top = Math.min(y, innerHeight - r.height - 4) + "px";
  const close = () => { m.remove(); document.removeEventListener("mousedown", out, true); document.removeEventListener("keydown", key, true); };
  const out = e => { if (!m.contains(e.target)) close(); };
  const key = e => { if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); } };
  m.addEventListener("click", e => { const i = e.target.dataset.i; if (i !== undefined) { close(); items[i][1](); } });
  setTimeout(() => { document.addEventListener("mousedown", out, true); document.addEventListener("keydown", key, true); }, 0);
}
document.addEventListener("contextmenu", e => {
  if (e.target.closest("#head")) { e.preventDefault(); openColsMenu(e.clientX, e.clientY); return; }
  if (e.target.closest("#map.osm")) { e.preventDefault(); openMapMenu(e.clientX, e.clientY); return; }
  if (e.target.closest("#radio") && !e.target.closest("input")) { e.preventDefault(); radioBarMenu(e.clientX, e.clientY); return; }   // frequency being typed — the system menu
  if (e.target.closest("#spots")) {   // spot list: sources (selectable in the menu and in the right-click menu)
    e.preventDefault();
    const cl = dxcCfg.host ? [(dxcCfg.enabled ? "✓ " : "   ") + t("dxc.menu.cluster", { server: `${dxcCfg.host}:${dxcCfg.port}` }), () => setCluster(!dxcCfg.enabled)]
      : ["   " + t("dxc.menu.cluster.setup"), () => { setSec = "dxc"; openSettings(); }];   // no server — the switch would do nothing
    ctxMenu(e.clientX, e.clientY, [cl, ...SPOT_SOURCES.map(([k, n]) => [(dxcCfg.sources[k] ? "✓ " : "   ") + t("dxc.src.menu", { src: n }), () => setSpotSource(k, !dxcCfg.sources[k])]),
      "-", [t("dxc.menu.hide"), () => setSpotsWindow(false)], [t("dxc.src.settings"), () => { setSec = "dxc"; openSettings(); }]]);
    return;
  }
  const tr = e.target.closest("#rows tr");
  if (!tr) {
    const ed = e.target.closest("input, textarea");
    if (ed && !ed.disabled && !ed.readOnly && !["checkbox", "radio", "button"].includes(ed.type)) return;   // system Cut / Copy / Paste
    e.preventDefault(); return;
  }
  e.preventDefault();
  const id = Number(tr.dataset.id);
  if (!sel.has(id)) { sel.clear(); sel.add(id); anchorId = id; paintSel(); }
  const qs = log.filter(q => sel.has(q._id)), n = qs.length, one = n === 1 ? qs[0] : null;
  const items = [];
  if (one) items.push([t("ctx.edit"), () => openEdit(one._id)]);
  else items.push([t("ctx.bulk", { n }), openBulk]);
  if (!$("movebtn").hidden) items.push([t("ctx.move", { n }), openMove]);
  if (!$("udpbtn").hidden) items.push([t("ctx.udp", { n }), () => $("udpbtn").click()]);
  if (APP) items.push([t("ctx.adif", { n }), openAdifExport]);
  if (APP) items.push([t("ctx.adif.import"), openAdifImport]);
  if (!$("dxspotbtn").hidden) items.push([t("ctx.spot"), () => $("dxspotbtn").click()]);
  items.push("-");
  items.push([one ? t("ctx.copy.call", { call: one.callsign }) : t("ctx.copy.calls", { n }), () => copyText(qs.map(q => q.callsign).join("\n"))]);
  items.push([t("ctx.copy.rows", { n }), () => copyText(qs.map(qsoLine).join("\n"))]);
  if (one) {
    const c = encodeURIComponent(one.callsign.toUpperCase());
    items.push("-", [t("ctx.qrz", { call: one.callsign }), () => openUrl(`https://www.qrz.com/db/${c}`)],
               [t("ctx.hamqth", { call: one.callsign }), () => openUrl(`https://www.hamqth.com/${c}`)]);
  }
  items.push("-", [one ? t("ctx.delete") : t("ctx.delete.n", { n }), deleteSelected, true]);
  ctxMenu(e.clientX, e.clientY, items);
});

async function deleteSelected() {
  if (sel.size === 1) return deleteQso([...sel][0]);
  if (!await uiDialog({ title: t("qso.delete.selected.title", { n: sel.size }),
        ok: t("qso.delete.ok"), danger: true, message: $("sync").checked ? t("qso.delete.selected.wavelog") : "" })) return;
  if (APP) dbw("delete_qsos", { uuids: log.filter(x => sel.has(x._id)).map(x => x.uuid) }).catch(e => dbError(t("db.deleteSel"), e));
  log = log.filter(x => !sel.has(x._id)); logChanged(); sel.clear(); render(); $("call").focus();
}
$("e_save").addEventListener("click", saveEdit);
$("e_cancel").addEventListener("click", closeEdit);
$("e_del").addEventListener("click", () => editing && deleteQso(editing._id));
$("editbg").addEventListener("keydown", e => {
  if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); closeEdit(); }
  if (e.key === "Enter" && e.target.tagName !== "BUTTON") { e.preventDefault(); e.stopPropagation(); saveEdit(); }
}, true);

// ---------- settings: language, date and time format ----------
// ---------- settings: separate window with sections ----------
const SET_SECTIONS = [["general", "settings.sec.general"], ["bands", "settings.sec.bands"], ["modes", "settings.sec.modes"],
  ["profiles", "settings.sec.profiles"], ["cat", "settings.sec.cat"], ["udp", "settings.sec.udp"], ["wavelog", "settings.sec.wavelog"],
  ["map", "settings.sec.map"], ["lookup", "settings.sec.lookup"], ["dxc", "settings.sec.dxc"],
  // a separate tab: About — version, author, licence, log file
  ["about", "settings.sec.about"]];
let setSec = "general", accounts = null, modeFilter = "";
// ---------- appearance: UI size and fonts ----------
// Size = zoom of the whole view in the app (like Ctrl + in a browser): fonts, spacing and columns grow together,
// and the minimum window grows in the same proportion — the layout in page units stays the same (≥ 1200 × 600), nothing
// overlaps. In the mock-up (browser) only saved — zoom with Ctrl +.
let uiZoom = Number(localStorage.getItem("log4wave-zoom")) || 100;
let fonts = JSON.parse(localStorage.getItem("log4wave-fonts") || "{}");
const fontFamilies = { all: [], mono: [] };   // from the system (app); in the mock-up the list is empty — type a name
// defaults as in index.html (:root and the read before painting) — Linux: Noto/DejaVu; Windows: Segoe UI/Consolas; macOS: Helvetica Neue/Menlo
const FONT_UI_DEF = '"Noto Sans", "DejaVu Sans", "Segoe UI", "Helvetica Neue", sans-serif', FONT_MONO_DEF = '"DejaVu Sans Mono", Consolas, Menlo, monospace';
// name of the default font the window actually uses (the first in the list present on the system) — for the hint in settings
const fontDefName = def => def.split(",").map(n => n.trim().replace(/"/g, "")).find(n => !/^(sans-serif|monospace)$/.test(n) && fontAvailable(n)) || def.split(",").pop().trim();
// whether a font is on the system: text width in it and in the fallback font — the same for both fallbacks = missing
function fontAvailable(name) {
  if (!name) return true;
  const c = fontAvailable.c || (fontAvailable.c = document.createElement("canvas").getContext("2d")), s = "mmmmmmmmmmlli1WQ@#ĄŻ";
  const w = f => { c.font = "40px " + f; return c.measureText(s).width; };
  return ["monospace", "serif"].some(fb => w(`"${name}", ${fb}`) !== w(fb));
}
function fontNote() {
  const bad = [fonts.ui, fonts.mono].filter(f => f && !fontAvailable(f));
  return bad.length ? t("settings.font.missing", { names: bad.join(", ") }) : t("settings.font.note");
}
function applyFonts() {
  const q = n => '"' + String(n).replace(/["\\]/g, "") + '"', root = document.documentElement.style;
  root.setProperty("--font-ui", fonts.ui ? q(fonts.ui) + ", " + FONT_UI_DEF : FONT_UI_DEF);
  root.setProperty("--font-mono", fonts.mono ? q(fonts.mono) + ", " + FONT_MONO_DEF : FONT_MONO_DEF);
  localStorage.setItem("log4wave-fonts", JSON.stringify(fonts));
  widths = { ...defaultWidths(), ...customW }; showHead(); render(); showInfo();   // date and time widths depend on the font
}
function applyZoom() {
  localStorage.setItem("log4wave-zoom", String(uiZoom));
  // after the zoom is applied the default widths are recomputed: WebKit snaps glyphs to screen pixels, so the text
  // at 130% is not exactly 1.3 × wider than at 100% (the date in the log got cut off)
  if (APP) api("set_ui_zoom", { zoom: uiZoom / 100 })
    .then(() => setTimeout(() => { widths = { ...defaultWidths(), ...customW }; showHead(); renderWindow(); }, 50))
    .catch(e => api("js_log", { msg: "zoom: " + e }).catch(() => {}));
}
if (APP && uiZoom !== 100) applyZoom();
// diagnostics: fonts actually resolved by the page engine (WebKit can silently drop a declaration)
if (APP) api("js_log", { msg: `fonts: text ${getComputedStyle(document.body).fontFamily} | callsign ${getComputedStyle($("call")).fontFamily} ${getComputedStyle($("call")).fontSize} | --font-mono=${getComputedStyle(document.documentElement).getPropertyValue("--font-mono")}` }).catch(() => {});
if (APP) api("list_fonts").then(f => { fontFamilies.all = f.all; fontFamilies.mono = f.mono; if (!$("setbg").hidden && setSec === "general") showSettings(); }).catch(() => {});
const plan = (key, step) => `<div class="plan"><b>${esc(step ? t("settings.plan.step", { n: step }) : t("settings.plan.later"))}</b> ${esc(t(key))}</div>`;
const fld = (label, html) => `<label>${esc(t(label))} ${html}</label>`;
// Settings → Wavelog: accounts as cards grouped by operator (a table did not fit — the window would have had to be
// wider or the elements organised differently). Operator as on the bar: club token — the "Operator" field, personal — the owner.
function wlCardsHtml() {
  const groups = new Map();
  for (const a of accounts) { const op = accOp(a) || "—"; if (!groups.has(op)) groups.set(op, []); groups.get(op).push(a); }
  const order = [...groups.keys()].sort((x, y) => (OPERATORS.indexOf(x) + 1 || 1e6) - (OPERATORS.indexOf(y) + 1 || 1e6) || x.localeCompare(y));
  const mini = 'style="padding:0 5px;font-size:11px"';
  const card = a => {
    const r = a.last_result ? JSON.parse(a.last_result) : null;
    const kind = a.operator ? t("settings.wl.kind.club", { owner: a.owner }) : t("settings.wl.kind.personal", { owner: a.owner });
    return `<div class="wlcard" data-acc="${a.id}">
      <div class="wlhead"><b>${esc(a.name)}</b> <button data-wl-name="${a.id}" ${mini} title="${esc(t("settings.wl.name.title"))}">✎</button>
        <span class="meta">${esc(kind)}${a.operator ? ` · ${esc(t("settings.wl.op", { op: a.operator }))}` : ""} <button data-wl-op="${a.id}" ${mini} title="${esc(t("settings.wl.op.title"))}">✎</button></span></div>
      <div class="meta">${esc(a.base_url)}</div>
      <div class="meta">${esc(stationsLabel(a))} <button data-wl-st="${a.id}" ${mini}>${esc(t("settings.wl.st.btn"))}…</button></div>
      <div class="wlfoot"><span class="meta">${esc(t("settings.wl.last"))}: ${esc(a.last_sync ? whenUtc(a.last_sync) : t("settings.wl.never"))}${r ? " · " + esc(t("settings.wl.summary", { n: r.remote_total, err: r.errors })) : ""}</span>
        <span class="wlbtns"><button data-wl-sync="${a.id}"${sync.running ? " disabled" : ""}>${esc(t(a.last_sync ? "settings.wl.sync" : "settings.wl.first"))}</button>` +
        (a.last_sync ? ` <button data-wl-dry="${a.id}"${sync.running ? " disabled" : ""}>${esc(t("settings.wl.dry"))}</button>` : "") +
        ` <button data-wl-token="${a.id}" title="${esc(t("settings.wl.token.title"))}">🔑 ${esc(t("settings.wl.token.btn"))}</button>` +
        ` <button data-wl-del="${a.id}" style="border-color:var(--bad);color:var(--bad)" title="${esc(t("settings.wl.del.ok"))}">✕</button></span></div></div>`;
  };
  return order.map(op => `<div class="wlgroup"><div class="wlop">${esc(t("settings.wl.group", { op }))}</div>${groups.get(op).map(card).join("")}</div>`).join("");
}
function showSettings() {
  $("setnav").innerHTML = SET_SECTIONS.map(([k, label]) => `<button data-sec="${k}" class="${k === setSec ? "on" : ""}">${esc(t(label))}</button>`).join("");
  const P = patterns(), now = new Date();
  const S = {
    general: () => `<h4>${esc(t("settings.sec.general"))}</h4>
    <label>${esc(t("settings.lang"))} <select id="langsel">${i18nLangs().map(([k, n]) => `<option value="${k}"${k === LANG ? " selected" : ""}>${esc(n)}</option>`).join("")}</select></label>
    <div style="margin-top:10px"><b>${esc(t("settings.look.head"))}</b></div>
    <label>${esc(t("settings.zoom"))} <select id="uizoom">${[80, 90, 100, 110, 120, 130, 140, 150].map(z => `<option value="${z}"${z === uiZoom ? " selected" : ""}>${z}%</option>`).join("")}</select></label>
    ${APP ? "" : `<div class="note">${esc(t("settings.zoom.mock"))}</div>`}
    <label>${esc(t("settings.font.ui"))} <input id="fontui" list="fontlist" value="${esc(fonts.ui || "")}" placeholder="${esc(t("settings.font.default", { name: fontDefName(FONT_UI_DEF) }))}" spellcheck="false"></label>
    <label>${esc(t("settings.font.mono"))} <input id="fontmono" list="monolist" value="${esc(fonts.mono || "")}" placeholder="${esc(t("settings.font.default", { name: fontDefName(FONT_MONO_DEF) }))}" spellcheck="false"></label>
    <datalist id="fontlist">${fontFamilies.all.map(f => `<option value="${esc(f)}">`).join("")}</datalist>
    <datalist id="monolist">${fontFamilies.mono.map(f => `<option value="${esc(f)}">`).join("")}</datalist>
    <div class="note" id="fontnote">${esc(fontNote())}</div>
    <div style="margin-top:10px"><b>${esc(t("settings.dt.head"))}</b> <span class="meta">${esc(t("settings.dt.utc"))}</span></div>
    <label>${esc(t("settings.dt.format"))} <select id="dtpreset">${Object.entries(DT_PRESETS).map(([k, v]) => `<option value="${k}"${k === dtCfg.preset ? " selected" : ""}>${esc(t(v.label))}</option>`).join("")}</select></label>
    ${dtCfg.preset === "custom" ? `<label>${esc(t("settings.dt.datepat"))} <input id="dtdate" value="${esc(dtCfg.date)}" spellcheck="false" style="font-family:var(--font-mono)"></label>
      <label>${esc(t("settings.dt.timepat"))} <input id="dttime" value="${esc(dtCfg.time)}" spellcheck="false" style="font-family:var(--font-mono)"></label>
      <div class="legend">${t("settings.dt.legend_html")}</div>` : ""}
    ${dtCfg.preset === "system" ? `<div class="legend">${esc(t(APP ? "settings.dt.system.app" : "settings.dt.system", { locale: sysLocale(), date: P.date, time: P.time }))}</div>` : ""}
    <div class="pv">${esc(t("settings.dt.now", { now: strftime(now, P.date) + (P.time ? " " + strftime(now, P.time) : "") }))}</div>` + sigOrderHtml() + backupsHtml(),
    about: () => aboutHtml(),
    bands: () => `<h4>${esc(t("settings.sec.bands"))}</h4><div class="note">${esc(t("settings.bands.note"))}</div>
      <div class="chk">${BANDS.map(b => `<label><input type="checkbox" data-band="${b[2]}"${usedBands.has(b[2]) ? " checked" : ""}> ${b[2]}</label>`).join("")}</div>`,
    modes: () => `<h4>${esc(t("settings.sec.modes"))}</h4>
      <fieldset><legend>${esc(t("settings.rst.legend"))}</legend><div class="note">${esc(t("settings.rst.note"))}</div>
      <table class="st rst"><tr><th>${esc(t("settings.rst.mode"))}</th><th>${esc(t("settings.rst.hf"))}</th><th>${esc(t("settings.rst.vhf"))}</th></tr>` +
      RST_GROUPS.map(g => `<tr><td>${esc(g[0] === "mfsk" ? "MFSK (FT4, Q65, JS8…)" : g[0] === "other" ? t("settings.rst.other") : g[1].join(", "))}</td>` +
        [0, 1].map(i => `<td><input class="rst" data-rst="${g[0]}|${i}" value="${esc(rstOf(g)[i])}" spellcheck="false"></td>`).join("") + `</tr>`).join("") +
      `</table><div style="margin-top:6px"><button id="rstreset">${esc(t("settings.rst.reset"))}</button></div></fieldset>
      <div class="note">${esc(t("settings.modes.note", { v: window.ADIF_MODES.version }))}</div>
      <input id="modefilter" placeholder="${esc(t("settings.modes.filter"))}" spellcheck="false" value="${esc(modeFilter)}">` +
      window.ADIF_MODES.modes.map(([m, subs]) => { const box = x => `<label><input type="checkbox" data-mode="${esc(x)}"${usedModes.has(x) ? " checked" : ""}> ${esc(x)}</label>`;
        const hit = !modeFilter || [m, ...subs].some(x => x.includes(modeFilter.toUpperCase()));
        return `<div class="mrow" data-m="${esc(m)}"${hit ? "" : " hidden"}>${box(m)}<div class="chk">${subs.map(box).join("")}</div></div>`; }).join(""),
    profiles: () => `<h4>${esc(t("settings.sec.profiles"))}</h4><div style="margin:4px 0 8px"><button id="locnew2">${esc(t("loc.new"))}</button></div>
      <table class="st"><tr><th>${esc(t("settings.prof.call"))}</th><th>${esc(t("settings.prof.loc"))}</th><th>${esc(t("field.grid"))}</th><th>${esc(t("field.refs"))}</th><th style="text-align:right">QSO</th><th>Wavelog</th></tr>` +
      (PROFILES.length ? "" : `<tr><td colspan="6" class="note">${esc(t("settings.prof.none"))}</td></tr>`) +
      PROFILES.map(pr => (LOCATIONS[pr] || []).map((l, i) => `<tr><td>${i ? "" : `<b>${esc(pr)}</b>`}</td><td><button class="mini" data-locedit="${l.id}" data-call="${esc(pr)}" title="${esc(t("loc.edit"))}">✎</button> ${esc(locLabel(l))}${l.active ? " ★" : ""}</td><td>${esc(l.grid)}</td><td>${(l.refs || []).map(([p, r]) => tag({ prog: p, ref: r, ok: true })).join(" ")}</td>` +
        `<td class="meta" style="text-align:right" title="${esc(t("settings.prof.qsos.title"))}">${l.qsos == null ? "" : esc(Number(l.qsos).toLocaleString(LANG))}</td>` +
        `<td class="meta"${l.note ? ` title="${esc(l.note)}" style="color:var(--warn)"` : ""}>${esc(locWlState(l))}${(n => n.length ? `<br><small>${esc(n.join(", "))}</small>` : "")(locWlAccounts(l))}</td></tr>`).join("")).join("") +
      `</table>` + opAssignHtml() + plan("settings.prof.plan"),
    cat: () => `<h4>${esc(t("settings.sec.cat"))}</h4><fieldset${APP ? "" : " disabled"}><legend>${esc(t("settings.cat.legend"))}</legend>
      ${fld("settings.cat.source", `<select id="catsrc">${[["rigctld", "rigctld (Hamlib NET)"], ["usb", t("settings.cat.usb")], ["manual", t("settings.cat.manual")]]
        .map(([v, l]) => `<option value="${v}"${catSrc() === v ? " selected" : ""}>${esc(l)}</option>`).join("")}</select>`)}
      <div class="row2" id="catnet"${catSrc() === "usb" ? " hidden" : ""}>${fld("settings.cat.host", `<input id="cathost" value="${esc(catCfg.host)}" spellcheck="false">`)}${fld("settings.cat.port", `<input id="catport" value="${esc(catCfg.port)}">`)}</div>
      <div id="catusb"${catSrc() === "usb" ? "" : " hidden"}>
        ${fld("settings.cat.model", `<input id="catmodel" list="catmodels" value="${esc(catModelLabel(catCfg.model))}" placeholder="${esc(t("settings.cat.model.ph"))}" spellcheck="false"><datalist id="catmodels">${catModels.list.map(m => `<option value="${esc(catModelLabel(m.id))}">`).join("")}</datalist>`)}
        <div class="row2">${fld("settings.cat.serial", `<span style="display:flex;gap:4px"><input id="catserial" list="catports" value="${esc(catCfg.serial)}" placeholder="${esc(CAT_OS_KEYS[OS].ph)}" spellcheck="false" style="font-family:var(--font-mono)"><button id="catportsref" title="${esc(t("settings.cat.serial.refresh"))}">↻</button></span><datalist id="catports">${catPorts.map(p => `<option value="${esc(p.port)}" label="${esc(p.name || p.port)}">`).join("")}</datalist>`)}
        ${fld("settings.cat.baud", `<select id="catbaud">${[0, 4800, 9600, 19200, 38400, 57600, 115200].map(b => `<option value="${b}"${(catCfg.baud || 0) === b ? " selected" : ""}>${b ? b : esc(t("settings.cat.baud.default"))}</option>`).join("")}</select>`)}</div>
        <div class="note" id="catportsnote">${esc(catPortsNote())}</div>
        <div class="note" id="catusbnote">${esc(catUsbNote())}</div></div>
      <div class="row2">${fld("settings.cat.poll", `<input id="catpoll" value="${esc(catCfg.poll_ms)}">`)}${fld("settings.cat.tune", `<input id="cattune" value="${esc(catCfg.tune_ms)}" title="${esc(t("settings.cat.tune.title"))}">`)}</div>
      <label style="flex-direction:row;gap:6px;color:var(--text);margin-top:6px"><input type="checkbox" id="catclockon" style="width:auto"${catCfg.set_clock ? " checked" : ""}> ${esc(t("settings.cat.clock"))}</label>
      ${fld("settings.cat.clockmode", `<select id="catclockmode"><option value="local"${catCfg.clock_mode !== "utc" ? " selected" : ""}>${esc(t("settings.cat.clockmode.local"))}</option><option value="utc"${catCfg.clock_mode === "utc" ? " selected" : ""}>${esc(t("settings.cat.clockmode.utc"))}</option></select>`)}
      <div class="note">${esc(t("settings.cat.clock.note"))}</div>${catClockHtml()}
      <div style="margin-top:6px"><button id="catapply">${esc(t("settings.cat.apply"))}</button></div>
      <div class="note" id="catstatus" style="color:var(${catStatus()[0]})">${esc(catStatus()[1])}</div></fieldset>
      <fieldset${APP ? "" : " disabled"}><legend>${esc(t("settings.knob.legend"))}</legend>
      <label style="flex-direction:row;gap:6px;color:var(--text)"><input type="checkbox" id="knobon" style="width:auto"${knobCfg.enabled ? " checked" : ""}> ${esc(t("settings.knob.enabled"))}</label>
      ${fld("settings.knob.path", `<input id="knobpath" value="${esc(knobCfg.path)}" spellcheck="false" style="font-family:var(--font-mono)">`)}
      <div style="margin-top:6px"><button id="knobapply">${esc(t("settings.cat.apply"))}</button></div>
      <div class="note" id="knobstatus" style="color:var(${knobStatus()[0]})">${esc(knobStatus()[1])}</div>
      <div class="note">${esc(t("settings.knob.note"))}</div></fieldset>
      <fieldset${APP ? "" : " disabled"}><legend>${esc(t("settings.ptt.legend"))}</legend>
      <div class="row2">${fld("settings.ptt.press", `<select id="pttpress"><option value="none">${esc(t("settings.ptt.none"))}</option><option value="step"${knobCfg.press === "step" ? " selected" : ""}>${esc(t("settings.ptt.step"))}</option><option value="ptt"${knobCfg.press === "ptt" ? " selected" : ""}>${esc(t("settings.ptt.ptt"))}</option></select>`)}
      ${fld("settings.ptt.bar", `<select id="pttbar"><option value="none">${esc(t("settings.ptt.none"))}</option><option value="ptt"${knobCfg.barClick === "ptt" ? " selected" : ""}>${esc(t("settings.ptt.ptt"))}</option></select>`)}</div>
      ${fld("settings.ptt.max", `<input id="pttmax" value="${esc(catCfg.ptt_max_s)}" style="width:90px">`)}
      <div style="margin-top:6px"><button id="pttapply">${esc(t("settings.cat.apply"))}</button></div>
      <div class="note">${esc(t("settings.ptt.note"))}</div></fieldset>
      <div class="note">${esc(t("settings.cat.note"))}</div>`,
    udp: () => `<h4>${esc(t("settings.sec.udp"))}</h4><fieldset${APP ? "" : " disabled"}><legend>${esc(t("settings.udp.in"))}</legend>
      <label style="flex-direction:row;gap:6px;color:var(--text)"><input type="checkbox" id="udpon" style="width:auto"${udpCfg.enabled ? " checked" : ""}> ${esc(t("settings.udp.enabled"))}</label>
      ${fld("settings.udp.listeners", `<textarea id="udplist" rows="3" spellcheck="false" style="font-family:var(--font-mono)">${esc(udpCfg.listeners.join("\n"))}</textarea>`)}
      <div style="margin-top:6px"><button id="udpapply">${esc(t("settings.cat.apply"))}</button></div>` +
      (APP ? `<div id="udpinstat">${udpInStatHtml()}</div>` : `<div class="note">${esc(t("settings.udp.mock"))}</div>`) +
      `<div class="note">${esc(t("settings.udp.in.note"))}</div></fieldset>` +
      udpOutHtml(),
    wavelog: () => `<h4>${esc(t("settings.sec.wavelog"))}</h4>` + (accounts && accounts.length
      ? wlCardsHtml() +
        (sync.pending.length ? `<div style="margin-top:6px"><button id="wlpending">${esc(t("sync.btn.pending", { n: sync.pending.length }))}…</button></div>` : "")
      : `<div class="note">${esc(t(APP ? "settings.wl.none" : "settings.wl.mock"))}</div>`) +
      (APP ? `<fieldset><legend>${esc(t("settings.wl.add"))}</legend>
        <div class="wlform">${fld("settings.wl.url", `<input id="wlurl" placeholder="https://…" spellcheck="false">`)}${fld("settings.wl.name.opt", `<input id="wlname">`)}</div>
        <div class="wlform">${fld("settings.wl.op.field", `<input id="wlop" placeholder="${esc(t("settings.wl.op.ph"))}" spellcheck="false" style="text-transform:uppercase">`)}
        ${fld("settings.wl.token", `<input id="wltoken" placeholder="wl2_…" autocomplete="off" spellcheck="false" style="font-family:var(--font-mono)">`)}<button id="wladd">${esc(t("settings.wl.add.ok"))}</button></div>
        <div class="note" id="wltokencheck" style="color:var(--warn)" hidden></div>
        <div class="note">${esc(t("settings.wl.token.note"))}</div><div class="note">${esc(t("settings.wl.op.note"))}</div></fieldset>` : "") +
      `<fieldset><legend>${esc(t("settings.wl.pull"))}</legend><div class="note">${esc(t("settings.wl.push.note"))}</div>
        ${fld("settings.wl.pull.when", `<select id="wlpull">${["manual", "start", "15", "60"].map(k => `<option value="${k}"${pullMode() === k ? " selected" : ""}>${esc(t(PULL_LABELS[k]))}</option>`).join("")}</select>`)}</fieldset>` +
      `<div class="note">${esc(t("settings.wl.how"))}</div>`,
    map: () => { const m = localStorage.getItem("log4wave-map") || "osm";
      return `<h4>${esc(t("settings.sec.map"))}</h4><label style="flex-direction:row;gap:6px;color:var(--text);margin-bottom:8px"><input type="checkbox" id="mappanel" style="width:auto"${mapOn() ? " checked" : ""}> ${esc(t("settings.map.panel"))}</label>` + [["osm", "settings.map.osm"], ["offline", "settings.map.offline"]].map(([k, label]) => `<label style="flex-direction:row;gap:6px;color:var(--text)"><input type="radio" name="mapsrc" value="${k}"${k === m ? " checked" : ""} style="width:auto"> ${esc(t(label))}</label>`).join("") +
        `<div class="row2">${fld("settings.map.look", `<select id="maplook">${[["auto", "settings.map.look.auto"], ["dark", "settings.map.look.dark"], ["light", "settings.map.look.light"]].map(([k, l]) => `<option value="${k}"${mapLayers.look === k ? " selected" : ""}>${esc(t(l))}</option>`).join("")}</select>`)}
          ${fld("settings.map.dim", `<span style="display:flex;gap:8px;align-items:center"><input type="range" id="mapdim" min="50" max="200" step="5" value="${mapLayers.dim}" style="flex:1"><b id="mapdimv" style="color:var(--text);min-width:3em">${mapLayers.dim}%</b></span>`)}</div>` +
        `<fieldset><legend>${esc(t("settings.map.layers"))}</legend>` +
        [["path", "settings.map.l.path"], ["spots", "settings.map.l.spots"], ["qsos", "settings.map.l.qsos"], ["grey", "settings.map.l.grey"]].map(([k, l]) =>
          `<label style="flex-direction:row;gap:6px;color:var(--text)"><input type="checkbox" data-layer="${k}" style="width:auto"${mapLayers[k] ? " checked" : ""}> ${esc(t(l))}</label>`).join("") +
        `<div class="row2" style="margin-left:22px">${fld("settings.map.range", `<select id="maprange">${[["30d", "settings.map.r.30d"], ["12m", "settings.map.r.12m"], ["all", "settings.map.r.all"], ["custom", "settings.map.r.custom"]].map(([k, l]) => `<option value="${k}"${mapLayers.range === k ? " selected" : ""}>${esc(t(l))}</option>`).join("")}</select>`)}
          <label style="flex-direction:row;gap:6px;color:var(--text);align-self:end"><input type="checkbox" data-layer="band" style="width:auto"${mapLayers.band ? " checked" : ""}> ${esc(t("settings.map.band"))}</label></div>
        <div class="row2" style="margin-left:22px"${mapLayers.range === "custom" ? "" : " hidden"} id="maprangec">${fld("settings.map.from", `<input type="date" id="mapfrom" value="${esc(mapLayers.from)}">`)}${fld("settings.map.to", `<input type="date" id="mapto" value="${esc(mapLayers.to)}">`)}</div>
        <div class="note">${esc(t("settings.map.note"))}</div></fieldset>`; },
    dxc: () => dxcSettingsHtml(),
    lookup: () => `<h4>${esc(t("settings.sec.lookup"))}</h4><div class="note">${esc(t("settings.lookup.note"))}</div>
      <table class="st" id="srclist"><tr><th></th><th>${esc(t("settings.lookup.src"))}</th><th>${esc(t("settings.lookup.gives"))}</th><th>${esc(t("settings.lookup.state"))}</th><th></th></tr>` +
      lookupOrder().map(({ k, on }, i, a) => { const d = LOOKUP_SOURCES.find(x => x[0] === k);
        return `<tr data-src="${k}"><td><input type="checkbox"${on ? " checked" : ""}${k === "log" ? " disabled" : ""}></td><td><b>${esc(t(d[1]))}</b></td><td>${esc(t(d[2]))}</td><td>${esc(t(d[3]))}</td>` +
          `<td style="white-space:nowrap"><button data-srcmv="-1"${i ? "" : " disabled"}>↑</button> <button data-srcmv="1"${i < a.length - 1 ? "" : " disabled"}>↓</button></td></tr>`; }).join("") + `</table>
      <fieldset><legend>${esc(t("settings.lookup.trigger"))}</legend>
        <label style="flex-direction:row;gap:6px;align-items:center;color:var(--text)"><input type="radio" name="lktrigger" value="pause"${lookupCfg().trigger !== "blur" ? " checked" : ""} style="width:auto">
          ${esc(t("settings.lookup.trigger.pause"))} <input id="lkpause" type="number" min="0.2" max="5" step="0.1" value="${(lookupCfg().pauseMs / 1000).toFixed(1)}" style="width:5em"${lookupCfg().trigger === "blur" ? " disabled" : ""}> ${esc(t("settings.lookup.trigger.s"))}</label>
        <label style="flex-direction:row;gap:6px;align-items:center;color:var(--text)"><input type="radio" name="lktrigger" value="blur"${lookupCfg().trigger === "blur" ? " checked" : ""} style="width:auto"> ${esc(t("settings.lookup.trigger.blur"))}</label>
        <div class="note">${esc(t("settings.lookup.trigger.note"))}</div></fieldset>
      <fieldset><legend>${esc(t("settings.lookup.when"))}</legend>${[["first", "settings.lookup.when.first"], ["missing", "settings.lookup.when.missing"], ["all", "settings.lookup.when.all"]]
        .map(([k, label]) => `<label style="flex-direction:row;gap:6px;color:var(--text);align-items:flex-start"><input type="radio" name="lookupwhen" value="${k}"${k === lookupWhen() ? " checked" : ""} style="width:auto;margin-top:3px"> ${esc(t(label))}</label>`).join("")}
        <div class="note">${esc(t("settings.lookup.when.note"))}</div>
        <div id="lkfields"${lookupWhen() === "missing" ? "" : ' class="off"'}><div class="note">${esc(t("settings.lookup.fields"))}</div>
          <div class="chk">${LOOKUP_FIELDS.map(([k, label]) => `<label><input type="checkbox" data-lkfield="${k}"${lookupFields().includes(k) ? " checked" : ""}${lookupWhen() === "missing" ? "" : " disabled"}> ${esc(t(label))}</label>`).join("")}</div></div>
        <label style="flex-direction:row;gap:6px;color:var(--text)"><input type="checkbox" id="lklogstops"${lookupCfg().logStops ? " checked" : ""} style="width:auto"> ${esc(t("settings.lookup.logstops"))}</label>
        <label style="flex-direction:row;gap:6px;color:var(--text)${lookupCfg().logStops ? ";opacity:.5" : ""}"><input type="checkbox" id="lkskiplog"${lookupCfg().skipLog ? " checked" : ""}${lookupCfg().logStops ? " disabled" : ""} style="width:auto"> ${esc(t("settings.lookup.skiplog"))}</label>
        <label style="flex-direction:row;gap:6px;align-items:center;color:var(--text)">${esc(t("settings.lookup.cache"))} <input id="lkcache" type="number" min="0" max="365" value="${lookupCfg().cacheDays}" style="width:5em"> ${esc(t("settings.lookup.cache.days"))}</label></fieldset>
      <fieldset disabled><legend>HamQTH</legend><div class="row2">${fld("settings.lookup.user", `<input>`)}${fld("settings.lookup.pass", `<input type="password">`)}</div></fieldset>
      <fieldset disabled><legend>QRZ.com XML</legend><div class="row2">${fld("settings.lookup.user", `<input>`)}${fld("settings.lookup.pass", `<input type="password">`)}</div></fieldset>` +
      plan("settings.lookup.plan"),
  };
  $("setmenu").innerHTML = S[setSec]();
  if (setSec === "cat" && APP) catLists();   // models (once) and ports — filled in place
}
// contact data sources: order and enabled state (each field from the first source that has it); the local log is always enabled
const LOOKUP_SOURCES = [["log", "lookup.src.log", "lookup.gives.log", "lookup.state.ready"],
  ["wavelog", "lookup.src.wavelog", "lookup.gives.wavelog", "lookup.state.wavelog"],
  ["hamqth", "lookup.src.hamqth", "lookup.gives.hamqth", "lookup.state.hamqth"],
  ["qrz", "lookup.src.qrz", "lookup.gives.qrz", "lookup.state.qrz"]];
const LOOKUP_DEFAULT = [{ k: "log", on: true }, { k: "wavelog", on: true }, { k: "hamqth", on: false }, { k: "qrz", on: false }];   // HamQTH usually already through Wavelog (the server's callbook)
function lookupOrder() {
  const saved = (JSON.parse(localStorage.getItem("log4wave-lookup-sources") || "null") || LOOKUP_DEFAULT).filter(x => LOOKUP_SOURCES.some(d => d[0] === x.k));
  for (const d of LOOKUP_DEFAULT) if (!saved.some(x => x.k === d.k)) saved.push({ ...d });
  return saved.map(x => x.k === "log" ? { k: "log", on: true } : x);
}
// when to ask the next online source: first — when the previous one does not know the callsign (like Wavelog; saves limits, e.g. QRZ
// 100 a day), missing — also when fields are missing, all — always; "My log" (local, free) never stops the chain
const lookupWhen = () => ["first", "missing", "all"].includes(localStorage.getItem("log4wave-lookup-when")) ? localStorage.getItem("log4wave-lookup-when") : "first";
// fields whose absence (in "missing" mode) triggers asking the next source; default name and locator — a missing photo
// or address must not use up limits (hardly anyone has everything)
const LOOKUP_FIELDS = [["name", "field.name"], ["grid", "field.grid"], ["qth", "field.qth"], ["photo", "lookup.field.photo"],
  ["address", "lookup.field.address"], ["email", "lookup.field.email"], ["zones", "lookup.field.zones"]];
const lookupFields = () => { const v = JSON.parse(localStorage.getItem("log4wave-lookup-fields") || "null"); return Array.isArray(v) ? v : ["name", "grid"]; };
// logStops: the callsign is in my log → do not ask services at all (default yes); skipLog: do not search online for fields
// present in the log (matters only without logStops); cacheDays: how long to remember results (0 = do not remember)
// trigger: when to look up — "pause" after a pause in typing (pauseMs), "blur" after leaving the callsign field (like the QSO
// time start); in "pause" mode leaving the field also looks up right away
const lookupCfg = () => Object.assign({ logStops: true, skipLog: true, cacheDays: 10, trigger: "pause", pauseMs: 700 }, JSON.parse(localStorage.getItem("log4wave-lookup-options") || "{}"));
const saveLookupCfg = c => localStorage.setItem("log4wave-lookup-options", JSON.stringify(c));
const saveLookup = o => { localStorage.setItem("log4wave-lookup-sources", JSON.stringify(o)); showSettings(); };
// "Callsigns and locations": fresh QSO counts (deleting or importing QSOs does not reload the locations)
const freshProfiles = () => { if (APP && setSec === "profiles") refreshLocations(); };
function openSettings() {
  showSettings(); $("setbg").hidden = false; $("setnav").querySelector(".on").focus(); freshProfiles();
  if (APP && accounts === null) api("list_accounts").then(a => { accounts = a; if (!$("setbg").hidden && setSec === "wavelog") showSettings(); }).catch(() => { accounts = []; });
}
const closeSettings = () => { $("setbg").hidden = true; $("call").focus(); };
function applyFormat(update) {
  const live = $("live").checked, keep = live ? null : manualTimes();   // with manual time reformat the typed values
  update(); localStorage.setItem("log4wave-datetime", JSON.stringify(dtCfg));
  widths = { ...defaultWidths(), ...customW }; showHead();
  showDateField(); showSettings(); render(); showInfo(); tickTime();
  if (keep) { $("qdate").value = fmtDate(keep[0]); $("qtime").value = fmtTime(keep[0]); $("qtimeoff").value = fmtTime(keep[1]); manualDur(); }
}
$("setbtn").addEventListener("click", openSettings);
$("setclose").addEventListener("click", closeSettings);
$("setbg").addEventListener("click", e => { if (e.target === $("setbg")) closeSettings(); });   // a click outside the window closes it
$("setnav").addEventListener("click", e => { const b = e.target.closest("button"); if (b) { setSec = b.dataset.sec; showSettings(); $("setnav").querySelector(".on").focus(); freshProfiles(); } });
// a dialog above settings (uidlg, stdlg) closes itself — Escape must not close the settings underneath it
document.addEventListener("keydown", e => { if (!$("setbg").hidden && e.key === "Escape" && !$("uidlg") && !$("stdlg") && !$("locdlg") && !$("movedlg")) { e.preventDefault(); e.stopImmediatePropagation(); closeSettings(); } }, true);
$("setmenu").addEventListener("change", e => {
  if (e.target.id === "dtpreset") applyFormat(() => dtCfg.preset = e.target.value);
  if (e.target.id === "uizoom") { uiZoom = Number(e.target.value); applyZoom(); }
  if (e.target.id === "fontui" || e.target.id === "fontmono") {
    fonts[e.target.id === "fontui" ? "ui" : "mono"] = e.target.value.trim(); applyFonts(); $("fontnote").textContent = fontNote();
  }
  if (e.target.id === "langsel") { setLang(e.target.value); relabel(); $("langsel").focus(); }
  const b = e.target.dataset.band, m = e.target.dataset.mode;
  if (b || m) {   // bands and modes: at least one stays enabled
    const set = b ? usedBands : usedModes, k = b || m;
    if (e.target.checked) set.add(k); else if (set.size > 1) set.delete(k); else e.target.checked = true;
    localStorage.setItem(b ? "log4wave-bands" : "log4wave-modes", JSON.stringify([...set]));
    $("e_band").innerHTML = bandOptions(); if (manual) fillRadioLists();
  }
  if (e.target.name === "mapsrc") { localStorage.setItem("log4wave-map", e.target.value); showMap(pathInfo()); }
  if (e.target.dataset.layer || ["maprange", "mapfrom", "mapto", "maplook"].includes(e.target.id)) {
    if (e.target.id === "maplook") mapLayers.look = e.target.value;
    if (e.target.dataset.layer) mapLayers[e.target.dataset.layer] = e.target.checked;
    if (e.target.id === "maprange") { mapLayers.range = e.target.value; $("maprangec").hidden = e.target.value !== "custom"; }
    if (e.target.id === "mapfrom") mapLayers.from = e.target.value;
    if (e.target.id === "mapto") mapLayers.to = e.target.value;
    localStorage.setItem("log4wave-map-layers", JSON.stringify(mapLayers)); showMap(pathInfo());
  }
  if (e.target.name === "lookupwhen") { localStorage.setItem("log4wave-lookup-when", e.target.value); showSettings(); }
  if (e.target.dataset.lkfield) {
    const f = new Set(lookupFields()); if (e.target.checked) f.add(e.target.dataset.lkfield); else f.delete(e.target.dataset.lkfield);
    localStorage.setItem("log4wave-lookup-fields", JSON.stringify(LOOKUP_FIELDS.map(x => x[0]).filter(k => f.has(k))));
  }
  if (e.target.id === "lkskiplog") saveLookupCfg({ ...lookupCfg(), skipLog: e.target.checked });
  if (e.target.id === "lklogstops") { saveLookupCfg({ ...lookupCfg(), logStops: e.target.checked }); showSettings(); }
  // spot filter (view only — no "Apply", like the other settings that do not connect to anything)
  if (e.target.dataset.dxsrc) { setSpotSource(e.target.dataset.dxsrc, e.target.checked); dxcSettingsMsg(); return; }
  // spot window and cluster connection — immediately, like sources (the same switches are in the list menu); server, callsign and commands
  // still via "Apply"
  if (e.target.id === "spotson") { setSpotsWindow(e.target.checked); return; }
  if (e.target.id === "dxcon") { setCluster(e.target.checked); return; }
  if (e.target.dataset.dxband || e.target.dataset.dxcat) {
    const k = e.target.dataset.dxband ? "bands" : "cats", v = e.target.dataset.dxband || e.target.dataset.dxcat;
    const set = new Set(dxcCfg[k]); if (e.target.checked) set.add(v); else set.delete(v);
    dxcCfg = { ...dxcCfg, [k]: [...set] }; localStorage.setItem("log4wave-dxc", JSON.stringify(dxcCfg)); renderSpots(); dxcSuggest();
  }
  if (e.target.id === "mappanel") { localStorage.setItem("log4wave-panel-map", e.target.checked ? "1" : "0"); applyMapPanel(); renderSpots(); }
  if (e.target.id === "dxcneed") { dxcCfg = { ...dxcCfg, needOnly: e.target.checked }; localStorage.setItem("log4wave-dxc", JSON.stringify(dxcCfg)); renderSpots(); }
  if (e.target.id === "dxcplace") { dxcCfg = { ...dxcCfg, place: e.target.value }; localStorage.setItem("log4wave-dxc", JSON.stringify(dxcCfg)); renderSpots(); }
  if (e.target.id === "dxcage") { dxcCfg = { ...dxcCfg, maxAge: Math.max(5, Math.min(180, Math.round(Number(e.target.value) || 30))) }; e.target.value = dxcCfg.maxAge;
    localStorage.setItem("log4wave-dxc", JSON.stringify(dxcCfg)); renderSpots(); }
  if (e.target.name === "lktrigger") { saveLookupCfg({ ...lookupCfg(), trigger: e.target.value }); showSettings(); }
  if (e.target.id === "lkpause") { const v = Math.max(0.2, Math.min(5, Math.round((Number(e.target.value) || 0.7) * 10) / 10)); e.target.value = v.toFixed(1); saveLookupCfg({ ...lookupCfg(), pauseMs: Math.round(v * 1000) }); }
  if (e.target.id === "lkcache") { const d = Math.max(0, Math.min(365, Math.round(Number(e.target.value) || 0))); e.target.value = d; saveLookupCfg({ ...lookupCfg(), cacheDays: d }); }
  const src = e.target.closest("tr[data-src]");
  if (src && e.target.type === "checkbox") { const o = lookupOrder(); o.find(x => x.k === src.dataset.src).on = e.target.checked; saveLookup(o); }
});
$("setmenu").addEventListener("input", e => {
  if (e.target.id !== "mapdim") return;
  mapLayers.dim = Number(e.target.value); $("mapdimv").textContent = mapLayers.dim + "%";
  localStorage.setItem("log4wave-map-layers", JSON.stringify(mapLayers)); if ($("map").classList.contains("osm")) osmMap();
});
// default reports: saved and applied to the form right away (if it still holds the default)
function saveRst(cfg) {
  rstCfg = cfg; localStorage.setItem("log4wave-rst", JSON.stringify(rstCfg));
  applyRstDefault();
}
$("setmenu").addEventListener("change", e => {
  if (e.target.dataset.rst) {
    const [k, i] = e.target.dataset.rst.split("|"), g = RST_GROUPS.find(x => x[0] === k), v = [...rstOf(g)];
    v[Number(i)] = e.target.value.trim().toUpperCase(); e.target.value = v[Number(i)];
    const cfg = { ...rstCfg, [k]: v };
    if (v[0] === g[2] && v[1] === g[3]) delete cfg[k];   // same as default — no entry
    saveRst(cfg);
  }
  if (e.target.dataset.assign) {
    const [p, op] = e.target.dataset.assign.split("|"); setAssign(p, op, e.target.checked);
    fitProfile(); showProfiles();
  }
  if (e.target.id === "allcalls") {
    showAllCalls = e.target.checked; localStorage.setItem("log4wave-all-calls", showAllCalls ? "1" : "0");
    fitProfile(); showProfiles();
  }
});
$("setmenu").addEventListener("click", e => {
  if (e.target.id === "rstreset") { saveRst({}); showSettings(); }
  if (e.target.id === "locnew2") newLocationDialog();
  if (e.target.dataset.locedit) editLocation(e.target.dataset.call, Number(e.target.dataset.locedit));
});
$("setmenu").addEventListener("click", e => {
  const mv = e.target.dataset.srcmv; if (!mv) return;
  const o = lookupOrder(), i = o.findIndex(x => x.k === e.target.closest("tr").dataset.src), j = i + Number(mv);
  [o[i], o[j]] = [o[j], o[i]]; saveLookup(o);
  $("setmenu").querySelector(`tr[data-src="${o[j].k}"] button[data-srcmv="${mv}"]:not([disabled])`)?.focus();
});
$("setmenu").addEventListener("input", e => {
  if (e.target.id === "modefilter") {   // mode filter: hides groups with no match, without a rebuild (the cursor stays in the field)
    modeFilter = e.target.value.trim(); const f = modeFilter.toUpperCase();
    for (const r of document.querySelectorAll("#setmenu .mrow")) r.hidden = !!f && ![...r.querySelectorAll("input")].some(i => i.dataset.mode.includes(f));
    return;
  }
  if (e.target.id === "dtdate" || e.target.id === "dttime") {
    const pos = e.target.selectionStart, id = e.target.id;
    applyFormat(() => dtCfg[id === "dtdate" ? "date" : "time"] = e.target.value);
    $(id).focus(); $(id).setSelectionRange(pos, pos);
  }
});

// ---------- help ----------
const openHelp = () => { $("helpbg").hidden = false; $("helpclose").focus(); };
const closeHelp = () => { $("helpbg").hidden = true; $("call").focus(); };
$("helpbtn").addEventListener("click", openHelp);
$("helpclose").addEventListener("click", closeHelp);
$("helpbg").addEventListener("click", e => { if (e.target === $("helpbg")) closeHelp(); });
document.addEventListener("keydown", e => {
  if (e.key === "F1") { e.preventDefault(); $("helpbg").hidden ? openHelp() : closeHelp(); return; }
  if (!$("helpbg").hidden && e.key === "Escape") { e.preventDefault(); e.stopImmediatePropagation(); closeHelp(); }
}, true);

document.addEventListener("keydown", e => {
  if (!$("editbg").hidden || !$("bulkbg").hidden || !$("helpbg").hidden || !$("setbg").hidden) return;
  const typing = ["INPUT", "SELECT", "TEXTAREA"].includes(document.activeElement.tagName);
  if (e.key === "F2" && sel.size) { e.preventDefault(); sel.size > 1 ? openBulk() : openEdit([...sel][0]); return; }
  if (e.key === "Delete" && sel.size && !typing) { e.preventDefault(); deleteSelected(); return; }
  if (e.ctrlKey && e.key.toLowerCase() === "a" && !typing) { e.preventDefault(); selectAll(); return; }
  if (e.key === "Escape" && sel.size && !typing) { e.preventDefault(); clearSel(); return; }
  if (e.ctrlKey && e.key.toLowerCase() === "f") { e.preventDefault(); $("search").focus(); $("search").select(); return; }
  if (e.ctrlKey && /^[1-9]$/.test(e.key)) {
    const p = PROFILES.filter(x => x !== profile)[Number(e.key) - 1];
    if (p) { e.preventDefault(); toggleExtra(p); }
    return;
  }
  const inForm = $("form").contains(document.activeElement);
  if (e.key === "Enter" && inForm) { e.preventDefault(); save(); }
  if (e.key === "Escape") {
    if (document.activeElement === $("search")) { $("search").value = ""; render(); $("call").focus(); }
    else if (inForm) clearForm();
  }
});

// ---------- colour skins ----------
const SKIN_VARS = [["bg","skin.var.bg"],["topbar","skin.var.topbar"],["panel","skin.var.panel"],["panel2","skin.var.panel2"],["input","skin.var.input"],
  ["text","skin.var.text"],["dim","skin.var.dim"],["line","skin.var.line"],["row2","skin.var.row2"],["hover","skin.var.hover"],
  ["accent","skin.var.accent"],["hit","skin.var.hit"],["ok","skin.var.ok"],["warn","skin.var.warn"],["bad","skin.var.bad"],
  ["tpota","skin.var.tpota"],["twwff","skin.var.twwff"],["tsota","skin.var.tsota"],["tiota","skin.var.tiota"],["tsig","skin.var.tsig"]];
// built-in skin identifiers are stored in settings (formerly Polish names — settings-migrate.js); the list shows the translation
const SKIN_NAMES = { "dark": "skin.builtin.dark", "contrast": "skin.builtin.contrast", "light": "skin.builtin.light" };
const skinLabel = n => SKIN_NAMES[n] ? t(SKIN_NAMES[n]) : n;
// BUILTIN_SKINS — in <head>, so the remembered skin is applied before the first paint
let mySkins = JSON.parse(localStorage.getItem("log4wave-skins") || "{}");
let skinName = localStorage.getItem("log4wave-skin") || "dark";
const allSkins = () => ({ ...BUILTIN_SKINS, ...mySkins });
const withDefaults = v => ({ ...BUILTIN_SKINS["dark"], ...v });   // older skins lack newer colours
let skin = withDefaults(allSkins()[skinName] || {});
function applySkin() {
  for (const [k] of SKIN_VARS) document.documentElement.style.setProperty("--" + k, skin[k]);
  const [r, g, b] = [1, 3, 5].map(i => parseInt(skin.bg.slice(i, i + 2), 16));
  document.documentElement.style.colorScheme = (0.299 * r + 0.587 * g + 0.114 * b) > 128 ? "light" : "dark";   // native controls
  if (typeof osmMap === "function" && $("map").classList.contains("osm")) osmMap();   // map "like the logger theme"
}
function showSkinMenu() {
  const names = Object.keys(allSkins());
  $("skinmenu").innerHTML = `<div><span class="meta">${esc(t("skin.label"))}</span> <select id="skinpick">${names.map(n => `<option value="${esc(n)}"${n === skinName ? " selected" : ""}>${esc(skinLabel(n))}</option>`).join("")}</select></div>` +
    `<div class="grid">${SKIN_VARS.map(([k, l]) => `<span>${esc(t(l))}</span><input type="color" data-v="${k}" value="${skin[k]}">`).join("")}</div>` +
    `<div class="btns"><button id="skinsave">${esc(t("skin.saveas"))}</button><button id="skindel"${BUILTIN_SKINS[skinName] ? " disabled" : ""}>${esc(t("skin.delete"))}</button>` +
    `<button id="skinexp">${esc(t("skin.export"))}</button><button id="skinimp">${esc(t("skin.import"))}</button></div><textarea id="skinjson" placeholder="${esc(t("skin.json.placeholder"))}" hidden></textarea>`;
}
$("skinbtn").addEventListener("click", () => { showSkinMenu(); $("skinmenu").classList.toggle("open"); });
$("skinmenu").addEventListener("input", e => { const v = e.target.dataset.v; if (v) { skin[v] = e.target.value; applySkin(); } });
$("skinmenu").addEventListener("change", e => {
  if (e.target.id === "skinpick") { skinName = e.target.value; skin = withDefaults(allSkins()[skinName]); localStorage.setItem("log4wave-skin", skinName); applySkin(); showSkinMenu(); }
});
$("skinmenu").addEventListener("click", e => {
  const id = e.target.id;
  if (id === "skinsave") { uiDialog({ title: t("skin.save.title"), message: t("skin.save.prompt"), input: BUILTIN_SKINS[skinName] ? t("skin.mine", { name: skinLabel(skinName) }) : skinName, ok: t("skin.save.ok") }).then(n => { if (!n) return;
    mySkins[n] = { ...skin }; skinName = n; localStorage.setItem("log4wave-skins", JSON.stringify(mySkins)); localStorage.setItem("log4wave-skin", n); showSkinMenu(); }); }
  if (id === "skindel" && mySkins[skinName]) { delete mySkins[skinName]; skinName = "dark"; skin = { ...BUILTIN_SKINS[skinName] };
    localStorage.setItem("log4wave-skins", JSON.stringify(mySkins)); localStorage.setItem("log4wave-skin", skinName); applySkin(); showSkinMenu(); }
  if (id === "skinexp") { const ta = $("skinjson"); ta.hidden = false; ta.value = JSON.stringify({ [skinName]: skin }, null, 1); ta.select(); }
  if (id === "skinimp") { const ta = $("skinjson"); if (ta.hidden || !ta.value.trim()) { ta.hidden = false; ta.value = ""; ta.focus(); return; }
    try { const obj = JSON.parse(ta.value); const [n, v] = Object.entries(obj)[0];
      if (!Object.values(v).every(c => /^#[0-9a-f]{6}$/i.test(c)) || !v.bg || !v.text) throw new Error(t("skin.import.nocolors"));
      mySkins[n] = withDefaults(v); skinName = n; skin = withDefaults(v); localStorage.setItem("log4wave-skins", JSON.stringify(mySkins)); localStorage.setItem("log4wave-skin", n); applySkin(); showSkinMenu();
    } catch (err) { uiDialog({ title: t("skin.import.title"), message: t("skin.import.bad", { err: err.message }), cancel: null }); } }
});
document.addEventListener("click", e => { if (!clickedIn(e, "skinsel")) $("skinmenu").classList.remove("open"); });

// ---------- sync with Wavelog (app: a Rust thread, "sync" events) ----------
// The ⟳ button syncs all accounts; an account that has never been synced gets a dry run first (saves nothing).
// Progress in the status bar, report in a window (opens by itself on a dry run, errors and new items awaiting a decision),
// items awaiting a decision in a separate window (count on the button). Saving from the window during sync works —
// afterwards the log is reloaded from the database (changes from Wavelog, upload states).
const sync = { running: false, dry: false, stage: "", n: 0, total: 0, acc: null, reports: [], errors: [], pending: [], before: 0, at: null,
  watch: false, started: 0, timer: null, names: {} };
let pendingWrites = 0;   // saves in progress — reloading the log waits until they finish
// after every save (QSO, edit, delete, decision) — upload to Wavelog right away (upload only, without downloading the log)
const dbw = (cmd, args) => { pendingWrites++; return api(cmd, args).then(r => { schedulePush(); return r; }).finally(() => pendingWrites--); };

// ---- upload only: right after a save; without network — retried (30 s, then less and less often, up to 5 min) and right after
// the network returns ("online" event), on the next save and after the program starts
const PUSH_RETRY_FIRST = window.SYNC_RETRY_FIRST || 30000, PUSH_RETRY_MAX = 300000;
let pushTimer = null;
function schedulePush(delay = 1000) {
  if (!APP) return;
  clearTimeout(pushTimer);
  pushTimer = setTimeout(() => api("sync_start", { accounts: null, dryRun: false, pushOnly: true }).catch(() => {}), delay);
}
function onPush(p) {
  if (p.type === "start") Object.assign(sync, { pushing: true, pushN: 0, pushTotal: 0, pushReports: [], pushErrors: [] });
  else if (p.type === "progress") Object.assign(sync, { pushN: p.n, pushTotal: p.total });
  else if (p.type === "report") sync.pushReports.push(p.report);
  else if (p.type === "error") sync.pushErrors.push(p);
  else if (p.type === "done") finishPush();
  syncStatus();
}
async function finishPush() {
  sync.pushing = false;
  const reps = sync.pushReports;
  const states = new Map(reps.flatMap(r => r.states));
  for (const q of log) if (states.has(q.uuid)) { q.sync = states.get(q.uuid); q.sync_error = null; if (q.sync === "ok") q.linked = true; }
  if (reps.some(r => r.fields_changed)) { try { await reloadFromDb(); } catch (e) { dbError(t("sync.reload.err"), e); } }
  else render();
  const sent = reps.reduce((n, r) => n + r.posted.n + r.post_dup_linked.n + r.patched.n + r.deleted_remote.n, 0);
  const planned = reps.reduce((n, r) => n + r.plan_post + r.plan_patch + r.plan_delete, 0);
  const offline = reps.some(r => r.interrupted);
  sync.pushFail = sync.pushErrors.length ? sync.pushErrors[0].message : "";   // e.g. no token — not "no network", no retrying
  if (offline) {
    sync.pushWaiting = Math.max(planned - sent, 1);
    sync.retryMs = Math.min((sync.retryMs || PUSH_RETRY_FIRST / 2) * 2, PUSH_RETRY_MAX);
    schedulePush(sync.retryMs);
  } else { sync.pushWaiting = 0; sync.retryMs = 0; }
  if (sent) { sync.pushAt = new Date(); sync.pushSent = sent; }
  await refreshPending();
  if (sync.fullAfterPush) { const f = sync.fullAfterPush; sync.fullAfterPush = null; startSync(...f); }
  if (reps.some(r => r.stations_created?.n || r.errors?.n) || locJustAdded.size) await locationsAfterPush();
}
window.addEventListener("online", () => { if (sync.pushWaiting) schedulePush(0); });

// ---- downloading changes from Wavelog (full run) per settings: manual / at start-up / every 15 min / every hour;
// automatic, in the background — no progress window and no report (result in the status bar); never for an account without a first sync
const PULL_KEY = "log4wave-wl-pull";
let pullTimer = null;
const pullMode = () => localStorage.getItem(PULL_KEY) || "manual";
function setupPull() {
  clearInterval(pullTimer);
  const min = { "15": 15, "60": 60 }[pullMode()];
  if (APP && min) pullTimer = setInterval(() => { if (!sync.running && !sync.pushing) startSync(null, false, false, true); }, min * 60000);
}
const SYNC_ACTIONS = { send: "wait", off: "off", keep_mine: "wait", send_again: "wait" };
const FIELD_KEYS = { call: "field.call", name: "field.name", qth: "field.qth", gridsquare: "field.grid", comment: "field.comment", notes: "sync.f.notes",
  start: "sync.f.start", band: "sync.f.band", mode: "sync.f.mode", submode: "sync.f.submode", freq_hz: "sync.f.freq", rst_sent: "field.rs", rst_rcvd: "field.rr",
  pota_ref: "POTA", wwff_ref: "WWFF", sota_ref: "SOTA", iota: "IOTA", sig: "SIG", sig_info: "SIG_INFO" };
const fieldLabel = k => /^[A-Z_]+$/.test(FIELD_KEYS[k] || "") ? FIELD_KEYS[k] : FIELD_KEYS[k] ? t(FIELD_KEYS[k]) : k;
const whenUtc = iso => { const d = new Date(iso); return isNaN(d) ? iso : fmtDate(d) + " " + fmtTime(d); };

const stageText = () => sync.stage === "download" ? (sync.total ? t("sync.stage.download", { n: sync.n, total: sync.total }) : t("sync.stage.download0"))
  : sync.stage === "push" && sync.total ? t("sync.stage.push", { n: sync.n, total: sync.total })
  : sync.stage === "reconcile" ? t("sync.stage.reconcile", { n: sync.total }) : t("sync.stage.stations");
// progress window — opens right after the click (nothing seemed to happen for tens of seconds);
// closing it does not stop the sync (progress continues in the status bar), the report appears in this window at the end
function showSyncProgress() {
  const name = sync.names[sync.acc] || Object.values(sync.names)[0] || "";
  const det = (sync.stage === "download" || sync.stage === "push") && sync.total;
  const secs = Math.round((Date.now() - sync.started) / 1000);
  $("syncbody").innerHTML = (sync.dry ? `<div class="dry">${esc(t("sync.progress.dry"))}</div>` : "") +
    `<h4>${esc(name)}</h4><div id="syncstage">${esc(stageText())} <span class="meta">· ${esc(t("sync.progress.secs", { s: secs }))}</span></div>
    <progress id="syncprog" ${det ? `max="${sync.total}" value="${sync.n}"` : ""}></progress>
    <div class="note">${esc(t("sync.progress.note"))}</div>`;
  $("syncbtns").innerHTML = `<button id="syncok">${esc(t("dialog.close"))}</button>`;
}
function openSyncProgress() {
  sync.watch = true; sync.started = Date.now(); showSyncProgress(); $("syncbg").hidden = false; $("syncok").focus();
  clearInterval(sync.timer);   // seconds counter — shows the program is working, also when the server takes long to respond
  sync.timer = setInterval(() => { if (!sync.running || $("syncbg").hidden) { clearInterval(sync.timer); return; } showSyncProgress(); }, 1000);
}
function syncStatus() {
  const el = $("syncstat"), btn = $("syncbtn");
  btn.classList.toggle("run", sync.running);
  $("syncbadge").hidden = !sync.pending.length; $("syncbadge").textContent = sync.pending.length;
  $("syncbadge").title = t("sync.btn.pending", { n: sync.pending.length });
  btn.title = sync.running ? t("sync.btn.running") : t("sync.btn.title") + (sync.pending.length ? " · " + t("sync.btn.pending", { n: sync.pending.length }) : "");
  el.className = "";
  if (sync.running) {
    el.textContent = t(sync.dry ? "sync.status.dry" : "sync.status.run", { what: stageText() });
    if (sync.watch && !$("syncbg").hidden) showSyncProgress();
    return;
  }
  if (sync.pushing) { el.textContent = sync.pushTotal ? t("sync.status.pushing", { n: sync.pushN, total: sync.pushTotal }) : t("sync.status.pushing0"); return; }
  if (sync.pushFail) { el.className = "bad"; el.textContent = t("sync.status.pushfail", { err: sync.pushFail }); return; }
  if (sync.pushWaiting) {   // no network: waiting for upload; click = try now
    el.className = "click warn"; el.textContent = t("sync.status.offline", { n: sync.pushWaiting }); el.title = t("sync.status.offline.title");
    return;
  }
  if (sync.pushAt && (!sync.at || sync.pushAt >= sync.at)) {
    el.className = "click" + (sync.pending.length ? " warn" : "");
    el.textContent = t("sync.status.sent", { time: fmtTime(sync.pushAt), n: sync.pushSent }) + (sync.pending.length ? " · " + t("sync.btn.pending", { n: sync.pending.length }) : "");
    el.title = sync.at ? t("sync.status.title") : "";
    return;
  }
  if (!sync.at) { el.textContent = ""; return; }
  const bad = sync.errors.length || sync.reports.some(r => r.report.errors.n);
  el.className = "click" + (bad ? " bad" : sync.pending.length ? " warn" : "");
  el.textContent = t(bad ? "sync.status.bad" : sync.dry ? "sync.status.drydone" : "sync.status.ok", { time: fmtTime(sync.at) }) +
    (sync.pending.length ? " · " + t("sync.btn.pending", { n: sync.pending.length }) : "");
  el.title = t("sync.status.title");
}
async function refreshPending() {
  if (!APP) return;
  try { sync.pending = await api("list_pending"); } catch (e) { sync.pending = []; }
  syncStatus();
  if (!$("decbg").hidden) showDecisions();
}
// shared with page loading: locations from the database → profiles (callsigns by QSO count)
function buildLocations(locs) {
  const L = {};
  for (const l of locs) (L[l.callsign] ??= []).push({ id: l.id, name: l.name, grid: l.grid, qth: l.qth || "", active: l.active, refs: l.refs, qsos: l.qsos,
    account_id: l.account_id ?? null, accounts: l.accounts || [], station_id: l.station_id ?? null, pending: !!l.pending, note: l.note || "", patch: !!l.patch });
  for (const list of Object.values(L)) if (!list.some(l => l.active)) list[0].active = true;
  const total = c => L[c].reduce((n, l) => n + (l.qsos || 0), 0);
  return [L, Object.keys(L).sort((a, b) => total(b) - total(a))];
}
// locations from the database again: profile, location and extra callsigns stay if they still exist
function applyLocations(locs) {
  [LOCATIONS, PROFILES] = buildLocations(locs);
  if (!PROFILES.includes(profile) || !profileAllowed(profile)) profile = opProfiles()[0] ?? PROFILES[0] ?? null;
  if (profile && !LOCATIONS[profile].some(l => l.id === locationId)) locationId = LOCATIONS[profile].find(l => l.active).id;
  if (!profile) locationId = null;
  for (const [c, id] of [...extras]) if (!LOCATIONS[c] || c === profile) extras.delete(c); else if (!LOCATIONS[c].some(l => l.id === id)) extras.set(c, matchLocation(c));
  if (typeof dxcLoginCheck === "function") dxcLoginCheck();
}
async function refreshLocations() {   // locations only (without the log) — after a station is created in Wavelog
  if (APP) try { applyLocations(await api("list_locations")); } catch (e) { dbError(t("sync.reload.err"), e); return; }
  showProfiles(); showInfo();
  if (!$("setbg").hidden && setSec === "profiles") showSettings();
}
// log and locations from the database again (after sync): the form stays, selection by uuid, profile if it still exists
async function reloadFromDb() {
  for (let i = 0; pendingWrites && i < 600; i++) await new Promise(r => setTimeout(r, 100));
  const [locs, qsos] = await Promise.all([api("list_locations"), api("list_qsos", { limit: Number(new URLSearchParams(location.search).get("limit")) || 1000000 })]);
  applyLocations(locs);
  const selU = new Set(log.filter(q => sel.has(q._id)).map(q => q.uuid));
  log = qsos.map(q => ({ ...q, end_time: q.end_time || q.start_time, _id: nextId++, sync: q.sync || "ok" }));
  sel.clear(); for (const q of log) if (selU.has(q.uuid)) sel.add(q._id);
  freshList = []; logChanged();
  showProfiles(); render(); showInfo(); paintSel();
}
// afterTrial: "Sync for real" from the dry-run report — then without forcing a dry run again
// silent: automatic download per settings — no windows; does nothing for an account without a first sync
async function startSync(ids = null, dry = false, afterTrial = false, silent = false) {
  if (!APP) { uiDialog({ title: t("sync.report.title"), message: t("sync.mock"), cancel: null }); return; }
  if (sync.running) return;
  // an upload-only run is in progress (short) — the full run right after it
  if (sync.pushing) { sync.fullAfterPush = [ids, dry, afterTrial, silent]; return; }
  let accs;
  try { accs = await api("list_accounts"); } catch (e) { dbError(t("sync.title.err"), e); return; }
  const chosen = accs.filter(a => !ids || ids.includes(a.id));
  if (silent && (!chosen.length || chosen.some(a => !a.last_sync))) return;
  if (!chosen.length) {
    if (await uiDialog({ title: t("sync.noacc.title"), message: t("sync.noacc.message"), ok: t("sync.noacc.settings"), cancel: t("dialog.close") })) { setSec = "wavelog"; openSettings(); }
    return;
  }
  // an account never synced yet: first a dry run (report without saving), the "for real" decision after reviewing it
  if (!dry && !afterTrial && chosen.some(a => !a.last_sync)) dry = true;
  sync.names = Object.fromEntries(chosen.map(a => [a.id, a.name]));
  // "running" state set BEFORE the call: events (including "done" after a quick error) may arrive before sync_start answers —
  // setting it after the answer overwrote "done" and the progress window spun forever
  Object.assign(sync, { running: true, dry, silent, stage: "", n: 0, total: 0, reports: [], errors: [], before: sync.pending.length });
  if (!silent) openSyncProgress();
  syncStatus();
  try { await api("sync_start", { accounts: chosen.map(a => a.id), dryRun: dry, pushOnly: false }); }
  catch (e) {
    sync.running = false; sync.watch = false; clearInterval(sync.timer); closeSync(); syncStatus();
    if (silent) return;
    uiDialog({ title: t("sync.report.title"), message: String(e) === "sync.busy" ? t("sync.busy") : t("sync.start.err", { err: String(e) }), cancel: null });
  }
}
async function onSync(p) {
  if (p.mode === "push") return onPush(p);
  if (p.type === "start") Object.assign(sync, { running: true, dry: p.dry_run, stage: "", n: 0, total: 0, reports: [], errors: [], before: sync.pending.length, started: sync.watch ? sync.started : Date.now() });
  else if (p.type === "progress") Object.assign(sync, { stage: p.stage, n: p.n, total: p.total, acc: p.account });
  else if (p.type === "report") sync.reports.push(p);
  else if (p.type === "error") sync.errors.push(p);
  else if (p.type === "done") {
    sync.running = false; sync.at = new Date(); accounts = null; refreshOperators();
    if (!p.dry_run) { try { await reloadFromDb(); } catch (e) { dbError(t("sync.reload.err"), e); } }
    await refreshPending();
    if (!$("setbg").hidden && setSec === "wavelog") openSettings();
    const fresh = sync.pending.length > sync.before, watched = sync.watch && !$("syncbg").hidden;
    sync.watch = false; clearInterval(sync.timer);
    const silent = sync.silent; sync.silent = false;
    if (!silent && (p.dry_run || sync.errors.length || sync.reports.some(r => r.report.errors.n) || fresh)) showSyncReport();
    else if (watched) closeSync();   // nothing to review — the progress window disappears, ✓ in the status bar (click = report)
  }
  syncStatus();
}
// report fields (sync::Report) → translation keys; order = order in the window
const R_KEYS = { remote_total: "sync.r.remote_total", unchanged: "sync.r.unchanged", linked_now: "sync.r.linked_now", inserted: "sync.r.inserted",
  remote_edits: "sync.r.remote_edits", remote_deleted: "sync.r.remote_deleted", merged: "sync.r.merged", conflicts: "sync.r.conflicts",
  sent_but_missing: "sync.r.sent_but_missing", never_sent_imported: "sync.r.never_sent_imported", not_sent_off: "sync.r.not_sent_off",
  no_station_total: "sync.r.no_station_total", foreign_station: "sync.r.foreign_station", stations_linked: "sync.r.stations_linked",
  stations_new: "sync.r.stations_new", stations_created: "sync.r.stations_created", stations_updated: "sync.r.stations_updated", stations_notes: "sync.r.stations_notes", stations_skipped: "sync.r.stations_skipped", plan_post: "sync.r.plan_post", plan_patch: "sync.r.plan_patch", plan_delete: "sync.r.plan_delete",
  posted: "sync.r.posted", post_dup_linked: "sync.r.post_dup_linked", patched: "sync.r.patched", stored_differently: "sync.r.stored_differently",
  deleted_remote: "sync.r.deleted_remote", errors: "sync.r.errors" };
const R_ORDER = Object.keys(R_KEYS);
// examples from the backend as a key with arguments ("\x1f key \x1f arg…", sync.rs: ex / EX_PL) — translated here
const EX_KEYS = { linked_shared: "sync.ex.linked_shared", linked: "sync.ex.linked", same_data: "sync.ex.same_data", new_loc: "sync.ex.new_loc",
  station_not_created: "sync.ex.station_not_created", created: "sync.ex.created", created_existing: "sync.ex.created_existing",
  station_updated: "sync.ex.station_updated", station_update_refused: "sync.ex.station_update_refused", deleted_here_kept: "sync.ex.deleted_here_kept",
  remote_edit: "sync.ex.remote_edit", conflict_both: "sync.ex.conflict_both", merged: "sync.ex.merged", bad_time: "sync.ex.bad_time",
  stored_diff: "sync.ex.stored_diff", changed_here_deleted_remote: "sync.ex.changed_here_deleted_remote",
  deleted_remote_changed_here: "sync.ex.deleted_remote_changed_here", token_unlinked: "sync.ex.token_unlinked", station_gone: "sync.ex.station_gone",
  link_diff: "sync.ex.link_diff", foreign: "sync.ex.foreign", push_interrupted: "sync.ex.push_interrupted" };
function exText(s) {
  s = String(s ?? ""); if (s[0] !== "\x1f") return s;
  const [key, ...args] = s.slice(1).split("\x1f");
  return EX_KEYS[key] ? t(EX_KEYS[key], Object.fromEntries(args.map((a, i) => [i, a]))) : [key, ...args].join(" ");
}
const SUMMARY = R_ORDER.slice(0, R_ORDER.indexOf("plan_post")), SUMMARY_SENT = R_ORDER.slice(R_ORDER.indexOf("posted"));
const num = v => typeof v === "number" ? v : v && typeof v.n === "number" ? v.n : 0;
function bucketHtml(r, k) {
  const v = r[k], n = num(v);
  const ex = v && v.ex && v.ex.length ? v.ex.map(exText).join("\n") + (v.n > v.ex.length ? "\n" + t("sync.r.more", { n: v.n - v.ex.length }) : "") : "";
  const extra = k === "linked_now" && Object.keys(r.link_diffs || {}).length ? " " + t("sync.r.diffs", { list: Object.entries(r.link_diffs).map(([f, c]) => `${fieldLabel(f)} ${c}`).join(", ") }) : "";
  const row = `<tr><td>${esc(t(R_KEYS[k]))}${esc(extra)}</td><td class="n">${n}</td></tr>`;
  const exAll = [ex, k === "linked_now" && r.link_diff_ex.n ? r.link_diff_ex.ex.map(exText).join("\n") : "", k === "no_station_total" ? r.no_station.ex.join("\n") : ""].filter(Boolean).join("\n");
  return exAll ? row + `<tr><td colspan="2"><details><summary class="meta">${esc(t("sync.r.examples"))}</summary><div class="ex">${esc(exAll)}</div></details></td></tr>` : row;
}
function showSyncReport() {
  const parts = [];
  if (sync.dry) parts.push(`<div class="dry">${esc(t("sync.report.dry"))}</div>`);
  for (const e of sync.errors) parts.push(`<h4>${esc(e.name || "")}</h4><div class="err">${esc(t("sync.report.failed", { err: e.message }))}</div>`);
  for (const { name, report: r } of sync.reports) {
    const keys = [...SUMMARY, ...(r.dry_run ? ["plan_post", "plan_patch", "plan_delete"] : SUMMARY_SENT)];
    parts.push(`<h4>${esc(name)} <span class="meta">${esc(t("sync.report.time", { s: r.seconds.toFixed(1) }))}</span></h4><table class="st">` +
      keys.filter(k => num(r[k]) || ["remote_total", "unchanged"].includes(k)).map(k => bucketHtml(r, k)).join("") + `</table>`);
  }
  if (!sync.reports.length && !sync.errors.length) parts.push(`<div class="note">${esc(t("sync.report.none"))}</div>`);
  $("syncbody").innerHTML = parts.join("");
  $("syncbtns").innerHTML = (sync.pending.length ? `<button id="syncdec">${esc(t("sync.btn.pending", { n: sync.pending.length }))}…</button>` : "") +
    (sync.dry && sync.reports.length && !sync.running ? `<button id="syncreal" style="border-color:var(--accent)">${esc(t("sync.report.real"))}</button>` : "") +
    `<button id="syncok">${esc(t("dialog.close"))}</button>`;
  $("syncbg").hidden = false; $("syncok").focus();
}
const closeSync = () => { $("syncbg").hidden = true; $("call").focus(); };
$("syncbtn").addEventListener("click", () => startSync());
$("syncbadge").addEventListener("click", openDecisions);
$("syncstat").addEventListener("click", () => {
  if (sync.pushWaiting && !sync.pushing) { schedulePush(0); return; }   // no network: try now
  if (sync.at && !sync.running) showSyncReport();
});
$("syncclose").addEventListener("click", closeSync);
$("syncbtns").addEventListener("click", e => {
  if (e.target.id === "syncok") closeSync();
  if (e.target.id === "syncdec") { closeSync(); openDecisions(); }
  if (e.target.id === "syncreal") { closeSync(); startSync(sync.reports.map(r => r.account), false, true); }
});

// "Awaiting decision" window: conflicts (each separately), upload errors, "sent according to QLog" but missing in Wavelog, imported
// and never sent (these two groups — selection and one decision for many at once)
function decHead(p) {
  return `<b>${esc(p.call)}</b> <span>${esc(whenUtc(p.start))}</span> <span class="meta">${esc(p.band)} ${esc(p.mode)} · ${esc(p.station)}</span>`;
}
function showDecisions() {
  const by = st => sync.pending.filter(p => p.state === st);
  const btn = (act, uuid, key) => `<button data-act="${act}" data-uuid="${esc(uuid)}">${esc(t(key))}</button>`;
  const conf = by("conflict").map(p => {
    const c = p.conflict || {};
    if (c.kind === "fields") return `<div class="dec"><div class="head">${decHead(p)}<span class="acts">${btn("keep_mine", p.uuid, "dec.keep_mine")}${btn("take_remote", p.uuid, "dec.take_remote")}</span></div>
      <table class="st"><tr><th>${esc(t("dec.field"))}</th><th>${esc(t("dec.here"))}</th><th>${esc(t("dec.wavelog"))}</th><th class="meta">${esc(t("dec.base"))}</th></tr>` +
      c.fields.map(f => `<tr><td>${esc(fieldLabel(f.field))}</td><td class="l">${esc(f.local) || "—"}</td><td class="r">${esc(f.remote) || "—"}</td><td class="meta">${esc(f.base) || "—"}</td></tr>`).join("") + `</table></div>`;
    if (c.kind === "deleted_remote") return `<div class="dec"><div class="head">${decHead(p)}<span class="acts">${btn("send_again", p.uuid, "dec.send_again")}${btn("delete_here", p.uuid, "dec.delete_here")}</span></div>
      <div class="meta">${esc(t("dec.deleted_remote"))}</div></div>`;
    return `<div class="dec"><div class="head">${decHead(p)}</div><div class="meta">${esc(p.error || "")}</div></div>`;
  }).join("");
  const errs = by("error").map(p => `<div class="dec"><div class="head">${decHead(p)}<span class="acts">${p.linked ? "" : btn("off", p.uuid, "dec.off.one")}</span></div>
    <div class="err">${esc(p.error || "")}</div><div class="meta">${esc(t("dec.error.retry"))}</div></div>`).join("");
  const group = (st, key, note) => { const list = by(st); if (!list.length) return "";
    return `<div class="decsec" data-st="${st}"><h4>${esc(t(key, { n: list.length }))}</h4><div class="note">${esc(t(note))}</div>
      <div class="bar"><label style="flex-direction:row;gap:6px;color:var(--text);margin:0"><input type="checkbox" data-all="${st}" style="width:auto"> ${esc(t("dec.all", { n: list.length }))}</label>
      <button data-bulk="send" data-st="${st}">${esc(t("dec.send"))}</button><button data-bulk="off" data-st="${st}">${esc(t("dec.off"))}</button><span class="meta" data-cnt="${st}"></span></div>
      <div class="rows">${list.map(p => `<label><input type="checkbox" data-u="${esc(p.uuid)}">${decHead(p)}</label>`).join("")}</div></div>`; };
  const html = (conf ? `<h4>${esc(t("dec.conflicts", { n: by("conflict").length }))}</h4>` + conf : "") +
    (errs ? `<h4>${esc(t("dec.errors", { n: by("error").length }))}</h4>` + errs : "") +
    group("missing", "dec.missing", "dec.missing.note") + group("hold", "dec.hold", "dec.hold.note");
  $("decbody").innerHTML = html || `<div class="note">${esc(t("dec.none"))}</div>`;
}
async function openDecisions() {
  await refreshPending(); showDecisions(); $("decbg").hidden = false;
  ($("decbody").querySelector("button, input") || $("decclose")).focus();
}
const closeDecisions = () => { $("decbg").hidden = true; $("call").focus(); };
async function decide(action, uuids) {
  if (!uuids.length) return;
  try { await dbw("resolve", { uuids, action }); }
  catch (e) { uiDialog({ title: t("dec.title"), message: t("dec.err", { err: String(e) }), cancel: null }); return; }
  // state in the log without a reload; "take from Wavelog" changes fields — then the log from the database
  if (action === "take_remote") await reloadFromDb();
  else {
    const u = new Set(uuids);
    if (action === "delete_here") { log = log.filter(q => !u.has(q.uuid)); logChanged(); }
    else for (const q of log) if (u.has(q.uuid)) { q.sync = SYNC_ACTIONS[action]; q.sync_error = null; }
    render();
  }
  await refreshPending();
}
$("decclose").addEventListener("click", closeDecisions);
$("decbody").addEventListener("click", e => {
  const b = e.target.closest("button"); if (!b) return;
  if (b.dataset.act) decide(b.dataset.act, [b.dataset.uuid]);
  if (b.dataset.bulk) {
    const sec = $("decbody").querySelector(`.decsec[data-st="${b.dataset.st}"]`);
    const uuids = [...sec.querySelectorAll("input[data-u]:checked")].map(x => x.dataset.u);
    if (!uuids.length) { uiDialog({ title: t("dec.title"), message: t("dec.nothing"), cancel: null }); return; }
    uiDialog({ title: t("dec.title"), message: t(b.dataset.bulk === "send" ? "dec.confirm.send" : "dec.confirm.off", { n: uuids.length }), ok: t(b.dataset.bulk === "send" ? "dec.send" : "dec.off") })
      .then(go => { if (go) decide(b.dataset.bulk, uuids); });
  }
});
$("decbody").addEventListener("change", e => {
  const sec = e.target.closest(".decsec"); if (!sec) return;
  if (e.target.dataset.all) sec.querySelectorAll("input[data-u]").forEach(x => { x.checked = e.target.checked; });
  const n = sec.querySelectorAll("input[data-u]:checked").length;
  sec.querySelector("[data-cnt]").textContent = n ? t("dec.checked", { n }) : "";
});
document.addEventListener("keydown", e => {
  if (e.key !== "Escape" || document.getElementById("uidlg")) return;
  if (!$("decbg").hidden) { e.preventDefault(); e.stopImmediatePropagation(); closeDecisions(); }
  else if (!$("syncbg").hidden) { e.preventDefault(); e.stopImmediatePropagation(); closeSync(); }
}, true);

// status bar in the app: where the database is and when the last backup was (orange when older than 2 days or missing);
// click → ⚙ → General (backup list). Replaced "PROTOTYPE — QSOs are saved in their own database".
let dbInfo = null;
async function refreshDbStatus() { if (!APP) return; try { dbInfo = await api("backup_list"); } catch (e) { return; } showDbStatus(); }
function showDbStatus() {
  if (!APP || !dbInfo) return;
  const sd = $("statusdata"), sn = $("statusnote"), last = dbInfo.items[0];
  const old = !last || Date.now() - new Date(last.created) > 48 * 3600000;
  sd.textContent = t("status.app.db", { path: dbInfo.db });
  sn.textContent = last ? t("status.app.backup", { when: whenUtc(last.created) }) : t("status.app.nobackup");
  sn.style.color = old ? "var(--warn)" : "var(--dim)"; sn.style.cursor = "pointer"; sn.title = t("status.app.backup.title");
}
if (APP) {
  $("statusnote").addEventListener("click", () => { setSec = "general"; openSettings(); });
  window.__TAURI__.event.listen("backup", () => { backups = null; refreshDbStatus(); });
  refreshDbStatus();
}

// ---------- WSJT-X over UDP (step 5, wsjtx.rs) ----------
// Listening on several addresses (e.g. multicast 224.0.0.222:2239 — WSJT-X SQ8BWM, together with GridTracker; 127.0.0.1:2238 —
// WSJT-X SQ8BWA — stored in settings). A QSO from "Logged ADIF" is saved by the backend and sent via the "qso" event — here
// into the log and right away to Wavelog. Status bar: WSJT-X instances seen in the last 30 s, listen error, last saved QSO.
// Default is 127.0.0.1:2237 alone — the WSJT-X port of a fresh install; this computer only, so the Windows firewall does not
// ask (the earlier default multicast 224.0.0.222:2239 = listening on all interfaces → firewall prompt at first start).
const UDP_DEFAULT = { enabled: true, listeners: ["127.0.0.1:2237"] };
let udpCfg = Object.assign({}, UDP_DEFAULT, JSON.parse(localStorage.getItem("log4wave-udp-in") || "{}"));
const wsjtx = { listeners: {}, seen: {}, last: null, grid: {} };   // grid: instance → the program's mismatching locator
function wsjtxStatus() {
  const el = $("wsjtxstat"); if (!el) return;
  const now = Date.now(), live = Object.entries(wsjtx.seen).filter(([, s]) => now - s.at < 30000);
  const bad = Object.entries(wsjtx.listeners).filter(([, l]) => !l.ok);
  const parts = live.map(([id, s]) => t("wsjtx.status.seen", { id: s.de || id, mode: s.mode || "", f: s.dial_hz ? (s.dial_hz / 1e6).toFixed(3) : "" }).trim());
  if (wsjtx.last && now - wsjtx.last.at < 120000) parts.push(t("wsjtx.status.logged", { call: wsjtx.last.call, st: wsjtx.last.st }));
  if (bad.length) parts.unshift(t("wsjtx.status.bad", { n: bad.length }));
  // locator in the program differs from the active location (the QSO is saved in the location) — to be fixed in the program
  const gw = Object.entries(wsjtx.grid).filter(([, g]) => now - g.at < 3600000);
  for (const [id, g] of gw) parts.unshift(t("wsjtx.status.grid", { id: (wsjtx.seen[id] && wsjtx.seen[id].de) || id, program: g.program, location: g.location }));
  el.hidden = !parts.length || !udpCfg.enabled;
  el.textContent = parts.join(" · ");
  el.className = bad.length || gw.length ? "bad" : live.some(([, s]) => s.transmitting) ? "tx" : "";
  el.title = gw.length ? t("wsjtx.status.grid.title") : t("wsjtx.status.title");
}
function onWsjtx(p) {
  if (p.type === "listen") wsjtx.listeners[p.listener] = { ok: p.ok, error: p.error };
  else if (p.type === "seen") wsjtx.seen[p.id] = { ...p, at: Date.now() };
  else if (p.type === "logged" && p.uuid) {
    wsjtx.last = { call: p.call, st: p.st, at: Date.now() };
    if (p.grid) wsjtx.grid[p.id || "?"] = { ...p.grid, at: Date.now() }; else delete wsjtx.grid[p.id || "?"];
  }
  else if (p.type === "logged" && p.error) dbError(t("wsjtx.err", { call: p.call }), p.error);
  wsjtxStatus();
  if (!$("setbg").hidden && setSec === "udp" && $("udpinstat")) $("udpinstat").innerHTML = udpInStatHtml();   // fields unchanged
}
// new QSO from WSJT-X: into the log (in its place), highlighted, and right away to Wavelog
function onQsoAdded(q) {
  if (log.some(x => x.uuid === q.uuid)) return;
  const n = { ...q, end_time: q.end_time || q.start_time, _id: nextId++, sync: q.sync || "wait" };
  log.push(n); markFresh(n);
  log.sort((a, b) => b.start_time.localeCompare(a.start_time));
  logChanged(); render(); schedulePush();
}
function udpInStatHtml() {
  return `<table class="st">` + Object.entries(wsjtx.listeners).map(([l, s]) => `<tr><td style="font-family:var(--font-mono)">${esc(l)}</td>` +
    `<td style="color:var(${s.ok ? "--ok" : "--bad"})">${esc(s.ok ? t("settings.udp.listening") : s.error || "")}</td></tr>`).join("") +
    Object.entries(wsjtx.seen).map(([id, s]) => `<tr><td>${esc(id)}</td><td>${esc(t("settings.udp.seen", { de: s.de || "—", mode: s.mode || "—",
      f: s.dial_hz ? (s.dial_hz / 1e6).toFixed(6) : "—", ago: Math.round((Date.now() - s.at) / 1000) }))}</td></tr>`).join("") + `</table>`;
}
function applyUdp() {
  localStorage.setItem("log4wave-udp-in", JSON.stringify(udpCfg));
  wsjtx.listeners = {};
  if (APP) api("udp_config", { cfg: udpCfg }).catch(() => {});
  wsjtxStatus();
}
if (APP) {
  window.__TAURI__.event.listen("wsjtx", ev => onWsjtx(ev.payload));
  window.__TAURI__.event.listen("qso", ev => { if (ev.payload.type === "added") onQsoAdded(ev.payload.qso); });
  $("wsjtxstat").addEventListener("click", () => { setSec = "udp"; openSettings(); });
  setInterval(wsjtxStatus, 10000);   // instances disappear from the bar after 30 s of silence
  setTimeout(applyUdp, 0);
}

// ---------- sending QSOs over UDP (step 6, udp_out.rs) ----------
// Targets: RadioDyplom Bridge, HamConnect, GridTracker… — each with its own port (a shared datagram reaches only one
// listener). A new QSO (from the window and from WSJT-X) is sent automatically; "Send via UDP" for the selected ones. Targets are off by default —
// enabling one is a conscious decision (during an event the port serves real work).
const UDP_OUT_DEFAULT = [{ name: "RadioDyplom Bridge", host: "127.0.0.1", port: 12060, format: "adif", enabled: false, profiles: [], ascii: false, from_udp: false }];
var udpOut = JSON.parse(localStorage.getItem("log4wave-udp-out") || "null") || UDP_OUT_DEFAULT.map(x => ({ ...x }));
const udpLast = { at: 0, text: "", bad: false };
function applyUdpOut() {
  setTimeout(showSendBtns, 0);
  localStorage.setItem("log4wave-udp-out", JSON.stringify(udpOut));
  if (APP) api("udp_out_config", { targets: udpOut }).catch(() => {});
  showSelBar();
}
function udpStatus() {
  const el = $("udpstat"); if (!el) return;
  // paused upload — permanently in the status bar (easy to forget and lose QSOs during an event)
  if (APP && !udpAuto && udpOut.some(x => x.enabled)) { el.hidden = false; el.textContent = t("udp.paused"); el.className = "bad"; el.title = t("udp.paused.title"); return; }
  el.hidden = !udpLast.text || Date.now() - udpLast.at > 120000;
  el.textContent = udpLast.text; el.className = udpLast.bad ? "bad" : ""; el.title = t("udp.status.title");
}
// upload toggles in the top bar: Wavelog — for new QSOs (formerly the #sync checkbox, on after
// start-up); UDP — pauses sending new QSOs to UDP targets (window and WSJT-X), visible only with a target enabled
let udpAuto = true;
function showSendBtns() {
  const wl = $("sync").checked;
  $("wltog").classList.toggle("off", !wl); $("wltog").title = t(wl ? "send.wl.on" : "send.wl.off");
  const targets = udpOut.filter(x => x.enabled);
  $("udptog").hidden = !APP || !targets.length;
  $("udptog").classList.toggle("off", !udpAuto);
  $("udptog").title = t(udpAuto ? "send.udp.on" : "send.udp.off", { to: targets.map(x => x.name).join(", ") });
  udpStatus();
}
$("wltog").addEventListener("click", () => { $("sync").checked = !$("sync").checked; showSendBtns(); $("call").focus(); });
$("udptog").addEventListener("click", () => { udpAuto = !udpAuto; if (APP) api("udp_out_auto", { on: udpAuto }).catch(() => {}); showSendBtns(); $("call").focus(); });
setTimeout(showSendBtns, 0);
function onUdp(p) {
  const bad = p.error || (p.sent || []).filter(s => !s.ok);
  const ok = (p.sent || []).filter(s => s.ok).map(s => s.target);
  if (p.error || bad.length) {
    udpLast.text = t("udp.status.err", { call: p.call, err: p.error || bad.map(s => `${s.target}: ${s.error}`).join("; ") }); udpLast.bad = true;
  } else { udpLast.text = t("udp.status.ok", { call: p.call, to: ok.join(", ") }); udpLast.bad = false; }
  udpLast.at = Date.now(); udpStatus();
  const q = log.find(x => x.uuid === p.uuid); if (q && ok.length) q.udp = true;
}
if (APP) {
  window.__TAURI__.event.listen("udp", ev => onUdp(ev.payload));
  $("udpstat").addEventListener("click", () => { setSec = "udp"; openSettings(); });
  setInterval(udpStatus, 15000);
  setTimeout(applyUdpOut, 0);
}
// which targets get which QSOs — the same filter as udp_out::send for a manual send: target enabled, the QSO's station callsign
// among the target's callsigns (empty list = all). The dialog used to list every enabled target, including ones the
// selected QSO was not going to (SP0TEST on SQ8BWM — RadioDyplom Bridge only for SQ8BWA and SP0PYL).
function udpPlan(qs) {
  const st = q => String(q.st || "").trim().toUpperCase();
  const targets = (udpOut || []).filter(x => x.enabled)
    .map(x => ({ x, qs: qs.filter(q => !(x.profiles || []).length || x.profiles.some(p => String(p).trim().toUpperCase() === st(q))) }))
    .filter(r => r.qs.length);
  const covered = new Set(targets.flatMap(r => r.qs));
  return { targets, qs: qs.filter(q => covered.has(q)), skipped: qs.filter(q => !covered.has(q)) };
}
$("udpbtn").addEventListener("click", async () => {
  const plan = udpPlan(log.filter(x => sel.has(x._id))), qs = plan.qs;
  if (!qs.length) return;   // button hidden when nothing would go (showSelBar) — here only a safeguard
  const to = plan.targets.map(r => `${r.x.name} (${r.x.host}:${r.x.port}) — ${t("udp.resend.n", { n: r.qs.length })}`).join(", ");
  const skip = Object.entries(plan.skipped.reduce((m, q) => (m[q.st || "?"] = (m[q.st || "?"] || 0) + 1, m), {})).map(([c, n]) => n > 1 ? `${c} ×${n}` : c);
  const message = t("udp.resend.message", { to }) + (skip.length ? "\n" + t("udp.resend.skip", { n: plan.skipped.length, list: skip.join(", ") }) : "");
  if (!(await uiDialog({ title: t("udp.resend.title", { n: qs.length }), message, ok: t("udp.resend.ok") }))) return;
  try {
    const r = await api("udp_resend", { uuids: qs.map(x => x.uuid) });
    udpLast.text = r.errors.length ? t("udp.status.err", { call: t("udp.resend.n", { n: qs.length }), err: r.errors.join("; ") }) : t("udp.resend.done", { n: r.sent });
    udpLast.bad = r.errors.length > 0; udpLast.at = Date.now(); udpStatus();
  } catch (e) { dbError(t("udp.resend.title", { n: qs.length }), e); }
});
function udpOutHtml() {
  // target card in two rows (fields did not fit in a table); saved with the "Apply" button
  const row = (x, i) => `<div class="udpt" data-udp="${i}"><div class="r1">
      <input type="checkbox" data-uk="enabled"${x.enabled ? " checked" : ""} title="${esc(t("settings.udp.on"))}">
      <input type="text" data-uk="name" value="${esc(x.name)}" placeholder="${esc(t("settings.udp.target"))}">
      <input type="text" data-uk="addr" value="${esc(x.host + ":" + x.port)}" spellcheck="false" style="font-family:var(--font-mono)" title="${esc(t("settings.udp.addr"))}">
      <select data-uk="format" title="${esc(t("settings.udp.format"))}"><option value="adif"${x.format === "adif" ? " selected" : ""}>ADIF</option><option value="wsjtx"${x.format === "wsjtx" ? " selected" : ""}>WSJT-X</option></select>
      <button data-udpdel="${i}" style="border-color:var(--bad);color:var(--bad)" title="${esc(t("settings.udp.del"))}">✕</button></div>
    <div class="r2">${esc(t("settings.udp.prof"))}: ${[...new Set([...PROFILES, ...(x.profiles || [])])].map(p =>
      `<label><input type="checkbox" data-ukp="${esc(p)}"${!(x.profiles || []).length || x.profiles.includes(p) ? " checked" : ""}> ${esc(p)}</label>`).join("")}
      <label><input type="checkbox" data-uk="ascii"${x.ascii ? " checked" : ""}> ${esc(t("settings.udp.ascii"))}</label>
      <label title="${esc(t("settings.udp.fromudp.title"))}"><input type="checkbox" data-uk="from_udp"${x.from_udp ? " checked" : ""}> ${esc(t("settings.udp.fromudp"))}</label></div></div>`;
  return `<fieldset${APP ? "" : " disabled"}><legend>${esc(t("settings.udp.out"))}</legend>
    <div id="udpout">${udpOut.map(row).join("")}</div>
    <div style="margin-top:2px;display:flex;gap:6px"><button id="udpadd">${esc(t("settings.udp.add"))}</button><button id="udpoutapply">${esc(t("settings.cat.apply"))}</button></div>
    <div class="note" id="udpoutmsg" style="color:var(--warn)">${esc(udpDupMsg(udpOut))}</div>
    <div class="note">${esc(t("settings.udp.out.note"))}</div><div class="note">${esc(t("settings.udp.note"))}</div></fieldset>`;
}
function udpDupMsg(list) {
  const ports = list.filter(x => x.enabled).map(x => x.host + ":" + x.port), dup = [...new Set(ports.filter((p, i) => ports.indexOf(p) !== i))];
  return dup.length ? t("settings.udp.dup", { addr: dup.join(", ") }) : "";
}
// target station callsigns (checkboxes instead of a text field): all ticked — [] ("all", including new callsigns)
function udpProfiles(tr) {
  const boxes = [...tr.querySelectorAll("[data-ukp]")], on = boxes.filter(b => b.checked).map(b => b.dataset.ukp);
  return on.length === boxes.length ? [] : on;
}
function readUdpOut() {
  const out = [], errs = [], noprof = [];
  for (const tr of document.querySelectorAll("#udpout [data-udp]")) {
    const g = k => tr.querySelector(`[data-uk="${k}"]`);
    const m = g("addr").value.trim().match(/^(.+):(\d{1,5})$/);
    const port = m ? Number(m[2]) : 0;
    if (!m || port < 1 || port > 65535) { errs.push(g("addr").value || "—"); continue; }
    if (tr.querySelectorAll("[data-ukp]").length && !tr.querySelector("[data-ukp]:checked")) { noprof.push(g("name").value.trim() || m[0]); continue; }
    out.push({ name: g("name").value.trim() || m[0], host: m[1].trim(), port, format: g("format").value, enabled: g("enabled").checked,
      profiles: udpProfiles(tr), ascii: g("ascii").checked, from_udp: g("from_udp").checked });
  }
  return { out, errs, noprof };
}

// ---------- DX Cluster (step 7, dxcluster.rs) ----------
// Telnet to a node (login with a callsign, `sh/dx 30` at start); spots in a tab next to Map. Per spot: new callsign / worked,
// but not on this band / worked on the band (from my log), my callsign spotted — highlighted. Click: radio (frequency
// and mode via CAT) + callsign into the form. Radio on a spot frequency — its callsign as a grey hint in the callsign field,
// Tab types it in. Stage 2: new country (DXCC), a separate window / strip on the right.
const DXC_BANDS_DEFAULT = ["80m", "40m", "30m", "20m", "17m", "15m", "12m", "10m", "6m"];   // like the cluster filter in QLog
// default server: hamqth.com:7300 — DXSpider OK2CQR-1; hint list — servers from QLog's list
const DXC_SERVERS = ["hamqth.com:7300", "dxcluster.sp6pws.pl:7300", "cluster.sota.org.uk:7300", "s50clx.infrax.si:41112", "w3lpl.net:7373", "hamalert.org:7300", "dxfun.com:8000"];
// place: "side" — strip to the right of the log (full height; default — in the tab the log became very short),
// "tab" — tab next to Map in the contact panel, "none" — no list, the connection stays (callsign hint
// and "Spotting you" keep working)
const DXC_DEFAULT = { place: "side", enabled: true, host: "hamqth.com", port: 7300, call: "", commands: ["sh/dx 30"], maxAge: 30, bands: DXC_BANDS_DEFAULT, cats: ["CW", "SSB", "DIGI"],
  // spots also from programme services (spotsrc.rs) — off by default, selectable in settings and in the list menu
  sources: { pota: false, wwff: false, llota: false } };
const SPOT_SOURCES = [["pota", "POTA"], ["wwff", "WWFF"], ["llota", "LLOTA"]];
let dxcCfg = Object.assign({}, DXC_DEFAULT, JSON.parse(localStorage.getItem("log4wave-dxc") || "{}"));
var dxc = { spots: [], connected: false, server: "", error: "", lines: [], mine: null, timer: null, suggest: "", src: {} };
dxcCfg.sources = { ...DXC_DEFAULT.sources, ...(dxcCfg.sources || {}) };
// switch for the whole spot window (one switch for the window plus per-source switches in settings and in the menu, kept
// in sync): `on` — the window and all sources, `enabled` — just the DX Cluster connection (one of the
// sources, next to POTA / WWFF / LLOTA). Formerly `enabled: false` turned everything off — that is now the window switch.
function dxcMigrate(c) { if (c.on === undefined) { c.on = c.enabled !== false; if (!c.on) c.enabled = true; } return c; }
dxcMigrate(dxcCfg);
// one place of change for settings and the right-click menu — both read dxcCfg, so they agree
function setSpotsWindow(on) {
  dxcCfg = { ...dxcCfg, on }; if (!on) { dxc.spots = []; dxc.src = {}; }
  applyDxc(); dxcSettingsMsg();
}
function setCluster(on) {
  dxcCfg = { ...dxcCfg, enabled: on }; if (!on) dxc.spots = dxc.spots.filter(s => s.source);   // spots from the cluster — no source
  applyDxc(); dxcSettingsMsg();
}
// enabling / disabling a source (settings, right-click menu on the spot list)
function setSpotSource(k, on) {
  dxcCfg = { ...dxcCfg, sources: { ...dxcCfg.sources, [k]: on } }; localStorage.setItem("log4wave-dxc", JSON.stringify(dxcCfg));
  if (!on) { const name = SPOT_SOURCES.find(x => x[0] === k)[1]; dxc.spots = dxc.spots.filter(s => s.source !== name); delete dxc.src[name]; }
  sendSpotSources(); renderSpots(); dxcSuggest();
}
function sendSpotSources() {
  if (APP) api("spot_sources", { cfg: spotsOn() ? dxcCfg.sources : { pota: false, wwff: false, llota: false } }).catch(() => {});
}
const spotsOn = () => APP && dxcCfg.on !== false;   // spot window (list, callsign hint, spots on the map)
const dxcOn = () => spotsOn() && dxcCfg.enabled && !!dxcCfg.host;   // connection to the DX Cluster
const spotSrcOn = () => SPOT_SOURCES.filter(([k]) => dxcCfg.sources[k]).map(([, n]) => n);
// login callsign: by default the first profile with "-2" — the node drops an earlier connection with the same callsign, so the logger
// and QLog (both SQ8BWM) disconnected each other every dozen or so seconds; a callsign with "-N" is a separate connection
const dxcLogin = () => (dxcCfg.call || (PROFILES[0] ? PROFILES[0] + "-2" : "")).toUpperCase();
// Without a login callsign the backend does not connect to the cluster at all (answers "off") — fresh install: no callsign
// in settings and no callsigns in the database. Then not an endless "Connecting…" (seen on Windows), but what to do.
const dxcNoCall = () => dxcOn() && !dxcLogin();
const dxcStateText = () => dxc.connected ? dxc.server : dxcNoCall() ? t("dxc.nocall")
  : dxc.error ? t("dxc.lost", { err: dxc.error }) : t("dxc.connecting", { server: `${dxcCfg.host}:${dxcCfg.port}` });
const DXC_CAT_KEY = { CW: "dxc.cat.CW", SSB: "dxc.cat.SSB", DIGI: "dxc.cat.DIGI" };
const DXC_ST_KEY = { new: "dxc.st.new", band: "dxc.st.band", worked: "dxc.st.worked" };
// digital windows (kHz) — FT8 / FT4 / JS8 on typical frequencies; CW segments per the IARU R1 band plan
const DIGI_KHZ = [1840, 3573, 3575, 5357, 7074, 7047.5, 7078, 10136, 10140, 14074, 14080, 14078, 18100, 18104, 21074, 21140, 24915, 24919, 28074, 28180, 50313, 50318, 50323];
const CW_SEG = [[1800, 1838], [3500, 3570], [7000, 7040], [10100, 10130], [14000, 14070], [18068, 18095], [21000, 21070], [24890, 24915], [28000, 28070], [50000, 50100]];
function spotCat(s) {
  const c = " " + (s.comment || "").toUpperCase() + " ";
  if (/\b(FT8|FT4|JS8|RTTY|PSK\d*|MSK144|Q65|JT65|FST4|OLIVIA|SSTV|DIGI)\b/.test(c)) return "DIGI";
  if (/\bCW\b/.test(c)) return "CW";
  if (/\b(SSB|USB|LSB|AM|FM)\b/.test(c)) return "SSB";
  if (DIGI_KHZ.some(k => Math.abs(s.freq_khz - k) <= 3)) return "DIGI";
  return CW_SEG.some(([a, b]) => s.freq_khz >= a && s.freq_khz < b) ? "CW" : "SSB";
}
// mode in the logger and in the radio for a spot
function spotModes(s) {
  const c = (s.comment || "").toUpperCase(), cat = spotCat(s);
  if (cat === "CW") return { log: "CW", rig: "CW" };
  if (cat === "DIGI") { const m = (c.match(/\b(FT8|FT4|RTTY)\b/) || [])[1]; return { log: m || "FT8", rig: m === "RTTY" ? "RTTY" : "PKTUSB" }; }
  const side = s.freq_khz < 10000 ? "LSB" : "USB";
  return { log: side, rig: side };
}
// worked? from my log: callsign → bands (cached until the log changes)
let workedMemo = { ver: -1, map: new Map() };
function workedBands(call) {
  if (workedMemo.ver !== logVersion) {
    const m = new Map();
    for (const q of log) { const k = (q._cu ??= q.callsign.toUpperCase()); if (!m.has(k)) m.set(k, new Set()); m.get(k).add(q.band); }
    workedMemo = { ver: logVersion, map: m };
  }
  return workedMemo.map.get(call);
}
// ---- DXCC country of a spot (cty.csv, cty.rs) and countries worked from my log ----
let cty = null;   // { entities: [[prefix, name, dxcc, continent, cq, itu]], prefixes: {prefix: i}, exact: {callsign: i} }
const ctyMemo = new Map();
const NO_DXCC_SUFFIX = new Set(["MM", "AM"]);   // maritime / aeronautical mobile — outside DXCC countries
const PLAIN_SUFFIX = /^(P|M|R|QRP|QRPP|A|B|LH|LGT|J|E|\d|\d+W)$/;   // /P /M /QRP /8 /10W… — do not change the country
function ctyIndex(call) {
  if (!cty) return null;
  const c = call.toUpperCase();
  if (ctyMemo.has(c)) return ctyMemo.get(c);
  const pfx = s => { for (let n = s.length; n > 0; n--) { const i = cty.prefixes[s.slice(0, n)]; if (i !== undefined) return i; } return null; };
  let r = null;
  if (cty.exact[c] !== undefined) r = cty.exact[c];
  else {
    const parts = c.split("/").filter(Boolean);
    if (parts.slice(1).some(p => NO_DXCC_SUFFIX.has(p))) r = null;                  // /MM, /AM — outside countries
    else {
      // suffix (/P, /M, /QRP, /10W…) only AFTER the callsign — "M/SP3JHZ" is the England prefix, not /M (checked against the log)
      const rest = parts.filter((p, k) => k === 0 || !PLAIN_SUFFIX.test(p));
      // two parts: the country prefix is the shorter one, and with equal length the FIRST one (DL/SP9JMP, SP9JMP/DL, VP2V/K0NR)
      let base = rest[0] || "", other = null;
      if (rest.length > 1) {
        const [a, b2] = rest, cand = a.length <= b2.length ? a : b2;
        base = cand === a ? b2 : a;
        if (cand.length <= 4 && (cty.exact[cand] !== undefined || pfx(cand) !== null)) other = cand;
      }
      // a digit after the slash changes the call area (R9KC/6 → R6KC — European Russia; SP9JMP/8 → SP8JMP)
      const digit = parts.slice(1).find(p => /^\d$/.test(p));
      if (digit && !other) base = base.replace(/\d/, digit);
      if (other) r = cty.exact[other] ?? pfx(other);
      else if (cty.exact[base] !== undefined) r = cty.exact[base];
      else {
        r = pfx(base);
        // KG4: Guantanamo only with a two-letter suffix (KG4AB); KG4ABC / KG4A — USA (a rule outside cty.csv)
        if (r !== null && cty.entities[r][0] === "KG4" && /^KG4[A-Z]+$/.test(base) && base.length !== 5) r = pfx("K");
      }
    }
  }
  ctyMemo.set(c, r);
  return r;
}
const ctyEnt = call => { const i = ctyIndex(call); return i === null ? null : cty.entities[i]; };
let dxccMemo = { ver: -1, map: new Map() };
function workedDxcc() {   // DXCC number → bands with a QSO
  if (dxccMemo.ver !== logVersion || dxccMemo.cty !== cty) {
    const m = new Map();
    for (const q of log) {
      const d = q.dxcc ?? (ctyEnt(q.callsign) || [])[2];
      if (d == null) continue;
      if (!m.has(d)) m.set(d, new Set()); m.get(d).add(q.band);
    }
    dxccMemo = { ver: logVersion, cty, map: m };
  }
  return dxccMemo.map;
}
// spot country state: new — never, band — worked but not on this band, ok — worked on the band; null — unknown
function spotDxcc(s) {
  const e = ctyEnt(s.call); if (!e) return null;
  const b = workedDxcc().get(e[2]);
  return { e, st: !b ? "new" : b.has(s.band) ? "ok" : "band" };
}
const DXCC_ST_KEY = { new: "dxc.dxcc.new", band: "dxc.dxcc.band", ok: "dxc.dxcc.ok" };
if (APP) setTimeout(() => api("cty_table").then(t => { cty = t; ctyMemo.clear(); renderSpots(); }).catch(() => {}), 0);
if (APP) {
  setTimeout(() => api("ref_catalogs").then(applyCatalogs).catch(() => {}), 0);
  window.__TAURI__.event.listen("catalogs", ev => { applyCatalogs(ev.payload.info); refCatMsg = ev.payload.results.filter(r => r.error).map(r => r.error).join("; "); if (!$("setbg").hidden && $("refcatmsg")) $("refcatmsg").textContent = refCatalogsMsg(); });
}
function spotAt(s) {
  if (!s.time) return Date.now();
  const now = new Date(), d = s.date ? new Date(`${s.date}T${s.time.slice(0, 2)}:${s.time.slice(2)}:00Z`)
    : new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate(), +s.time.slice(0, 2), +s.time.slice(2)));
  if (!s.date && d - now > 10 * 60000) d.setUTCDate(d.getUTCDate() - 1);   // "2355Z" just after midnight — yesterday
  return d.getTime();
}
function onDxc(p) {
  if (p.type === "spot") {
    const s = { ...p, at: spotAt(p), band: bandOf(p.freq_khz / 1000), cat: spotCat(p) };
    dxc.spots = dxc.spots.filter(x => !(x.call === s.call && Math.abs(x.freq_khz - s.freq_khz) < 1));
    dxc.spots.unshift(s);
    if (dxc.spots.length > 600) dxc.spots.length = 600;
    if (s.live && PROFILES.includes(s.call)) { dxc.mine = s; dxcStatus(); }
    clearTimeout(dxc.timer); dxc.timer = setTimeout(() => { renderSpots(); dxcSuggest(); }, 250);
    return;
  }
  if (p.type === "source") {   // spot source state (POTA, WWFF, LLOTA): spot count, error
    dxc.src[p.source] = p; if (!$("setbg").hidden && $("dxcsrcmsg")) $("dxcsrcmsg").textContent = spotSrcMsg(); return;
  }
  if (p.type === "state") { dxc.connected = true; dxc.server = p.server; dxc.error = ""; }
  else if (p.type === "lost") { dxc.connected = false; dxc.error = p.error || ""; }
  else if (p.type === "off") { dxc.connected = false; dxc.error = ""; }
  else if (p.type === "line") { dxc.lines.push(p.text); if (dxc.lines.length > 30) dxc.lines.shift(); }
  else if (p.type === "sent" || p.type === "send_error") {
    dxc.note = { text: p.type === "sent" ? t("dxc.spot.sent", { line: p.text }) : t("dxc.spot.err", { line: p.text, err: p.error }), bad: p.type !== "sent", at: Date.now() };
    dxcStatus(); return;
  }
  showSelBar();
  renderSpots();
  if (!$("setbg").hidden && setSec === "dxc" && $("dxcmsg")) {   // only the state and the server rows — fields unchanged
    const [c, txt] = dxcMsg(); $("dxcmsg").style.color = `var(${c})`; $("dxcmsg").textContent = txt;
    $("dxclines").hidden = !dxc.lines.length; $("dxclines").textContent = dxc.lines.slice(-12).join("\n");
  }
}
function dxcStatus() {
  const el = $("dxcstat"), m = dxc.mine, n = dxc.note;
  // the spot send result (2 min) takes precedence over "Spotting you" (15 min)
  if (n && Date.now() - n.at < 120000) { el.hidden = false; el.textContent = n.text; el.title = ""; el.className = n.bad ? "bad" : ""; return; }
  el.className = "";
  el.hidden = !m || Date.now() - m.at > 15 * 60000;
  if (m) { el.textContent = t("dxc.mine", { call: m.call, f: m.freq_khz.toFixed(1), by: m.spotter }); el.title = m.comment || ""; }
}
// cluster command: one field with a ready command — for a QSO the spot "DX <kHz> <callsign> <mode>" to adjust, or
// any other (sh/dx 20, sh/wwv…); a character counter, for a spot also for the comment (DXSpider trims it to 30 characters)
// (instead of three fields — the form fell apart — and with room for custom commands)
function spotCmd(q) {
  if (!q) return "";
  const m = ["USB", "LSB"].includes(q.submode) || q.mode === "SSB" ? "SSB" : (q.submode || q.mode || "");
  if (!q.callsign) return `DX ${q.freq ? (q.freq * 1000).toFixed(1) : ""} `;   // spot from the radio bar, nothing in the form yet — the callsign comes next
  return `DX ${q.freq ? (q.freq * 1000).toFixed(1) : ""} ${q.callsign}${m ? " " + m : ""}`;
}
function spotDialog(q) {
  const bg = document.createElement("div");
  bg.id = "spotdlg"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
  bg.innerHTML = `<div class="box" style="width:min(620px,90vw);display:grid;gap:8px">
    <h3 style="margin:0">${esc(t("dxc.cmd.title"))}</h3>
    <input id="spcmd" value="${esc(spotCmd(q))}" spellcheck="false" style="font-family:var(--font-mono);font-size:15px">
    <div class="note" id="spcount" style="font-family:var(--font-mono)"></div>
    <div class="note">${esc(t("dxc.cmd.note", { login: dxcLogin(), server: dxc.server }))}</div>
    <div style="display:flex;gap:8px;justify-content:flex-end"><button id="spcancel">${esc(t("dialog.cancel"))}</button>
      <button id="spsend" style="border-color:var(--accent)">${esc(t("dxc.cmd.send"))}</button></div></div>`;
  const prev = document.activeElement;
  document.body.appendChild(bg);
  const count = () => {
    const v = $("spcmd").value.trim(), dx = v.match(/^DX\s+\S+\s+\S+\s*(.*)$/i);
    // limits checked in the DXSpider sources (mojo b9bc2369df): the whole command ≤ 512 characters ($maxcmdlth — longer ones
    // the node rejects); the comment is passed on in full, but in the "DX de" line the receiver sees 30 characters (at 80 columns)
    const cm = dx ? dx[1].length : null, over = cm !== null && cm > 30, long = v.length > 512;
    $("spcount").innerHTML = `<span style="color:var(${long ? "--bad" : "--dim"})">${esc(t("dxc.cmd.count", { n: v.length }))}</span>` +
      (cm !== null ? ` · <span style="color:var(${over ? "--bad" : "--dim"})">${esc(t("dxc.cmd.comment", { n: cm }))}</span>` : "");
    $("spsend").disabled = !v || long;
    return long ? "" : v;
  };
  const close = () => { bg.remove(); if (prev && prev.focus) prev.focus(); };
  const send = () => { const l = count(); if (!l) return; api("dxc_send", { line: l }).catch(e => { dxc.note = { text: String(e), bad: true, at: Date.now() }; dxcStatus(); }); close(); };
  bg.addEventListener("input", count);
  bg.addEventListener("click", e => e.stopPropagation());
  bg.addEventListener("keydown", e => { e.stopPropagation(); if (e.key === "Escape") { e.preventDefault(); close(); } if (e.key === "Enter") { e.preventDefault(); send(); } });
  $("spcancel").addEventListener("click", close); $("spsend").addEventListener("click", send);
  count(); const inp = $("spcmd"); inp.focus(); inp.setSelectionRange(inp.value.length, inp.value.length);
}
$("dxspotbtn").addEventListener("click", () => spotDialog(log.find(x => sel.has(x._id))));
$("spots").addEventListener("click", e => { if (e.target.id === "spotlast") spotDialog(log[0]); });
function visibleSpots() {
  const maxAge = (Number(dxcCfg.maxAge) || 30) * 60000, now = Date.now(), bands = new Set(dxcCfg.bands), cats = new Set(dxcCfg.cats);
  return dxc.spots.filter(s => now - s.at <= maxAge && bands.has(s.band) && cats.has(s.cat) && (!dxcCfg.needOnly || ["new", "band"].includes(spotDxcc(s)?.st)));
}
// the list in the right strip or in the tab — the same element moved between places
function placeSpots() {
  const side = spotsOn() && dxcCfg.place === "side", el = $("spots");
  if (side && el.parentElement.id !== "spotside") $("spotside").appendChild(el);
  if (!side && el.parentElement.id !== "infowrap") $("infowrap").appendChild(el);
  $("spotside").hidden = !side;
  const tab = spotsOn() && dxcCfg.place === "tab";
  $("spotstab").hidden = !tab; $("infotabs").classList.toggle("has-spots", tab); $("infowrap").classList.toggle("spots-tab", tab);
  if (!tab && $("infowrap").classList.contains("tab-spots")) setInfoTab("map");
  return side || tab;
}
// list header: cluster state, and without a cluster — sources from services (dot colour: working / error / waiting)
function spotsHead() {
  if (dxcOn()) return [dxc.connected ? "ok" : dxc.error || dxcNoCall() ? "bad" : "", dxcStateText()];
  const on = spotSrcOn();
  if (!on.length) return ["", t("dxc.nosrc")];
  const st = on.map(n => dxc.src[n]);
  return [st.some(x => x && x.ok) ? "ok" : st.some(x => x && !x.ok) ? "bad" : "", t("dxc.nocluster", { src: on.join(" · ") })];
}
function renderSpots() {
  if (mapLayers.spots && $("map").classList.contains("osm")) { setTimeout(osmMap, 0); clearTimeout(renderSpots.ask); renderSpots.ask = setTimeout(askSpotGrids, 500); }
  const el = $("spots"); if (!el) return;
  if (!placeSpots()) return;   // list not shown (cluster off or "do not show") — nothing to draw
  const all = visibleSpots(), fk = freq * 1000, sq = spotQuery(), vis = sq.pos.length || sq.neg.length ? all.filter(s => spotMatch(s, sq)) : all;
  const [hc, ht] = spotsHead();
  const head = `<div class="head"><span class="${hc}">●</span><span class="srv" title="${esc(ht)}">${esc(ht)}</span>
    <span style="margin-left:auto">${esc(t("dxc.count", { n: vis.length }))}${vis.length !== all.length ? esc(" / " + all.length) : ""}</span>
    <button id="spotfind" class="${spotFindOpen ? "on" : ""}" title="${esc(t("dxc.search.btn"))}">🔍</button>${dxc.connected && log.length ? `<button id="spotlast" title="${esc(t("dxc.spot.last.title", { call: log[0].callsign }))}">${esc(t("dxc.spot.last"))}</button>` : ""}</div>`;
  const need = [];   // references from comments without a name yet — one request after drawing
  const rows = vis.slice(0, 200).map(s => {
    const wb = workedBands(s.call), st = !wb ? "new" : wb.has(s.band) ? "worked" : "band";
    const dx = spotDxcc(s);
    // names of parks, areas, summits from catalogues for references in a comment (tooltips in the spot list did not
    // show the park name) — the same rules as when inserting a spot into the form (spotRefs)
    const rs = s.comment ? parseRefs(spotRefs(s.comment).join(" ")) : [];
    need.push(...rs);
    const names = rs.map(r => { const n = refName(r); return n ? `${r.prog} ${r.ref}: ${n}` : ""; }).filter(Boolean);
    const tip = (names.length ? names.join("\n") + "\n" : "") + t(DXC_ST_KEY[st]) + (dx ? ` · ${dx.e[1]}: ${t(DXCC_ST_KEY[dx.st], { band: s.band })}` : "") + (s.grid ? ` · ${s.grid}` : "") + ` · ${t("dxc.by", { by: s.spotter })}`;
    return `<tr class="sp-${st}${PROFILES.includes(s.call) ? " mine" : ""}" data-spot="${esc(s.call)}|${s.freq_khz}" title="${esc(tip)}">` +
      `<td>${esc(new Date(s.at).toISOString().slice(11, 16))}</td><td style="text-align:right">${esc(s.freq_khz.toFixed(1))}</td>` +
      `<td class="c">${hlAny(s.call, sq.pos)}${s.source ? `<span class="spsrc" title="${esc(t("dxc.src.title", { src: s.source }))}">${esc(s.source[0])}</span>` : ""}</td>` + (dx ? `<td class="dx dx-${dx.st}" title="${esc(dx.e[1] + " — " + t(DXCC_ST_KEY[dx.st], { band: s.band }))}">${hlAny(dx.e[0], sq.pos)}</td>` : `<td class="dx"></td>`) +
      `<td class="cm">${hlAny(s.comment, sq.pos)}</td></tr>`;
  }).join("");
  fetchRefNames(need, () => { clearTimeout(renderSpots.names); renderSpots.names = setTimeout(renderSpots, 0); });
  // the search field is carried across redraws (the list redraws on every new spot) — with focus and caret, so typing is not interrupted
  const inp = spotSearchInput(), had = document.activeElement === inp, [a, b] = [inp.selectionStart, inp.selectionEnd];
  // a scrolled list stays on the same spot (do not jump to the top on refresh): the first visible
  // row and its position — after the redraw the same row in the same place (new spots are added above); a list at
  // the very top stays at the top — new spots are visible
  const old = el.querySelector(".list"), oldTop = old ? old.scrollTop : 0;
  let anchor = null;
  if (old && oldTop > 0) {
    const top = old.getBoundingClientRect().top;
    const tr = [...old.querySelectorAll("tr[data-spot]")].find(r => r.getBoundingClientRect().bottom > top + 1);
    if (tr) anchor = { key: tr.dataset.spot, off: tr.getBoundingClientRect().top - top };
  }
  el.innerHTML = head + `<div class="sq"${spotFindOpen ? "" : " hidden"}></div><div class="list">${rows ? `<table>${rows}</table>`
    : dxcNoCall() ? "" : `<div class="note">${esc(t(!dxcOn() && !spotSrcOn().length ? "dxc.nosrc.note" : sq.pos.length || sq.neg.length ? "dxc.search.none" : !dxcOn() || dxc.connected ? "dxc.none" : "dxc.wait"))}</div>`}</div>`;   // no callsign — the header says what to do
  el.querySelector(".sq").appendChild(inp);
  if (had) { inp.focus(); try { inp.setSelectionRange(a, b); } catch (e) { /* no selection */ } }
  const list = el.querySelector(".list");
  if (list && oldTop > 0) {
    const tr = anchor && [...list.querySelectorAll("tr[data-spot]")].find(r => r.dataset.spot === anchor.key);
    list.scrollTop = tr ? list.scrollTop + (tr.getBoundingClientRect().top - list.getBoundingClientRect().top) - anchor.off : oldTop;
  }
  markNearSpots();
}
// search in spots: one field — callsign, comment, country (name and prefix), spotter, frequency;
// several words = all must match, "-word" excludes; filters from settings (bands, modes, needed countries) still apply
// the field is shown via the magnifier in the header; closing it clears the search — a hidden filter would be confusing
let spotFindOpen = false;
function toggleSpotFind(open = !spotFindOpen) {
  spotFindOpen = open;
  const inp = spotSearchInput();
  if (!open) inp.value = "";
  renderSpots();
  if (open) inp.focus();
}
function spotSearchInput() {
  let inp = spotSearchInput.el;
  if (!inp) {
    inp = spotSearchInput.el = document.createElement("input");
    inp.id = "spotq"; inp.spellcheck = false; inp.autocomplete = "off";
    inp.addEventListener("input", () => renderSpots());
    // Esc: clears first, when empty — closes the field
    inp.addEventListener("keydown", e => {
      if (e.key !== "Escape") return;
      e.preventDefault(); e.stopPropagation();
      if (inp.value) { inp.value = ""; renderSpots(); } else { toggleSpotFind(false); $("call").focus(); }
    });
  }
  inp.placeholder = t("dxc.search"); inp.title = t("dxc.search.title");
  return inp;
}
function spotQuery() {
  const words = (spotSearchInput.el?.value || "").trim().toUpperCase().split(/\s+/).filter(Boolean);
  return { pos: words.filter(w => !(w.startsWith("-") && w.length > 1)), neg: words.filter(w => w.startsWith("-") && w.length > 1).map(w => w.slice(1)) };
}
function spotMatch(s, q) {
  const dx = spotDxcc(s);
  const hay = [s.call, s.comment, dx ? dx.e[0] + " " + dx.e[1] : "", s.spotter, s.freq_khz.toFixed(1)].join(" ").toUpperCase();
  return q.pos.every(w => hay.includes(w)) && !q.neg.some(w => hay.includes(w));
}
// highlight of the first matching word (hl — one word)
const hlAny = (text, words) => hl(text, words.find(w => String(text ?? "").toUpperCase().includes(w)) || "");
// the station the radio is on (the marker was late and sometimes showed several): previously computed only when
// drawing the list (new spot, every 30 s) and ±1 kHz — several stations at once (FT8). Now on every frequency change, the same
// rule as the callsign hint (dxcSuggest: CW ±0.3 kHz, phone ±1.5 kHz, no digital) — rows of that one station only.
function markNearSpots() {
  const best = dxc.suggestSpot;
  for (const tr of $("spots").querySelectorAll("tr[data-spot]")) {
    const [call, fk] = tr.dataset.spot.split("|");
    tr.classList.toggle("near", !!best && call === best.call && Math.abs(Number(fk) - freq * 1000) <= (best.cat === "CW" ? 0.3 : 1.5));
  }
}
$("spots").addEventListener("click", e => {
  if (e.target.id === "spotfind") { toggleSpotFind(); return; }
  const tr = e.target.closest("tr[data-spot]"); if (!tr) return;
  const [call, fk] = tr.dataset.spot.split("|"), s = dxc.spots.find(x => x.call === call && String(x.freq_khz) === fk); if (!s) return;
  useSpot(s);
});
function useSpot(s) {   // spot list and map: radio to the spot's frequency and mode, callsign into the form
  const m = spotModes(s);
  if (radioOff()) offHint();   // radio off — the callsign and references still go into the form, the radio stays
  else {
    mode = m.log;
    if (APP && catConnected && !manual) { rigModeRaw = m.rig; api("cat_set_mode", { mode: m.rig }).catch(() => {}); }
    setFreqHz(Math.round(s.freq_khz * 1000), true);   // mode from the spot — no automatic sideband
  }
  spotCtx = { call: String(s.call).toUpperCase(), grid: s.grid || "" };
  $("call").value = s.call; $("call").dispatchEvent(new Event("input", { bubbles: true }));
  // references from the spot comment: "POTA PL-0660 WWFF SPFF-2449" → "References" field; a field typed by hand
  // stays, while the previous spot's references (unchanged since insertion) are replaced, also with empty ones
  const refs = spotRefs(s.comment);
  if ($("ref").value.trim() === "" || $("ref").value === spotRefText) {
    $("ref").value = spotRefText = refs.join(" "); $("ref").dispatchEvent(new Event("input", { bubbles: true }));
  }
  $("call").focus();
}
let spotRefText = "";
// references in the spot comment — rules as in the "References" field (REF_RULES: WWFF, SOTA, IOTA, POTA) + LLOTA, no repeats
function spotRefs(comment) {
  const out = [];
  for (const raw of normPrograms(comment, true).split(/[\s,;()]+/)) {
    let tok = raw.replace(/^[^A-Z0-9]+|[^A-Z0-9]+$/g, "");
    if (/^(LLOTA|TOTA|WCA|PGA):\S+$/.test(tok)) { if (!out.includes(tok)) out.push(tok); continue; }
    if (/^(IOTA|POTA):/.test(tok)) tok = tok.slice(5);   // IOTA, POTA — own fields; in the "References" field just the number
    // programme name glued to the reference ("POTAES-0332", "WWFFSPFF-0001", "SOTASP/BZ-001") — seen in spots
    const glued = tok.match(/^(POTA|WWFF|SOTA|IOTA)([A-Z0-9].*)$/);
    if (glued && REF_RULES.some(([p, rx]) => p === glued[1] && rx.test(glued[2]))) tok = glued[2];
    const rule = tok && REF_RULES.find(([, rx]) => rx.test(tok));
    // POTA only with a known programme prefix (DME-46179 — a Spanish municipalities award, not POTA)
    if (rule && !(rule[0] === "POTA" && !potaKnown(tok)) && !out.includes(tok)) out.push(tok);
  }
  return out;
}
// hint: radio on the spot frequency (CW ±0.3 kHz, phone ±1.5 kHz; digital — no, many stations work there at once)
function dxcSuggest() {
  const inp = $("call");
  let best = null;   // nearest station — marker in the list always, hint in the field only when it is empty
  if (spotsOn()) {
    const fk = freq * 1000, now = Date.now();
    for (const s of dxc.spots) {
      if (now - s.at > 15 * 60000 || s.cat === "DIGI") continue;
      const d = Math.abs(s.freq_khz - fk);
      if (d <= (s.cat === "CW" ? 0.3 : 1.5) && (!best || d < best.d)) best = { d, s };
    }
  }
  dxc.suggestSpot = best ? best.s : null;
  dxc.suggest = best && !inp.value ? best.s.call : "";
  markNearSpots();
  inp.placeholder = dxc.suggest;
  inp.title = dxc.suggest ? t("dxc.suggest.title", { call: dxc.suggest }) : "";
}
$("call").addEventListener("keydown", e => {
  if (e.key === "Tab" && !e.shiftKey && !$("call").value && dxc.suggest) {
    $("call").value = dxc.suggest; $("call").dispatchEvent(new Event("input", { bubbles: true }));
  }
});
$("call").addEventListener("input", () => dxcSuggest());
function applyDxc() {
  localStorage.setItem("log4wave-dxc", JSON.stringify(dxcCfg));
  if (!dxcOn()) dxc.connected = false;
  if (!spotsOn() && $("infowrap").classList.contains("tab-spots")) setInfoTab("map");
  applyDxc.login = dxcLogin();
  if (APP) api("dxc_config", { cfg: { enabled: dxcOn(), host: dxcCfg.host, port: Number(dxcCfg.port) || 7300,
    call: applyDxc.login, commands: dxcCfg.commands } }).catch(() => {});
  sendSpotSources();
  renderSpots(); dxcSuggest();
}
if (APP) {
  window.__TAURI__.event.listen("dxc", ev => onDxc(ev.payload));
  $("dxcstat").addEventListener("click", () => { if (dxcCfg.place === "tab") setInfoTab("spots"); });
  setInterval(() => { dxcLoginCheck(); renderSpots(); dxcStatus(); dxcSuggest(); }, 30000);
  setTimeout(applyDxc, 0);
}
// default login (first callsign from the database + "-2") changes when callsigns arrive (first sync) — then reconnect
function dxcLoginCheck() { if (APP && applyDxc.login !== undefined && dxcLogin() !== applyDxc.login) applyDxc(); }
function spotSrcMsg() {
  const on = spotSrcOn();
  if (!on.length) return t(dxcOn() ? "settings.dxc.src.none" : "settings.dxc.src.nothing");
  return on.map(n => { const st = dxc.src[n]; return !st ? `${n}: …` : st.ok ? t("settings.dxc.src.ok", { src: n, n: st.n }) : t("settings.dxc.src.err", { src: n, err: st.error }); }).join(" · ");
}
// settings open: connection and source state after a switch change (without a redraw — server fields may be being edited)
function dxcSettingsMsg() {
  if ($("setbg").hidden || !$("dxcmsg")) return;
  const [c, txt] = dxcMsg(); $("dxcmsg").style.color = `var(${c})`; $("dxcmsg").textContent = txt;
  if ($("dxcsrcmsg")) $("dxcsrcmsg").textContent = spotSrcMsg();
  if ($("spotson")) $("spotson").checked = dxcCfg.on !== false;
  if ($("dxcon")) $("dxcon").checked = !!dxcCfg.enabled;
  for (const el of document.querySelectorAll("[data-dxsrc]")) el.checked = !!dxcCfg.sources[el.dataset.dxsrc];
}
function dxcMsg() {
  return [!APP ? "--dim" : dxc.connected ? "--ok" : dxc.error || dxcNoCall() ? "--bad" : "--dim", !APP ? t("settings.dxc.mock")
    : !spotsOn() ? t("settings.dxc.window.off") : !dxcOn() ? t("settings.dxc.off") : dxc.connected ? t("settings.dxc.ok", { server: dxc.server }) : dxcStateText()];
}
function dxcSettingsHtml() {
  const cb = (k, on, label) => `<label><input type="checkbox" ${k}${on ? " checked" : ""}> ${esc(label)}</label>`;
  return `<h4>${esc(t("settings.sec.dxc"))}</h4>
    <label style="flex-direction:row;gap:6px;color:var(--text);margin-bottom:6px"><input type="checkbox" id="spotson" style="width:auto"${dxcCfg.on !== false ? " checked" : ""}${APP ? "" : " disabled"}> ${esc(t("settings.dxc.window"))}</label>
    <fieldset${APP ? "" : " disabled"}><legend>${esc(t("settings.dxc.conn"))}</legend>
    <label style="flex-direction:row;gap:6px;color:var(--text)"><input type="checkbox" id="dxcon" style="width:auto"${dxcCfg.enabled ? " checked" : ""}> ${esc(t("settings.dxc.enabled"))}</label>
    <div class="row2">${fld("settings.dxc.server", `<input id="dxchost" value="${esc(dxcCfg.host ? `${dxcCfg.host}:${dxcCfg.port}` : "")}" placeholder="${esc(t("settings.dxc.server.ph"))}" spellcheck="false" list="dxcservers"><datalist id="dxcservers">${DXC_SERVERS.map(x => `<option value="${esc(x)}">`).join("")}</datalist>`)}
      ${fld("settings.dxc.call", `<input id="dxccall" value="${esc(dxcCfg.call)}" placeholder="${esc(PROFILES[0] ? PROFILES[0] + "-2" : "")}" title="${esc(t("settings.dxc.call.title"))}" spellcheck="false" style="text-transform:uppercase">`)}</div>
    ${fld("settings.dxc.cmds", `<textarea id="dxccmds" rows="2" spellcheck="false" style="font-family:var(--font-mono)">${esc(dxcCfg.commands.join("\n"))}</textarea>`)}
    <div style="margin-top:6px"><button id="dxcapply">${esc(t("settings.cat.apply"))}</button></div>
    <div class="note" id="dxcmsg" style="color:var(${dxcMsg()[0]})">${esc(dxcMsg()[1])}</div>
    <pre id="dxclines" style="max-height:8em;overflow:auto;font-size:11px;color:var(--dim);margin:4px 0 0"${dxc.lines.length ? "" : " hidden"}>${esc(dxc.lines.slice(-12).join("\n"))}</pre></fieldset>
    <fieldset><legend>${esc(t("settings.dxc.show"))}</legend>
    ${fld("settings.dxc.place", `<select id="dxcplace"><option value="side"${!["tab", "none"].includes(dxcCfg.place) ? " selected" : ""}>${esc(t("settings.dxc.place.side"))}</option><option value="tab"${dxcCfg.place === "tab" ? " selected" : ""}>${esc(t("settings.dxc.place.tab"))}</option><option value="none"${dxcCfg.place === "none" ? " selected" : ""}>${esc(t("settings.dxc.place.none"))}</option></select>`)}
    <label style="flex-direction:row;gap:6px;align-items:center;color:var(--text)">${esc(t("settings.dxc.age"))} <input id="dxcage" type="number" min="5" max="180" value="${esc(dxcCfg.maxAge)}" style="width:5em"> min</label>
    <div class="note">${esc(t("settings.dxc.bands"))}</div><div class="chk">${BANDS.filter(b => b[0] >= 1.8 && b[0] <= 440).map(b => cb(`data-dxband="${b[2]}"`, dxcCfg.bands.includes(b[2]), b[2])).join("")}</div>
    <label style="flex-direction:row;gap:6px;color:var(--text);margin-top:6px"><input type="checkbox" id="dxcneed" style="width:auto"${dxcCfg.needOnly ? " checked" : ""}> ${esc(t("settings.dxc.need"))}</label>
    <div class="note">${esc(t("settings.dxc.cats"))}</div><div class="chk">${["CW", "SSB", "DIGI"].map(c => cb(`data-dxcat="${c}"`, dxcCfg.cats.includes(c), t(DXC_CAT_KEY[c]))).join("")}</div>
    <div class="note">${esc(t("settings.dxc.src"))}</div><div class="chk">${SPOT_SOURCES.map(([k, n]) => cb(`data-dxsrc="${k}"`, !!dxcCfg.sources[k], n)).join("")}</div>
    <div class="note" id="dxcsrcmsg">${esc(spotSrcMsg())}</div>
    <div class="note">${esc(t("settings.dxc.note"))}</div></fieldset>`;
}

// ---------- draggable splitters ----------
// A: form | contact panel (form width), B: upper part | log (upper part height),
// C: log | spot strip (strip width), D: data | map or spots in the panel (ratio). Remembered; double-click — default.
// Minimum sizes enforced: form ≥ 460 px and always fully visible, panel ≥ 320 px, log ≥ 160 px, strip 240 px–60% of the window.
let layout = JSON.parse(localStorage.getItem("log4wave-layout") || "{}");
// limits of allowed sizes for the current window — stored and displayed values are always within them
function clampLayout() {
  const mw = $("middle").clientWidth - 24 - 10;
  const c = (v, lo, hi) => Math.round(Math.max(lo, Math.min(v, Math.max(lo, hi))));
  if (layout.formw) layout.formw = c(layout.formw, 460, mw - 320);
  if (layout.midh) layout.midh = c(layout.midh, formMinH(), window.innerHeight - $("top").offsetHeight - $("status").offsetHeight - 170);
  if (layout.spotw) layout.spotw = c(layout.spotw, 240, window.innerWidth * 0.6);
}
function applyLayout() {
  const root = document.body.style;
  clampLayout();
  if (layout.formw) { root.setProperty("--formcol", layout.formw + "px"); root.setProperty("--formw", layout.formw + "px"); }
  else { root.removeProperty("--formcol"); root.setProperty("--formw", $("form").getBoundingClientRect().width + "px"); }
  if (layout.midh) root.setProperty("--midh", layout.midh + "px"); else root.removeProperty("--midh");
  if (layout.spotw) root.setProperty("--spotw", layout.spotw + "px"); else root.removeProperty("--spotw");
  if (layout.infol) { root.setProperty("--infol", layout.infol + "fr"); root.setProperty("--infor", (1 - layout.infol) + "fr"); }
  else { root.removeProperty("--infol"); root.removeProperty("--infor"); }
}
// minimum height of the upper part: the whole form (with the gap above it)
// (from the content, not from the frame: the frame grows with the upper part — then it could never be shrunk)
const formMinH = () => {
  const f = $("form"), top = f.getBoundingClientRect().top;
  const bottom = Math.max(...[...f.children].map(c => c.getBoundingClientRect().bottom));
  return Math.ceil(bottom - top + parseFloat(getComputedStyle(f).paddingBottom) + 2 + 10);
};
function saveLayout() { localStorage.setItem("log4wave-layout", JSON.stringify(layout)); applyLayout(); }
function grip(id, onDrag, key) {
  const g = $(id);
  g.addEventListener("pointerdown", e => {
    e.preventDefault(); g.setPointerCapture(e.pointerId); g.classList.add("drag");
    const start = { x: e.clientX, y: e.clientY, ...onDrag.start() };
    const move = ev => { onDrag.move(ev.clientX - start.x, ev.clientY - start.y, start); applyLayout(); };
    const up = () => { g.classList.remove("drag"); g.removeEventListener("pointermove", move); g.removeEventListener("pointerup", up); saveLayout(); render(); };
    g.addEventListener("pointermove", move); g.addEventListener("pointerup", up);
  });
  g.addEventListener("dblclick", () => { delete layout[key]; if (key === "infol") delete layout.infol; saveLayout(); render(); });
  g.title = t("layout.grip.title");
}
grip("gripA", { start: () => ({ w: $("form").getBoundingClientRect().width }), move: (dx, dy, s) => { layout.formw = Math.round(s.w + dx); } }, "formw");
grip("gripB", { start: () => ({ h: $("middle").getBoundingClientRect().height }), move: (dx, dy, s) => { layout.midh = Math.round(s.h + dy); } }, "midh");
grip("gripC", { start: () => ({ w: $("spotside").getBoundingClientRect().width }), move: (dx, dy, s) => { layout.spotw = Math.round(s.w - dx); } }, "spotw");
grip("gripD", { start: () => ({ w: $("info").getBoundingClientRect().width, all: $("infowrap").getBoundingClientRect().width - 12 }),
  move: (dx, dy, s) => { layout.infol = Math.max(0.25, Math.min(0.8, Math.round((s.w + dx) / s.all * 1000) / 1000)); } }, "infol");
window.addEventListener("resize", () => { const keep = { ...layout }; applyLayout(); layout = keep; });   // a smaller window does not spoil the remembered sizes
setTimeout(applyLayout, 0);

// database backups (⚙ → General): list from the program (backups.rs), "Back up now"
let backups = null, backupMsg = "";
const BK_KIND = { daily: "settings.bk.kind.daily", manual: "settings.bk.kind.manual" };   // kinds from backups.rs (old file names: mapped there)
// program version and data directory (for users outside the household): a report shows the version,
// and the log4wave.log file is one click away (Windows: %APPDATA% is hard to find)
let appInfo = null;
if (APP) api("app_info").then(i => { appInfo = i; $("helpver").textContent = t("app.version", { v: i.version }); showUpd(); }).catch(() => {});
// programme order for the single SIG / SIG_INFO pair — a text field, saved on change
function sigOrderHtml() {
  return `<div style="margin-top:10px"><b>${esc(t("settings.sig.head"))}</b></div>
    <label>${esc(t("settings.sig.order"))} <input id="sigorder" value="${esc(sigOrder.join(", "))}" spellcheck="false" style="font-family:var(--font-mono)"></label>
    <div class="note">${esc(t("settings.sig.note"))}</div>
    <div class="meta" id="refcatmsg">${esc(refCatalogsMsg())}</div>
    ${APP ? `<div style="margin-top:4px"><button id="refcatnow">${esc(t("settings.refcat.now"))}</button></div>` : ""}
    <div class="note">${esc(t("settings.refcat.note"))}</div>`;
}
let refCatMsg = "";
function refCatalogsMsg() {
  if (!APP) return t("settings.refcat.mock");
  if (!refCatalogs) return "…";
  const part = p => { const c = refCatalogs[p]; return c && c.n ? t("settings.refcat.one", { p, n: c.n, date: c.date }) : t("settings.refcat.none", { p }); };
  return [t("settings.refcat.head"), ["PGA", ...CAT_PROGS].map(part).join(" · "), refCatMsg].filter(Boolean).join(" ");
}
// authorship, licence and source (the program had no information on authorship, source or
// licence) — GPL-3.0 §0 "Appropriate Legal Notices": copyright, no warranty, terms, where the licence is
const REPO_URL = "https://github.com/sq8bwm/log4wave", LICENSE_URL = REPO_URL + "/blob/main/LICENSE";
function legalHtml() {
  return `<div class="note">${esc(t("settings.about.legal"))}</div>
    <div class="note"><a href="#" data-url="${REPO_URL}">${esc(t("settings.about.source"))}: github.com/sq8bwm/log4wave</a> ·
      <a href="#" data-url="${LICENSE_URL}">${esc(t("settings.about.license"))}</a></div>
    <div class="note">${esc(t("settings.about.credits"))}</div>`;
}
// links to web pages in program windows: the system browser (openUrl), not the logger window
document.addEventListener("click", e => { const a = e.target.closest("a[data-url]"); if (a) { e.preventDefault(); openUrl(a.dataset.url); } });
// new version: a check with a notice in the bottom bar (as in radiodyplom-bridge)
// and a check at start-up: updates.rs asks GitHub at start-up and once a day. Only
// a notice — the program does not update itself. Can be turned off on the "About" tab (it contacts api.github.com).
// after a failed attempt (no network, GitHub rate limit) — again in an hour, not only after a day
const UPD_KEY = "log4wave-updates", UPD_START_MS = 5000, UPD_EVERY_MS = 24 * 3600 * 1000, UPD_RETRY_MS = 3600 * 1000;
let upd = { res: null, err: "", at: null, busy: false, retry: null };
const updOn = () => localStorage.getItem(UPD_KEY) !== "off";
function updCheck(manual) {
  if (!APP || upd.busy || (!manual && !updOn())) return Promise.resolve();
  upd.busy = true; if (manual) refreshAbout();
  clearTimeout(upd.retry); upd.retry = null;
  return api("update_check").then(r => { upd.res = r; upd.err = ""; }, e => { upd.err = String(e); upd.retry = setTimeout(() => updCheck(), UPD_RETRY_MS); })
    .finally(() => { upd.busy = false; upd.at = new Date(); showUpd(); refreshAbout(); });
}
// status bar: name and version — a new version is highlighted, e.g. in
// red, and a click goes to the About tab
function showUpd() {
  const el = $("updstat"); el.hidden = !APP; if (!APP) return;
  const r = upd.res, cur = (r && r.current) || (appInfo ? String(appInfo.version).split(" · ")[0] : "");
  const newer = !!(r && r.newer && updOn());
  el.classList.toggle("newer", newer);
  el.textContent = newer ? t("upd.status", { cur, v: r.latest }) : t("app.version", { v: cur });
  el.title = newer ? t("upd.tip", { v: r.latest, cur }) : t("upd.bar.tip");
}
$("updstat").addEventListener("click", () => { setSec = "about"; openSettings(); });
function updHtml() {
  if (!APP) return "";
  const r = upd.res, time = upd.at ? strftime(upd.at, "%H:%M") : "";
  // the latest attempt wins: a failed one shows the error (the link to an already known newer version stays)
  const state = upd.busy ? t("upd.busy") : upd.err ? t("upd.err", { time, err: upd.err })
    : r && r.newer ? t("upd.newer", { v: r.latest }) : r ? t("upd.latest", { time }) : t("upd.never");
  const link = r && r.newer ? ` <a href="#" data-url="${esc(r.url)}">${esc(t("upd.get", { v: r.latest }))}</a>` : "";
  return `<div class="note" id="updstate"${r && r.newer && !upd.err ? ' style="color:var(--bad)"' : ""}>${esc(state)}${link}</div>
    <div style="display:flex;gap:10px;align-items:center;margin:4px 0">
      <label style="flex-direction:row;gap:6px;align-items:center;color:var(--text)"><input type="checkbox" id="updon" style="width:auto"${updOn() ? " checked" : ""}> ${esc(t("upd.auto"))}</label>
      <button id="updnow"${upd.busy ? " disabled" : ""}>${esc(t("upd.now"))}</button></div>`;
}
function refreshAbout() { if (!$("setbg").hidden && setSec === "about") showSettings(); }
document.addEventListener("change", e => { if (e.target.id === "updon") { localStorage.setItem(UPD_KEY, e.target.checked ? "on" : "off"); showUpd(); if (e.target.checked && !upd.res) updCheck(); } });
document.addEventListener("click", e => { if (e.target.id === "updnow") updCheck(true); });
if (APP) { setTimeout(() => updCheck(), UPD_START_MS); setInterval(() => updCheck(), UPD_EVERY_MS); }
function aboutHtml() {
  const head = `<h4>${esc(t("settings.sec.about"))}</h4>`;
  if (!APP) return head + `<div class="note">${esc(t("settings.about.mock"))}</div>` + legalHtml();
  return head + `<div class="meta">${esc(t("app.version", { v: appInfo ? appInfo.version : "…" }))}</div>` + updHtml() + legalHtml() + `
    <div style="margin-top:6px"><button id="opendata">📂 ${esc(t("settings.about.open"))}</button></div>
    <div class="note">${esc(t("settings.about.note", { dir: appInfo ? appInfo.data_dir : "…" }))}</div>`;
}
function backupsHtml() {
  const head = `<div style="margin-top:10px"><b>${esc(t("settings.bk.head"))}</b></div>`;
  if (!APP) return head + `<div class="note">${esc(t("settings.bk.mock"))}</div>`;
  if (backups === null) {
    api("backup_list").then(b => { backups = b; if (!$("setbg").hidden && setSec === "general") showSettings(); }).catch(e => { backups = { dir: "", items: [], err: String(e) }; });
    return head + `<div class="note">…</div>`;
  }
  const kind = k => k.startsWith("before-schema-") ? t("settings.bk.kind.schema", { n: k.slice(14) }) : t(BK_KIND[k] || "settings.bk.kind.manual");
  const rows = backups.items.slice(0, 6).map(k => `<tr><td>${esc(whenUtc(k.created))}</td><td>${esc(kind(k.kind))}</td><td class="n">${(k.size / 1048576).toFixed(1)} MB</td></tr>`).join("");
  return head + `<div class="note">${esc(t("settings.bk.note"))}</div>
    <div class="meta">${esc(t("settings.bk.dir", { dir: backups.dir }))} · ${esc(t("settings.bk.count", { n: backups.items.length }))}</div>` +
    (rows ? `<table class="st">${rows}</table>` : `<div class="note">${esc(t("settings.bk.none"))}</div>`) +
    `<div style="margin-top:6px"><button id="bkpnow">${esc(t("settings.bk.now"))}</button> <span class="meta" id="bkpmsg">${esc(backupMsg)}</span></div>
    <div class="note">${esc(t("settings.bk.restore"))}</div>`;
}
async function backupNow() {
  $("bkpnow").disabled = true; $("bkpmsg").textContent = "…";
  try { const k = await api("backup_now"); backupMsg = t("settings.bk.done", { name: k.name }); }
  catch (e) { backupMsg = t("settings.bk.err", { err: String(e) }); }
  backups = null; showSettings(); refreshDbStatus();
}

// choosing the account's Wavelog stations (schema 7). An officer's club token sees the whole club log (SN0LPU: 7 stations, 5755 QSOs, ours
// 464) — by default only stations matching the logger's locations; a personal account — all. An explicit choice overrides the rule.
function stationsLabel(a) {
  if (a.stations) { const n = JSON.parse(a.stations).length; return t("settings.wl.st.chosen", { n }); }
  return t(a.operator ? "settings.wl.st.club" : "settings.wl.st.all");
}
async function stationsDialog(a) {
  if (!a) return;
  const bg = document.createElement("div");
  bg.id = "stdlg"; bg.style.cssText = "position:fixed;inset:0;background:rgba(0,0,0,.55);display:flex;align-items:center;justify-content:center;z-index:60";
  bg.innerHTML = `<div class="box" style="min-width:460px;max-width:720px;display:grid;gap:12px">
    <h3 style="margin:0">${esc(t("settings.wl.st.title", { name: a.name }))}</h3>
    <div id="stbody">${esc(t("settings.wl.st.loading"))}</div>
    <div class="note">${esc(t(a.operator ? "settings.wl.st.note.club" : "settings.wl.st.note"))}</div>
    <div style="display:flex;gap:8px;justify-content:flex-end">
      <button id="stdef">${esc(t("settings.wl.st.default"))}</button><span style="flex:1"></span>
      <button id="stcancel">${esc(t("dialog.cancel"))}</button><button id="stok" style="border-color:var(--accent)" disabled>${esc(t("settings.wl.st.save"))}</button>
    </div></div>`;
  const prev = document.activeElement;
  document.body.appendChild(bg);
  const close = () => { bg.remove(); if (prev && prev.focus) prev.focus(); };
  const save = async v => {
    try { await api("set_account_stations", { id: a.id, stations: v }); close(); accounts = null; openSettings(); }
    catch (e) { $("stbody").textContent = String(e); }
  };
  bg.addEventListener("click", e => e.stopPropagation());
  bg.addEventListener("keydown", e => { e.stopPropagation(); if (e.key === "Escape") { e.preventDefault(); close(); } });
  $("stcancel").addEventListener("click", close);
  $("stdef").addEventListener("click", () => save(null));
  $("stcancel").focus();
  let list;
  try { list = await api("account_stations", { id: a.id }); }
  catch (e) { if ($("stbody")) $("stbody").textContent = t("settings.wl.st.err", { err: String(e) }); return; }
  if (!$("stbody")) return;   // closed in the meantime
  $("stbody").innerHTML = `<table class="st">` + list.map(s => `<tr><td><label style="flex-direction:row;gap:6px;color:var(--text)">
      <input type="checkbox" data-st="${s.id}" style="width:auto"${s.selected ? " checked" : ""}> <b>${esc(s.name)}</b></label></td>
      <td>${esc(s.callsign)} ${esc(s.grid)}</td>
      <td class="meta">${esc(s.location ? t("settings.wl.st.loc", { loc: s.location }) : t("settings.wl.st.newloc"))}${s.default ? "" : " · " + esc(t("settings.wl.st.notdef"))}</td></tr>`).join("") + `</table>`;
  $("stok").disabled = false;
  $("stok").addEventListener("click", () => save([...bg.querySelectorAll("input[data-st]:checked")].map(x => Number(x.dataset.st))));
}

// accounts in settings (⚙ → Wavelog): sync, dry run, delete, add with a token
async function addAccount() {
  const url = $("wlurl").value.trim(), name = $("wlname").value.trim(), token = $("wltoken").value.trim(), operator = $("wlop").value.trim().toUpperCase();
  if (!url || !token) { ($("wlurl").value.trim() ? $("wltoken") : $("wlurl")).focus(); return; }
  $("wladd").disabled = true;
  try {
    let r;
    try { r = await api("add_account", { url, name: name || null, token, operator: operator || null }); }
    catch (e) {
      // the owner's first token with an operator: Wavelog does not say whether the account is a club one — we ask before saving
      const m = String(e).match(/^acc\.err\.club_confirm\|([^|]*)\|(.*)$/); if (!m) throw e;
      if (!(await uiDialog({ title: t("settings.wl.club.title", { owner: m[1] }), message: t("settings.wl.club", { owner: m[1], op: m[2] }),
        ok: t("settings.wl.club.ok"), cancel: t("settings.wl.club.no") }))) { $("wlop").focus(); return; }
      r = await api("add_account", { url, name: name || null, token, operator: operator || null, club: true });
    }
    $("wltoken").value = "";   // the token does not stay in the dialog
    accounts = null; refreshOperators(); openSettings();
    uiDialog({ title: t(r.replaced ? "settings.wl.replaced.title" : "settings.wl.added.title"), cancel: null,
      message: t(r.replaced ? "settings.wl.replaced" : "settings.wl.added", { name: r.account.name, owner: r.account.owner, url: r.account.base_url }) +
      (r.account.operator ? "\n" + t("settings.wl.op", { op: r.account.operator }) : "") +
      (r.missing.length ? "\n\n" + t("settings.wl.scopes", { list: r.missing.join(", ") }) : "") + (r.replaced ? "" : "\n\n" + t("settings.wl.added.next")) });
  } catch (e) { uiDialog({ title: t("settings.wl.add"), message: t("settings.wl.add.err", { err: String(e) }), cancel: null }); }
  finally { if ($("wladd")) $("wladd").disabled = false; }
}
// radio model field (it was prefilled with "Hamlib Dummy (1)" and on click the list held only that — several
// backspaces were needed): the hint list filters by the typed text, so on entering the field the current choice goes to the hint
// (grey text), the field is empty — the whole list is visible; leaving without a choice — the previous model comes back
$("setmenu").addEventListener("change", e => {
  if (e.target.id !== "sigorder") return;
  const v = e.target.value.toUpperCase().split(/[\s,;>]+/).filter(Boolean);
  sigOrder = v.length ? [...new Set(v)] : SIG_ORDER_DEFAULT.slice();
  localStorage.setItem("log4wave-sig-order", JSON.stringify(sigOrder)); e.target.value = sigOrder.join(", ");
  $("ref").dispatchEvent(new Event("input"));   // tags in the form per the new order
});
$("setmenu").addEventListener("focusin", e => {
  if (e.target.id !== "catmodel" || !e.target.value) return;
  e.target.dataset.was = e.target.value; e.target.placeholder = e.target.value; e.target.value = "";
});
$("setmenu").addEventListener("focusout", e => {
  if (e.target.id !== "catmodel") return;
  if (!e.target.value.trim() && e.target.dataset.was) e.target.value = e.target.dataset.was;
  delete e.target.dataset.was; e.target.placeholder = t("settings.cat.model.ph");
});
$("setmenu").addEventListener("change", e => {
  if (e.target.id === "catsrc") { $("catnet").hidden = e.target.value === "usb"; $("catusb").hidden = e.target.value !== "usb"; if (e.target.value === "usb") catLists(); }
});
$("setmenu").addEventListener("click", async e => {
  const b = e.target.closest("button"); if (!b) return;
  if (b.id === "catportsref") { catLists(true); return; }
  if (b.id === "wladd") addAccount();
  if (b.id === "bkpnow") backupNow();
  if (b.id === "refcatnow") { b.disabled = true; refCatMsg = t("settings.refcat.busy"); $("refcatmsg").textContent = refCatalogsMsg(); api("ref_catalogs_refresh").catch(err => { refCatMsg = String(err); }); }
  if (b.id === "opendata") api("open_data_dir").catch(err => uiDialog({ title: t("settings.about.open"), message: String(err), cancel: null }));
  if (b.id === "udpadd") { const r = readUdpOut(); udpOut = r.out; udpOut.push({ name: "", host: "127.0.0.1", port: 12061, format: "adif", enabled: false, profiles: [], ascii: false, from_udp: false }); showSettings(); }
  if (b.dataset.udpdel) { const r = readUdpOut(); udpOut = r.out.filter((_, i) => i !== Number(b.dataset.udpdel)); applyUdpOut(); showSettings(); }
  // CAT, UDP listening and sending — "Apply" button: a change switches the connection / port / sending right away, so fields can
  // be changed and left without effect (saving on every field change was reverted — there was no way to leave without saving)
  if (b.id === "udpoutapply") {
    const r = readUdpOut();
    if (r.errs.length) { $("udpoutmsg").textContent = t("settings.udp.bad", { addr: r.errs.join(", ") }); return; }
    if (r.noprof.length) { $("udpoutmsg").textContent = t("settings.udp.noprof", { name: r.noprof.join(", ") }); return; }
    udpOut = r.out; applyUdpOut(); showSettings();
  }
  if (b.id === "udpapply") {
    udpCfg = { enabled: $("udpon").checked, listeners: $("udplist").value.split(/[\s,;]+/).map(x => x.trim()).filter(Boolean) };
    applyUdp(); showSettings();
  }
  if (b.id === "dxcapply") {
    const m = $("dxchost").value.trim().match(/^([^\s:]+)(?::(\d{1,5}))?$/);
    if ($("dxchost").value.trim() && !m) { $("dxcmsg").textContent = t("settings.dxc.bad"); return; }
    dxcCfg = { ...dxcCfg, enabled: $("dxcon").checked, host: m ? m[1] : "", port: m && m[2] ? Number(m[2]) : 7300,
      call: $("dxccall").value.trim().toUpperCase(), commands: $("dxccmds").value.split("\n").map(x => x.trim()).filter(Boolean) };
    dxc.spots = []; dxc.lines = []; applyDxc(); showSettings();
  }
  if (b.id === "pttapply") {
    const mx = parseInt($("pttmax").value, 10);
    knobCfg = { ...knobCfg, press: $("pttpress").value, barClick: $("pttbar").value }; applyKnob();
    const nmx = mx >= 5 && mx <= 3600 ? mx : CAT_DEFAULT.ptt_max_s;
    if (nmx !== catCfg.ptt_max_s) { catCfg = { ...catCfg, ptt_max_s: nmx }; applyCat(); }
    showTx(); showSettings();
  }
  if (b.id === "knobapply") {
    knobCfg = { ...knobCfg, enabled: $("knobon").checked, path: $("knobpath").value.trim() || KNOB_DEFAULT.path };
    knob.ok = false; knob.error = ""; applyKnob(); showSettings();
  }
  if (b.id === "catapply") {
    const port = parseInt($("catport").value, 10), poll = parseInt($("catpoll").value, 10), tune = parseInt($("cattune").value, 10);
    const src = $("catsrc").value, mid = catModelId($("catmodel").value);
    if (src === "usb" && !mid) { $("catstatus").textContent = t("settings.cat.model.bad"); $("catstatus").style.color = "var(--bad)"; $("catmodel").focus(); return; }
    catCfg = { enabled: src !== "manual", source: src === "usb" ? "usb" : "rigctld", model: mid || catCfg.model || 0, serial: $("catserial").value.trim(),
      baud: parseInt($("catbaud").value, 10) || 0, host: $("cathost").value.trim() || CAT_DEFAULT.host,
      port: port > 0 && port < 65536 ? port : CAT_DEFAULT.port, poll_ms: poll >= 100 && poll <= 10000 ? poll : CAT_DEFAULT.poll_ms,
      tune_ms: tune >= 50 && tune <= 5000 ? tune : CAT_DEFAULT.tune_ms, tune_v2: 1, set_clock: $("catclockon").checked, clock_mode: $("catclockmode").value,
      ptt_max_s: catCfg.ptt_max_s || CAT_DEFAULT.ptt_max_s };
    catPaused = false; applyCat(); showSettings();
  }
  if (b.id === "wlpending") { closeSettings(); openDecisions(); }
  if (b.dataset.wlSync) startSync([Number(b.dataset.wlSync)]);
  if (b.dataset.wlDry) startSync([Number(b.dataset.wlDry)], true);
  if (b.dataset.wlSt) stationsDialog((accounts || []).find(x => x.id === Number(b.dataset.wlSt)));
  if (b.dataset.wlName) {   // account name — logger only
    const a = (accounts || []).find(x => x.id === Number(b.dataset.wlName)); if (!a) return;
    const v = await uiDialog({ title: t("settings.wl.name.dlg"), message: a.base_url, input: a.name, ok: t("dialog.ok") });
    if (v === null || !v.trim() || v.trim() === a.name) return;
    try { await api("rename_account", { id: a.id, name: v.trim() }); accounts = null; refreshOperators(); openSettings(); }
    catch (err) { uiDialog({ title: t("settings.wl.name.dlg"), message: t("settings.wl.name.err", { err: String(err) }), cancel: null }); }
  }
  if (b.dataset.wlToken) {   // token replacement (as "edit") — the same Wavelog account, the rest unchanged
    const a = (accounts || []).find(x => x.id === Number(b.dataset.wlToken)); if (!a) return;
    const title = t("settings.wl.token.dlg", { name: a.name });
    const v = await uiDialog({ title, message: t("settings.wl.token.msg", { owner: a.owner, url: a.base_url }), input: "", ok: t("settings.wl.token.ok") });
    if (v === null || !v.trim()) return;
    try {
      const r = await api("replace_token", { id: a.id, token: v.trim() });
      accounts = null; refreshOperators(); openSettings();
      uiDialog({ title, cancel: null, message: t("settings.wl.token.done", { name: r.account.name, scopes: r.account.scopes || "—" }) +
        (r.missing.length ? "\n\n" + t("settings.wl.scopes", { list: r.missing.join(", ") }) : "") });
    } catch (err) {
      const m = String(err).match(/^acc\.err\.token_other\|([^|]*)\|(.*)$/);
      uiDialog({ title, cancel: null, message: m ? t("settings.wl.token.other", { owner: m[1] || "?", expected: m[2] }) : t("settings.wl.token.err", { err: String(err) }) });
    }
  }
  if (b.dataset.wlOp) {
    const a = (accounts || []).find(x => x.id === Number(b.dataset.wlOp)); if (!a) return;
    const v = await uiDialog({ title: t("settings.wl.op.dlg", { name: a.name }), message: t("settings.wl.op.note"), input: a.operator || "", ok: t("dialog.ok") });
    if (v === null) return;
    try { await api("set_account_operator", { id: a.id, operator: v.trim().toUpperCase() || null }); accounts = null; refreshOperators(); openSettings(); }
    catch (err) { uiDialog({ title: t("settings.wl.op.dlg", { name: a.name }), message: String(err), cancel: null }); }
  }
  if (b.dataset.wlDel) {
    const a = (accounts || []).find(x => x.id === Number(b.dataset.wlDel)); if (!a) return;
    if (!await uiDialog({ title: t("settings.wl.del.title"), message: t("settings.wl.del.message", { name: a.name, url: a.base_url }), ok: t("settings.wl.del.ok"), danger: true })) return;
    try { await api("remove_account", { id: a.id }); accounts = null; refreshOperators(); openSettings(); }
    catch (err) { uiDialog({ title: t("settings.wl.del.title"), message: String(err) === "sync.busy" ? t("sync.busy") : String(err), cancel: null }); }
  }
});
$("setmenu").addEventListener("keydown", e => { if (e.key === "Enter" && ["wlurl", "wlname", "wlop", "wltoken"].includes(e.target.id)) { e.preventDefault(); addAccount(); } });
const PULL_LABELS = { manual: "settings.wl.pull.manual", start: "settings.wl.pull.start", "15": "settings.wl.pull.15", "60": "settings.wl.pull.60" };
$("setmenu").addEventListener("change", e => { if (e.target.id === "wlpull") { localStorage.setItem(PULL_KEY, e.target.value); setupPull(); } });

// token visible while typing (a masked field did not show that something else had been pasted) — and checked right away;
// after the account is added the field is cleared, the token stays only in the password vault
$("setmenu").addEventListener("input", e => {
  if (e.target.id !== "wltoken") return;
  const v = e.target.value.trim(), bad = v && !"wl2_".startsWith(v.slice(0, 4)) ? (/^wl/i.test(v) ? "settings.wl.token.v1" : "settings.wl.token.bad") : null;
  $("wltokencheck").hidden = !bad; $("wltokencheck").textContent = bad ? t(bad) : "";
  e.target.classList.toggle("badval", !!bad);
});
if (APP) {
  window.__TAURI__.event.listen("sync", ev => onSync(ev.payload));
  api("sync_running").then(r => { sync.running = r; syncStatus(); }).catch(() => {});
  refreshPending();
  schedulePush(2000);   // pending from the previous run (e.g. saved without network)
  setupPull();
  if (pullMode() === "start") setTimeout(() => startSync(null, false, false, true), 4000);
}

// ---------- UI language ----------
// after a language change (⚙): static texts are applied by setLang(), here everything app.js builds is rebuilt — without a reload
function relabel() {
  showSendBtns();
  showRadio(); showProfiles(); showFieldMenu(); showBulkFields(); showHead(); render(); showInfo(); showSettings(); syncStatus();
  if (!$("decbg").hidden) showDecisions();
  if (!$("syncbg").hidden) showSyncReport();
  showDbStatus(); wsjtxStatus(); showUpd();
  if ($("skinmenu").classList.contains("open")) showSkinMenu();
  $("ref").dispatchEvent(new Event("input"));   // reference tags with an error description
}

applySkin(); showDateField(); tickTime(); showRadio(); showProfiles(); showFieldMenu(); showHead(); render(); showInfo(); $("call").focus();
