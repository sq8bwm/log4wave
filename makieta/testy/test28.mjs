// okno ustawień (działy, Esc, klik obok), używane pasma i emisje w listach, minimalny rozmiar i nieprzezroczysty pasek stanu
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
await p.evaluateOnNewDocument(() => localStorage.setItem("makieta-jezyk", "pl"));
const errors = []; p.on("pageerror", e => errors.push(String(e)));
await p.goto(new URL("../index.html", import.meta.url).href);
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));
const open = () => p.evaluate(() => !document.getElementById("setbg").hidden);

console.log("okno ustawień:");
await p.click("#setbtn");
ok(await open(), "⚙ otwiera okno");
const secs = await p.$$eval("#setnav button", b => b.map(x => x.textContent));
ok(secs.length === 11 && secs.at(-2) === "DX Cluster" && secs.at(-1) === "O programie", "działy: " + secs.join(" | "));
await p.keyboard.press("Escape"); await sleep(100);
ok(!(await open()) && await p.evaluate(() => document.activeElement.id) === "call", "Esc zamyka, kursor wraca do znaku");
await p.click("#setbtn"); await p.mouse.click(30, 880); await sleep(100);
ok(!(await open()), "klik obok okna zamyka");
await p.click("#setbtn"); await p.click("#setclose"); await sleep(100);
ok(!(await open()), "przycisk Zamknij zamyka");
await p.click("#setbtn"); await p.click('#setnav button[data-sec="cat"]');
// 21.11: CAT działa w aplikacji (test32); w makiecie pola nieaktywne z wyjaśnieniem
ok(await p.$eval("#setmenu", e => e.textContent.includes("W makiecie połączenia z radiem nie ma") && !!e.querySelector("fieldset[disabled] #cathost")), "dział Radio w makiecie: pola nieaktywne, wyjaśnienie");
await p.keyboard.type("SP"); await sleep(50);
ok(await p.$eval("#call", e => e.value) === "", "pisanie przy otwartym oknie nie trafia do pola znaku");

console.log("źródła danych o korespondencie:");
await p.click('#setnav button[data-sec="lookup"]');
const order = () => p.$$eval("#srclist tr[data-src]", r => r.map(x => x.dataset.src + (x.querySelector("input").checked ? "+" : "-")).join(","));
ok(await order() === "log+,wavelog+,hamqth-,qrz-", "domyślnie: " + await order());
ok(await p.$eval('#srclist tr[data-src="log"] input', e => e.disabled), "mój log zawsze włączony");
await p.click('#srclist tr[data-src="hamqth"] button[data-srcmv="-1"]'); await sleep(50);
await p.click('#srclist tr[data-src="hamqth"] input'); await sleep(50);
await p.click('#srclist tr[data-src="qrz"] input'); await sleep(50);
await p.click('#srclist tr[data-src="wavelog"] input'); await sleep(50);
ok(await order() === "log+,hamqth+,wavelog-,qrz+", "HamQTH w górę, QRZ włączone, Wavelog wyłączony: " + await order());
await p.reload(); await sleep(300); await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]');
ok(await order() === "log+,hamqth+,wavelog-,qrz+", "kolejność przetrwała przeładowanie");
ok(await p.$eval('input[name="lookupwhen"]:checked', e => e.value) === "first", "domyślnie: pytaj następne tylko, gdy poprzednie nie zna znaku");
await p.click('input[name="lookupwhen"][value="missing"]'); await p.reload(); await sleep(300); await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]');
ok(await p.$eval('input[name="lookupwhen"]:checked', e => e.value) === "missing", "wybór „gdy brakuje pól” przetrwał przeładowanie");
const lk = () => p.$$eval("#lkfields input", i => i.map(x => x.dataset.lkfield + (x.checked ? "+" : "-") + (x.disabled ? "!" : "")).join(","));
ok(await lk() === "name+,grid+,qth-,photo-,address-,email-,zones-", "pola domyślne: imię i lokator, aktywne przy „gdy brakuje pól” — " + await lk());
await p.click('#lkfields input[data-lkfield="photo"]'); await p.click('#lkfields input[data-lkfield="name"]');
ok(await p.$eval("#lklogstops", e => e.checked) && await p.$eval("#lkskiplog", e => e.disabled), "domyślnie: znak w logu → bez serwisów; opcja pól z logu wtedy nieaktywna");
await p.click("#lklogstops"); await sleep(50);
ok(!(await p.$eval("#lkskiplog", e => e.disabled)), "po wyłączeniu opcja pól z logu aktywna");
await p.click("#lkskiplog"); await p.$eval("#lkcache", e => { e.value = "3"; e.dispatchEvent(new Event("change", { bubbles: true })); });
await p.reload(); await sleep(300); await p.click("#setbtn"); await p.click('#setnav button[data-sec="lookup"]');
ok(await lk() === "name-,grid+,qth-,photo+,address-,email-,zones-" && !(await p.$eval("#lklogstops", e => e.checked)) && !(await p.$eval("#lkskiplog", e => e.checked)) && await p.$eval("#lkcache", e => e.value) === "3",
   "pola, „nie szukaj pól z logu” i pamięć 3 dni przetrwały przeładowanie");
