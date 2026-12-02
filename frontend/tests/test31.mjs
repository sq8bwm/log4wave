// pusta baza (pierwsze uruchomienie): brak lokalizacji = brak profilu. Interfejs nie może się wywrócić
// (był TypeError na LOCATIONS[profile].find), zapis łączności ma wyjaśnić, skąd wziąć profil, i nie gubić formularza.
// Dwa warianty: A — zupełnie pusta baza (0 łączności, 0 lokalizacji), B — łączności bez lokalizacji.
import { createRequire } from "module";
const require = createRequire(process.env.PUPPETEER_FROM || import.meta.url);
const puppeteer = require("puppeteer-core");
const ROOT = new URL("../..", import.meta.url).pathname.replace(/\/$/, "");
const b = await puppeteer.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", headless: "new", args: ["--no-sandbox"] });
let fails = 0;
const ok = (c, m) => { console.log((c ? "  ✓ " : "  ✗ ") + m); if (!c) fails++; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

async function open(emptyLog, lang = "pl") {
  const p = await b.newPage(); await p.setViewport({ width: 1500, height: 900 });
  await p.evaluateOnNewDocument(l => { localStorage.setItem("makieta-jezyk", l); window.LOCS = []; }, lang);   // jak list_locations na pustej bazie
  if (emptyLog) {   // dane.js podmienione na pusty log (jak list_qsos na pustej bazie)
    await p.setRequestInterception(true);
    p.on("request", r => r.url().endsWith("/data.js") ? r.respond({ status: 200, contentType: "text/javascript", body: "const QSOS = [];" }) : r.continue());
  }
  const errors = []; p.on("pageerror", e => errors.push(String(e)));
  await p.goto(`file://${ROOT}/frontend/index.html`); await sleep(300);
  return { p, errors };
}

for (const [name, emptyLog] of [["A: pusta baza", true], ["B: łączności bez lokalizacji", false]]) {
  console.log(name + ":");
  const { p, errors } = await open(emptyLog);
  const n = await p.evaluate(() => log.length);
  ok(emptyLog ? n === 0 : n > 0, `łączności w logu: ${n}`);
  ok(await p.evaluate(() => typeof render === "function" && profile === null && PROFILES.length === 0), "app.js wczytany do końca, profil = brak");
  const bar = await p.evaluate(() => ({ prof: $("profile").value, pd: $("profile").disabled, ld: $("location").disabled, xd: $("extrabtn").disabled,
    border: getComputedStyle($("profile")).borderColor, warn: getComputedStyle(document.documentElement).getPropertyValue("--warn").trim() }));
  ok(bar.prof === "brak znaku" && bar.pd && bar.ld && bar.xd, `pasek: „${bar.prof}”, profil/lokalizacja/+ wyłączone`);
  ok(await p.evaluate(() => /Brak znaku/.test($("map").innerText)), "panel mapy: brak profilu (nie „lokalizacja bez lokatora”)");
  ok(bar.border !== "" && bar.border.replace(/\s/g, "") !== "rgb(0,0,0)", `ramka profilu wyróżniona (${bar.border}, --warn ${bar.warn})`);

  // wpisanie i Enter → okno z wyjaśnieniem, nic nie zapisane, formularz zostaje
  await p.click("#call"); await p.type("#call", "TE5TPU"); await p.type("#name", "Test"); await p.keyboard.press("Enter"); await sleep(150);
  const dlg = await p.evaluate(() => document.getElementById("uidlg")?.innerText || "");
  ok(/Brak znaku/.test(dlg) && /--import-qlog/.test(dlg) && /--add-account/.test(dlg), "Enter → okno „Brak profilu” z drogą do profilu");
  ok(await p.evaluate(n0 => log.length === n0 && !log.some(q => q.callsign === "TE5TPU"), n), "nic nie zapisane");
  await p.keyboard.press("Escape"); await sleep(100);
  ok(await p.evaluate(() => !document.getElementById("uidlg") && $("call").value === "TE5TPU" && $("name").value === "Test"), "Esc zamyka okno, formularz zostaje wypełniony");

  // drugi raz → „Ustawienia → Profile” otwiera właściwy dział z opisem
  await p.click("#call"); await p.keyboard.press("Enter"); await sleep(150);
  await p.click("#uidlg-ok"); await sleep(150);
  const set = await p.evaluate(() => ({ open: !$("setbg").hidden, sec: setSec, txt: $("setmenu").innerText }));
  ok(set.open && set.sec === "profiles" && /Brak znaków/.test(set.txt), `przycisk otwiera Ustawienia → Profile (${set.sec}) z opisem`);
  await p.keyboard.press("Escape"); await sleep(100);

  // skróty i przełączanie, które dotykają profilu
  await p.click("#call"); await p.keyboard.down("Control"); await p.keyboard.press("1"); await p.keyboard.up("Control"); await sleep(50);
  ok(await p.evaluate(() => $("extrabtn").textContent === "+"), "Ctrl+1 bez profili nic nie robi");
  if (!emptyLog) {   // klik w wiersz (panel, odległość z mojego lokatora — brak) i edycja wpisu
    await p.evaluate(() => { $("call").value = ""; render(); });
    const box = await (await p.$("#rows tr")).boundingBox();
    await p.mouse.click(box.x + 60, box.y + box.height / 2, { clickCount: 1 }); await sleep(50);
    await p.mouse.click(box.x + 60, box.y + box.height / 2, { clickCount: 2 }); await sleep(200);
    ok(await p.evaluate(() => !$("editbg").hidden && $("e_st").options.length > 0), "dwuklik otwiera edycję (znak stacji z wpisu)");
    await p.keyboard.press("Escape");
  }
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}

console.log("po angielsku:");
{
  const { p, errors } = await open(true, "en");
  ok(await p.evaluate(() => $("profile").value) === "no callsign", "pasek: „no callsign”");
  await p.click("#call"); await p.type("#call", "TE5TPU"); await p.keyboard.press("Enter"); await sleep(150);
  const dlg = await p.evaluate(() => document.getElementById("uidlg")?.innerText || "");
  ok(/No station callsign/.test(dlg) && !/[ąćęłńóśźżĄĆĘŁŃÓŚŹŻ]/.test(dlg), "okno po angielsku, bez polskich liter");
  ok(errors.length === 0, "bez błędów JS" + (errors.length ? ": " + errors.join(" | ") : ""));
  await p.close();
}
await b.close();
console.log(fails ? `NIEUDANE: ${fails}` : "wszystko OK");
process.exit(fails ? 1 : 0);
