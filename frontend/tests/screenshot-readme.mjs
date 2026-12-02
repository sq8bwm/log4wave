// Zrzut okna do README — interfejs w trybie aplikacji (udawana część systemowa z test32.mjs), przykładowy log ze
// zmyślonymi znakami, spoty z DX Cluster i z POTA, prawdziwe kafelki OpenStreetMap. Bez danych z prawdziwego logu
// (frontend/data.js — nazwiska i adresy innych osób — nie jest wczytywany).
//   node screenshot-readme.mjs ../../docs/screenshot-en.png en
// Kafelki pobierane z tile.openstreetmap.org (kilkanaście sztuk, pamięć podręczna w katalogu z KAFELKI, domyślnie /tmp).
import { createRequire } from "module";
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const [out, lang = "en"] = process.argv.slice(2);
if (!out) { console.error("użycie: node screenshot-readme.mjs PLIK.png en|pl"); process.exit(2); }
const sleep = ms => new Promise(r => setTimeout(r, ms));

// udawana część systemowa — ta sama co w test32.mjs (jedno źródło)
const src = readFileSync(new URL("test32.mjs", import.meta.url), "utf8");
const fakeSrc = src.slice(src.indexOf("function fakeBackend("), src.indexOf("\n}\n", src.indexOf("function fakeBackend(")) + 2);
const fakeBackend = new Function("return " + fakeSrc)();

const TILES = process.env.KAFELKI || "/tmp/log4wave-kafelki";
mkdirSync(TILES, { recursive: true });
async function tile(z, x, y) {
  const f = `${TILES}/${z}-${x}-${y}.png`;
  if (!existsSync(f)) {
    const r = await fetch(`https://tile.openstreetmap.org/${z}/${x}/${y}.png`, { headers: { "User-Agent": "Log4Wave README screenshot (https://github.com/sq8bwm/log4wave)" } });
    if (!r.ok) throw new Error(`kafelek ${z}/${x}/${y}: HTTP ${r.status}`);
    writeFileSync(f, Buffer.from(await r.arrayBuffer()));
    await sleep(200);
  }
  return "data:image/png;base64," + readFileSync(f).toString("base64");
}

