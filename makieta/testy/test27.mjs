// kolumny (ukrywanie, kolejność strzałkami i przeciąganiem, układ domyślny, dwuklik = szerokość do treści),
// odległość i azymut z lokatorów, panel korespondenta: obok siebie (szeroko) / zakładki (wąsko), pasek radia bez strzałek
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));
const errors = []; p.on("pageerror", e => errors.push(String(e)));
const URL = new globalThis.URL("../index.html", import.meta.url).href;
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-mapa", "offline"));   // ten test sprawdza kompas (źródło „bez internetu”); mapę OSM — test32
await p.goto(URL);
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const head = () => p.$$eval("#head th", t => t.map(x => x.dataset.k).join(","));
const DEF = "date,time,call,band,mode,mhz,rst,st,loc,name,qth,grid,refs,comment,wl";   // loc — 24.11

console.log("kolumny:");
ok(await head() === DEF, "układ domyślny: " + await head());
await p.click('#head th[data-k="date"]', { button: "right" }); await sleep(100);   // kolumny: prawy przycisk na nagłówku (24.11)
ok(await p.$eval("#colsmenu", e => e.classList.contains("open") && e.classList.contains("at")), "prawy przycisk na nagłówku otwiera menu kolumn przy kursorze");
const toggle = async k => { await p.click(`#colsmenu .colrow[data-k="${k}"] input`); await sleep(100); };
await toggle("mhz"); await toggle("comment");
ok(await head() === DEF.replace("mhz,", "").replace("comment,", ""), "ukryte MHz i Komentarz: " + await head());
const cells = await p.$$eval("#rows tr:first-child td", t => t.length);
ok(cells === 13, `wiersz ma tyle komórek co nagłówek: ${cells}`);
ok(await p.$eval('#colsmenu .colrow[data-k="call"] input', e => e.disabled && e.checked), "znaku nie da się ukryć");
for (let i = 0; i < 2; i++) { await p.click('#colsmenu .colrow[data-k="name"] button[data-mv="-1"]'); await sleep(100); }   // przez Lokalizację i Mój znak
{ const h = (await head()).split(","); ok(h.indexOf("name") === h.indexOf("st") - 1 && h.indexOf("name") === h.indexOf("rst") + 1, "Imię strzałką przed Mój znak: " + h.join(",")); }
const width = await p.$eval("#logtable", e => parseInt(e.style.width));
const sum = await p.$$eval("#head th", t => t.reduce((s, x) => s + parseInt(x.style.width), 0));
ok(width === sum, `szerokość tabeli = suma widocznych kolumn (${width} / ${sum})`);
// przeciąganie nagłówka: Pasmo na miejsce za Znakiem → przed Znak (lewa połowa nagłówka znaku)
await p.click("#call");   // zamyka menu
const box = async k => (await p.$(`#head th[data-k="${k}"]`)).boundingBox();
const bb = await box("band"), cb = await box("call");
await p.mouse.move(bb.x + 10, bb.y + bb.height / 2); await p.mouse.down();
await p.mouse.move(cb.x + 15, cb.y + cb.height / 2, { steps: 8 });
ok(await p.$eval('#head th[data-k="call"]', e => e.classList.contains("dropl")), "znacznik upuszczenia po lewej stronie Znaku");
ok(await p.evaluate(() => document.body.classList.contains("colmove") && /^url\(.*\) 12 12, all-scroll$/.test(getComputedStyle(document.body).cursor)), "w trakcie przenoszenia kursor „all-scroll” (strzałka w cztery strony)");
await p.mouse.up(); await sleep(100);
ok((await head()).startsWith("date,time,band,call"), "przeciągnięte Pasmo przed Znak: " + await head());
ok(await p.evaluate(() => !document.body.classList.contains("colmove")), "po upuszczeniu zwykły kursor");
const rowCells = await p.$$eval("#rows tr:first-child td", t => [t[2].textContent, t[3].className]);
ok(/^\d+c?m$/.test(rowCells[0]) && rowCells[1] === "call", `komórki idą za nagłówkiem: „${rowCells[0]}”, potem ${rowCells[1]}`);
await p.reload(); await sleep(300);
ok((await head()).startsWith("date,time,band,call") && !(await head()).includes("mhz"), "układ przetrwał przeładowanie: " + await head());
await p.click('#head th[data-k="date"]', { button: "right" }); await sleep(100);   // kolumny: prawy przycisk na nagłówku (24.11)
await p.click("#colsdefault"); await sleep(100);
ok(await head() === DEF, "Układ domyślny przywraca wszystko: " + await head());