await p.click('input[name="lookupwhen"][value="first"]'); await sleep(50);
ok(await p.$$eval("#lkfields input", i => i.every(x => x.disabled)), "przy „gdy nie zna znaku” lista pól nieaktywna");
await p.evaluate(() => { for (const k of ["makieta-zrodla-pola", "makieta-zrodla-opcje"]) localStorage.removeItem(k); });
await p.evaluate(() => { localStorage.removeItem("makieta-zrodla"); localStorage.removeItem("makieta-zrodla-kiedy"); }); await p.click("#setclose");
await p.click("#setbtn");

console.log("pasma i emisje:");
await p.click('#setnav button[data-sec="bands"]');
const chk = async (attr, k) => { await p.click(`#setmenu input[data-${attr}="${k}"]`); await sleep(50); };
await chk("band", "60m"); await chk("band", "4m");
await p.click('#setnav button[data-sec="modes"]'); await chk("mode", "AM"); await chk("mode", "JS8");
await p.click("#setclose");
await p.click("#catmode"); await sleep(100);   // ręcznie: listy pasma i emisji w pasku radia
const bands = await p.$$eval("#mband option", o => o.map(x => x.value)), modes = await p.$$eval("#mmode option", o => o.map(x => x.value));
ok(!bands.includes("60m") && bands.includes("4m"), "pasek radia: bez 60m, z 4m — " + bands.join(","));
ok(!modes.includes("AM") && modes.includes("JS8"), "pasek radia: bez AM, z JS8 — " + modes.join(","));
await p.click("#catmode");
// edycja łączności z wyłączonego pasma: pasmo zostaje na liście i jest wybrane
await p.evaluate(() => { usedBands.delete("40m"); localStorage.setItem("makieta-pasma", JSON.stringify([...usedBands])); });
const id = await p.evaluate(() => log.find(q => q.band === "40m")._id);
await p.evaluate(id => openEdit(id), id); await sleep(100);
ok(await p.$eval("#e_band", e => e.value) === "40m", "edycja łączności z 40m przy wyłączonym 40m: wybrane „" + await p.$eval("#e_band", e => e.value) + "”");
await p.keyboard.press("Escape");
await p.reload(); await sleep(300);
ok(await p.evaluate(() => !usedBands.has("60m") && usedBands.has("4m") && !usedModes.has("AM") && usedModes.has("JS8")), "wybór przetrwał przeładowanie");
// nie da się wyłączyć wszystkich
await p.click("#setbtn"); await p.click('#setnav button[data-sec="modes"]');
for (const m of await p.$$eval("#setmenu input[data-mode]:checked", i => i.map(x => x.dataset.mode))) await chk("mode", m);
ok(await p.evaluate(() => usedModes.size) === 1, "co najmniej jedna emisja zostaje włączona: " + await p.evaluate(() => [...usedModes].join()));
await p.click("#setclose");
await p.evaluate(() => { localStorage.removeItem("makieta-pasma"); localStorage.removeItem("makieta-emisje"); });

console.log("minimalny rozmiar:");
await p.setViewport({ width: 900, height: 450 }); await p.reload(); await sleep(300);
const m = await p.evaluate(() => {
  const r = id => document.getElementById(id).getBoundingClientRect();
  return { bodyW: document.body.scrollWidth, bodyH: document.body.scrollHeight, status: r("status").top, log: r("logwrap").bottom,
           bg: getComputedStyle(document.getElementById("status")).backgroundColor };
});
ok(m.bodyW >= 1200 && m.bodyH >= 600, `za małe okno: strona ma co najmniej 1200 × 600 (${m.bodyW} × ${m.bodyH}), przewija się zamiast się nakładać`);
ok(m.status >= m.log - 1, `pasek stanu pod logiem (${Math.round(m.status)} ≥ ${Math.round(m.log)})`);
ok(!/rgba\(.*, 0\)|transparent/.test(m.bg), "pasek stanu nieprzezroczysty: " + m.bg);
await p.setViewport({ width: 1200, height: 600 }); await sleep(200);
const n = await p.evaluate(() => ({ w: document.documentElement.scrollWidth, h: document.documentElement.scrollHeight,
  rows: [...document.querySelectorAll("#rows tr")].filter(r => { const b = r.getBoundingClientRect(), w = document.getElementById("tablewrap").getBoundingClientRect(); return b.top >= w.top && b.bottom <= w.bottom; }).length }));
ok(n.w <= 1200 && n.h <= 600 && n.rows >= 3, `1200 × 600 mieści się bez przewijania, widać ${n.rows} wierszy logu`);

console.log(fails ? `NIEUDANE: ${fails}` : "wszystko zgodne");
console.log("błędy strony:", errors.length || fails ? [...errors, ...(fails ? [`nieudane sprawdzenia: ${fails}`] : [])] : "brak");
await b.close();