// przykładowy log i scena — w przeglądarce, po fakeBackend
function scene(lang) {
  const F = window.FAKE, H = F.handlers, now = Date.now();
  const home = lang === "pl" ? "Dom" : "Home";
  const row = (i, call, minAgo, band, freq, mode, sub, extra) => ({ uuid: "r" + i, callsign: call, start_time: new Date(now - minAgo * 60000).toISOString(),
    end_time: new Date(now - minAgo * 60000 + 120000).toISOString(), band, mode, submode: sub, freq, rs: mode === "CW" ? "599" : mode === "FT8" ? "-07" : "59",
    rr: mode === "CW" ? "579" : mode === "FT8" ? "-12" : "57", st: "SQ8BWM", name: "", qth: "", grid: "", country: "", pota: "", wwff: "", sota: "", iota: "", sig: "",
    sig_info: "", comment: "", sync: "ok", sync_error: null, tx_pwr: 100, group_uuid: null, my_grid: "KO11BB", ...extra });
  const L = [
    ["TE2DLA", 18, "20m", 14.2735, "SSB", "USB", { name: "Hans", qth: "Leipzig", grid: "JO61ah", country: "Germany" }],
    ["TE9KRT", 31, "20m", 14.0745, "FT8", "", { grid: "KP20", country: "Finland" }],
    ["TE7PARK", 46, "20m", 14.2860, "SSB", "USB", { name: "Ola", qth: "Bielańsko-Tyniecki Landscape Park", grid: "JO90wb", country: "Poland", pota: "PL-0993", wwff: "SPFF-0026" }],
    ["TE4LAKE", 63, "40m", 7.1440, "SSB", "LSB", { name: "Piotr", qth: "Zalew Zakrzówek", grid: "JO90wa", country: "Poland", sig: "LLOTA", sig_info: "LLPL-0044" }],
    ["TE1EA", 88, "40m", 7.0230, "CW", "", { name: "Jose", grid: "IN80", country: "Spain" }],
    ["TE3IT", 95, "40m", 7.0745, "FT8", "", { grid: "JN45", country: "Italy" }],
    ["TE6OK", 121, "80m", 3.7650, "SSB", "LSB", { name: "Jiri", qth: "Brno", grid: "JN89hf", country: "Czech Republic" }],
    ["TE8SUM", 140, "20m", 14.0620, "CW", "", { name: "Tom", grid: "JN79", country: "Austria", sota: "OE/ST-120" }],
    ["TE5UA", 166, "20m", 14.0740, "FT8", "", { grid: "KO50", country: "Ukraine" }],
    ["TE2GM", 190, "17m", 18.1300, "SSB", "USB", { name: "Ian", qth: "Inverness", grid: "IO77ui", country: "Scotland" }],
    ["TE4LY", 245, "15m", 21.0250, "CW", "", { name: "Vytas", grid: "KO24", country: "Lithuania" }],
    ["TE9W", 300, "15m", 21.0740, "FT8", "", { grid: "EM79", country: "United States" }],
    ["TE7PARK", 1450, "40m", 7.1580, "SSB", "LSB", { name: "Ola", qth: "Las Lipowy Obrożyska Nature Reserve", grid: "KN09kk", country: "Poland", pota: "PL-0675" }],
    ["TE3HA", 1500, "40m", 7.0300, "CW", "", { name: "Laszlo", grid: "JN97", country: "Hungary" }],
    ["TE6ON", 1620, "20m", 14.2500, "SSB", "USB", { name: "Luc", qth: "Gent", grid: "JO11", country: "Belgium" }],
    ["TE1JA", 1700, "20m", 14.0760, "FT8", "", { grid: "PM95", country: "Japan" }],
    ["TE2SM", 1780, "20m", 14.0300, "CW", "", { name: "Lars", grid: "JO89", country: "Sweden" }],
    ["TE5YL", 2900, "80m", 3.7300, "SSB", "LSB", { name: "Ewa", qth: "Lublin", grid: "KO01lf", country: "Poland" }],
    ["TE8F", 2960, "40m", 7.0740, "FT8", "", { grid: "JN18", country: "France" }],
    ["TE4VK", 3100, "20m", 14.2200, "SSB", "USB", { name: "Bruce", grid: "QF56", country: "Australia" }],
    ["TE9OH", 3200, "30m", 10.1360, "FT8", "", { grid: "KP11", country: "Finland" }],
    ["TE1PA", 3300, "30m", 10.1150, "CW", "", { name: "Kees", grid: "JO22", country: "Netherlands" }],
  ];
  const log = L.map((r, i) => row(i, ...r));
  log.push({ ...row(99, "TE7PARK", 46, "20m", 14.2860, "SSB", "USB", L[2][6]), st: "SQ8BWA", uuid: "r99" });   // jedna łączność — dwa znaki
  H.list_qsos = () => log;
  H.list_locations = () => F.locs ??= [{ id: 5, callsign: "SQ8BWM", name: home, grid: "KO11BB", active: true, refs: [], qsos: log.length, account_id: 1, station_id: 31 },
    { id: 7, callsign: "SQ8BWA", name: home, grid: "KO11BB", active: true, refs: [], qsos: 1 }];
  H.map_tile = a => window.osmTile(a.z, a.x, a.y);
  H.spot_sources = () => null;
  H.system_locale = () => lang === "pl" ? "pl-PL" : "en-GB";
  F.pending = [];   // nic do decyzji po synchronizacji
  F.backups = [{ name: "log-dzienna.sqlite.gz", path: "/x", size: 10485760, created: new Date(now - 5 * 3600000).toISOString(), kind: "dzienna" }];
  const bl = H.backup_list; H.backup_list = () => ({ ...bl(), db: "~/.local/share/pl.sq8bwm.log4wave/log.sqlite" });
  localStorage.setItem("makieta-dxc", JSON.stringify({ sources: { pota: true, wwff: true, llota: true } }));
  localStorage.setItem("makieta-panel", "info");
}