console.log("dwuklik na uchwycie:");
const maxText = () => p.evaluate(() => {   // najdłuższa treść w kolumnie Imię wśród widocznych wierszy — liczone niezależnie od kodu
  const i = [...document.querySelectorAll("#head th")].findIndex(t => t.dataset.k === "name"), v = document.getElementById("tablewrap").getBoundingClientRect();
  const c = document.createElement("canvas").getContext("2d"); c.font = getComputedStyle(document.querySelector("#rows td")).font;
  return Math.max(...[...document.getElementById("rows").rows].filter(r => { const b = r.getBoundingClientRect(); return b.bottom >= v.top && b.top <= v.bottom; })
    .map(r => c.measureText(r.cells[i].textContent).width));
});
const grip = async k => { const g = await (await p.$(`#head th[data-k="${k}"] .grip`)).boundingBox(); await p.mouse.click(g.x + 3, g.y + 5, { clickCount: 2 }); await sleep(150); };
const wName = () => p.$eval('#head th[data-k="name"]', e => parseInt(e.style.width));
const before = await wName(), need = await maxText();
await grip("name");
const after = await wName();
ok(after >= need + 16 && after <= need + 26, `Imię: było ${before}, najdłuższe widoczne ${Math.ceil(need)} → ${after}`);
const cut = await p.evaluate(() => { const i = [...document.querySelectorAll("#head th")].findIndex(t => t.dataset.k === "name");
  return [...document.getElementById("rows").rows].slice(0, 25).filter(r => r.cells[i].scrollWidth > r.cells[i].clientWidth).length; });
ok(cut === 0, `po dopasowaniu żadna widoczna wartość nie jest ucięta (${cut})`);
await p.evaluate(() => { const th = document.querySelector('#head th[data-k="band"]'); });
const wBand0 = await p.$eval('#head th[data-k="band"]', e => parseInt(e.style.width));
await p.evaluate(() => { widths.band = 300; showHead(); });
await grip("band");
const wBand = await p.$eval('#head th[data-k="band"]', e => parseInt(e.style.width));
ok(wBand < 100, `zbyt szeroka kolumna się zwęża: 300 → ${wBand} (domyślnie ${wBand0})`);
await p.click('#head th[data-k="date"]', { button: "right" }); await sleep(100);   // kolumny: prawy przycisk na nagłówku (24.11)
await p.click("#colswidths"); await sleep(50);
ok(await p.$eval('#head th[data-k="band"]', e => parseInt(e.style.width)) === wBand0, "„Domyślne szerokości” w menu kolumn");
await p.keyboard.press("Escape"); await sleep(50);
ok(await p.$eval("#colsmenu", e => !e.classList.contains("open")), "Esc zamyka menu kolumn");

console.log("odległość i azymut:");
// niezależnie: lokator dekodowany inaczej (podział na pary), odległość z prawa cosinusów
const indep = (g1, g2) => {
  const dec = g => { g = g.toUpperCase(); let lon = -180, lat = -90, w = 360, h = 180; const steps = [[18, 18], [10, 10], [24, 24], [10, 10]];
    for (let i = 0; i < g.length / 2; i++) { const [nx, ny] = steps[i]; w /= nx; h /= ny;
      const a = g[2 * i], c = g[2 * i + 1]; const vx = /\d/.test(a) ? +a : a.charCodeAt(0) - 65, vy = /\d/.test(c) ? +c : c.charCodeAt(0) - 65;
      lon += vx * w; lat += vy * h; }
    return [lat + h / 2, lon + w / 2].map(x => x * Math.PI / 180); };
  const [p1, l1] = dec(g1), [p2, l2] = dec(g2);
  const km = 6371 * Math.acos(Math.sin(p1) * Math.sin(p2) + Math.cos(p1) * Math.cos(p2) * Math.cos(l2 - l1));
  const az = (Math.atan2(Math.sin(l2 - l1), Math.cos(p1) * Math.tan(p2) - Math.sin(p1) * Math.cos(l2 - l1)) * 180 / Math.PI + 360) % 360;
  return { km, az };
};
const mine = await p.evaluate(() => myGrid());
ok(mine === "KO11BB", `mój lokator z wybranej lokalizacji: ${mine}`);
for (const g of ["FN31PR", "JN58TD", "KO11BB44", "PM95VQ", "RE78"]) {
  await p.click("#call", { clickCount: 3 }); await p.type("#call", "TE5TXA");
  await p.click("#grid", { clickCount: 3 }); await p.type("#grid", g);
  const got = await p.evaluate(() => pathInfo()), exp = indep(mine, g);
  const row = await p.$$eval("#info td", t => { const i = t.findIndex(x => x.textContent === "Odległość"); return i >= 0 ? t[i + 1].textContent : ""; });
  ok(Math.abs(got.km - exp.km) < 0.5 && Math.abs(((got.az - exp.az + 540) % 360) - 180) < 0.5,
    `${mine} → ${g}: ${Math.round(got.km)} km / ${got.az.toFixed(1)}° (niezależnie ${Math.round(exp.km)} km / ${exp.az.toFixed(1)}°) · panel: „${row}”`);
}
const w1aw = await p.evaluate(() => { document.getElementById("grid").value = "FN31PR"; return pathInfo(); });
ok(w1aw.km > 6800 && w1aw.km < 7300 && w1aw.az > 290 && w1aw.az < 310, `wiarygodność: Dom → W1AW ${Math.round(w1aw.km)} km, ${Math.round(w1aw.az)}°`);
await p.click("#grid", { clickCount: 3 }); await p.type("#grid", "RE78");
ok((await p.$eval("#info", e => e.textContent)).includes("≈ "), "lokator 4-znakowy → wynik przybliżony (≈)");
await p.click("#grid", { clickCount: 3 }); await p.keyboard.press("Backspace");
ok(!(await p.$eval("#info", e => e.textContent)).includes("Odległość") && (await p.$eval("#map", e => e.textContent)).includes("lokatora korespondenta"),
  "bez lokatora korespondenta: brak odległości, w mapie podpowiedź");