const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox", `--lang=${lang}`] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 740 });
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.exposeFunction("osmTile", tile);
await p.evaluateOnNewDocument(fakeBackend, lang);
await p.evaluateOnNewDocument(scene, lang);
await p.setRequestInterception(true);
p.on("request", r => /\/dane\.js$/.test(r.url()) ? r.abort() : r.continue());   // prywatny log — nigdy na zrzut
await p.goto(`file://${ROOT}/frontend/index.html`); await sleep(800);

await p.evaluate(() => {
  const F = window.FAKE;
  F.emitCat({ type: "state", connected: true, freq_hz: 14074000, mode: "USB", passband: 2400, power_w: 100, rig: "Icom IC-7300" });
  const E = x => F.emitEv("dxc", x), d = new Date(), t = m => { const x = new Date(d - m * 60000); return String(x.getUTCHours()).padStart(2, "0") + String(x.getUTCMinutes()).padStart(2, "0"); };
  E({ type: "state", connected: true, server: "hamqth.com:7300" });
  const sp = (f, call, comment, m, spotter, extra = {}) => E({ type: "spot", freq_khz: f, call, spotter, comment, time: t(m), date: null, grid: null, live: true, ...extra });
  sp(14025.0, "TE3DX", "CW 599 up 1", 2, "TE9AB"); sp(14195.0, "TE8VK", "SSB long path", 3, "TE2CD"); sp(14074.0, "TE9KRT", "FT8 -10 dB", 4, "TE5EF");
  sp(18075.0, "TE1ZS", "CW", 6, "TE6GH"); sp(21260.0, "TE4PY", "SSB 5/9", 7, "TE1IJ"); sp(7012.5, "TE2DLA", "CW", 9, "TE4KL");
  sp(10106.0, "TE6JW", "CW", 11, "TE3MN"); sp(28480.0, "TE5ZL", "SSB", 14, "TE8OP"); sp(3525.0, "TE7RU", "CW", 17, "TE1QR");
  sp(7144.0, "TE7PARK", "POTA PL-0993 · Bielańsko-Tyniecki Landscape Park · SSB", 1, "TE7PARK", { grid: "JO90wb", source: "POTA" });
  sp(14244.0, "TE4WW", "WWFF SPFF-0026 · SSB", 5, "TE4WW", { source: "WWFF" });
  sp(7032.0, "TE6LL", "LLOTA LLPL-0044 · CW", 8, "TE6LL", { source: "LLOTA" });
  E({ type: "source", source: "POTA", ok: true, n: 64 }); E({ type: "source", source: "WWFF", ok: true, n: 12 }); E({ type: "source", source: "LLOTA", ok: true, n: 3 });
});
await sleep(500);
// aktywator z listy spotów: radio na jego częstotliwość, znak, referencja, QTH i lokator z katalogu
await p.evaluate(() => { const tr = [...document.querySelectorAll("#spots tr[data-spot]")].find(r => r.dataset.spot.startsWith("TE7PARK|")); tr.click(); });
await sleep(4000);   // kafelki mapy
const info = await p.evaluate(() => ({ call: $("call").value, ref: $("ref").value, qth: $("qth")?.value, grid: $("grid")?.value, tiles: $("map").querySelectorAll(".tiles img[src]").length,
  rows: document.querySelectorAll("#rows tr").length, spots: document.querySelectorAll("#spots tr[data-spot]").length }));
await p.screenshot({ path: out });
console.log(JSON.stringify(info), errors.length ? "błędy: " + errors.join(" | ") : "bez błędów strony");
await b.close();