console.log("najnowsza łączność bez lokatora (FT8):");
await p.click("#grid", { clickCount: 3 }); await p.keyboard.press("Backspace");
await p.click("#call", { clickCount: 3 }); await p.type("#call", "DK2FM"); await sleep(100);
const dk = await p.evaluate(() => { const td = [...document.querySelectorAll("#info td")]; const v = k => { const i = td.findIndex(x => x.textContent === k); return i >= 0 ? td[i + 1].textContent : null; };
  return { grid: document.getElementById("grid").value, row: v("Lokator"), dist: v("Odległość") }; });
ok(dk.grid === "JO61" && dk.row === "JO61" && dk.dist && dk.dist.includes("km"), `DK2FM: lokator ze starszej łączności ${JSON.stringify(dk)}`);
await p.click("#call", { clickCount: 3 }); await p.type("#call", "SQ3RAX"); await sleep(100);
const rix = await p.$$eval("#rows tr", r => r.findIndex(x => [...x.cells].some(c => c.textContent === "JO82")) + 1);
await p.click(`#rows tr:nth-child(${rix}) td:nth-child(5)`); await sleep(450);
const sq = await p.evaluate(() => { const td = [...document.querySelectorAll("#info td")]; const i = td.findIndex(x => x.textContent === "Odległość");
  return { grid: document.getElementById("grid").value, dist: i >= 0 ? td[i + 1].textContent : null, km: Math.round(pathInfo()?.km || 0) }; });
ok(sq.grid === "JO82" && sq.dist && sq.dist.includes(sq.km.toLocaleString("pl")), `klik w wiersz SQ3RAX z JO82 → odległość w panelu ${JSON.stringify(sq)}`);
await p.click("#call", { clickCount: 3 }); await p.keyboard.press("Backspace"); await p.click("#grid", { clickCount: 3 }); await p.keyboard.press("Backspace");

console.log("panel korespondenta:");
const vis = sel => p.$eval(sel, e => e.offsetParent !== null);
await p.click("#grid"); await p.type("#grid", "JN58TD");
ok(!(await vis("#infotabs")) && await vis("#info") && await vis("#map"), "szeroko (1500 px): dane i mapa obok siebie, bez zakładek");
await p.setViewport({ width: 1000, height: 900 }); await sleep(200);
ok(await vis("#infotabs") && await vis("#info") && !(await vis("#map")), "wąsko (1000 px): zakładki, widać dane");
await p.click('#infotabs button[data-tab="map"]'); await sleep(100);
ok(!(await vis("#info")) && await vis("#map") && (await p.$eval("#map .dir", e => e.textContent)).includes("°"), "zakładka Mapa: kierunek " + await p.$eval("#map .dir", e => e.textContent));
await p.reload(); await sleep(300);
ok(await vis("#map") && !(await vis("#info")), "wybrana zakładka przetrwała przeładowanie");
await p.click('#infotabs button[data-tab="info"]');

console.log("pasek radia:");
const arrows = await p.$$eval("#kstep, #radioedit select", s => s.map(x => getComputedStyle(x).backgroundImage));
ok(arrows.every(a => a === "none"), `listy w pasku radia bez strzałek (${arrows.join(", ")})`);
ok((await p.$eval("#profile", e => getComputedStyle(e).backgroundImage)) !== "none", "inne listy zachowują strzałkę");

console.log(fails ? `NIEUDANE: ${fails}` : "wszystko zgodne");
console.log("błędy strony:", errors.length || fails ? [...errors, ...(fails ? [`nieudane sprawdzenia: ${fails}`] : [])] : "brak");
await b.close();
