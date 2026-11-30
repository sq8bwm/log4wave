#!/usr/bin/env python3
"""Test nowych lokalizacji (schemat 10, 24.11 — Marek: „zajmij się tworzeniem lokalizacji”) na atrapie Waveloga
i pustej bazie w nowym katalogu.

Sprawdza: zapis lokalizacji (nazwa domyślna, duplikat, zły lokator, aktywna ★), założenie stacji w Wavelogu przy
wysyłce (kraj i strefy z innej stacji znaku, referencje), dopięcie do aktywnego logbooka, wysłanie łączności z nowej
lokalizacji na nową stację, brak duplikatów przy kolejnych przebiegach i pełnej synchronizacji, odmowę dla tokenu
klubowego poniżej oficera (uwaga, bez ponawiania), konto bez station:write i lokalizację bez konta, brak sieci (czeka).
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
T = tempfile.mkdtemp(prefix="logger-test-lokalizacje.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1

def clear_test_tokens(url):
    """Wszystkie wpisy sejfu z testowym adresem (127.0.0.1) — także klucze z operatorem (schemat 12: „wavelog:20/SQ8BWM@…”),
    których dawne sprzątanie po user_id nie łapało (27.11: 8 takich wpisów zostało w sejfie Marka)."""
    if not url.startswith("http://127.0.0.1:"):
        return
    r = subprocess.run(["secret-tool", "search", "--all", "service", "pl.sq8bwm.log4wave"], capture_output=True, text=True)
    for line in (r.stdout + r.stderr).splitlines():
        if line.startswith("attribute.username = ") and line.endswith("@" + url):
            subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", line.split(" = ", 1)[1]], capture_output=True)



s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
OSOB, KLUB, BEZ = "wl2_" + "a" * 40, "wl2_" + "b" * 40, "wl2_" + "c" * 40
DIST_JO90AA_JN99LQ = 75.4   # calc_distance(qra2latlong) z Waveloga dev (PHP w kontenerze), 24.11
FULL = "qso:read,qso:write,qso:delete,station:read,station:write,logbook:read,logbook:write"


def st(i, uid, name, call, grid, pota=""):
    return {"id": i, "user_id": uid, "uuid": f"s{i}", "name": name, "callsign": call, "gridsquare": grid, "city": "", "dxcc": 269,
            "cq": 15, "itu": 28, "pota": pota, "wwff": "", "sota": "", "sig": "", "sig_info": "", "power": 100, "active": 1}


def post(path, body):
    r = urllib.request.urlopen(urllib.request.Request(URL + path, json.dumps(body).encode(), {"Content-Type": "application/json"}))
    return json.loads(r.read())


def state():
    return json.loads(urllib.request.urlopen(URL + "/__test/state").read())


def run(*a, stdin=None):
    return subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)


def sync(acc, *extra):
    r = run("--sync", "--account", str(acc), "--json", *extra)
    js = [json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
    return (js[0]["report"] if js else None), r.stderr


def add_loc(**kw):
    r = run("--add-location", json.dumps(kw))
    return (int(r.stdout.strip()) if r.returncode == 0 else None), r.stderr.strip()


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port),
                        "--token", f"{OSOB}=SQ8ABC:30:{FULL}", "--token", f"{KLUB}=SN0LPU:20:{FULL},club_level=3",
                        "--token", f"{BEZ}=SQ8XYZ:40"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {"stations": [st(31, 30, "Dom", "SQ8ABC", "KO11AA"), st(6, 20, "SN0LPU — Dom", "SN0LPU", "KO11BB"),
                                       st(41, 40, "Dom", "SQ8XYZ", "KO11XY")],
                          "logbooks": [{"id": 1, "user_id": 30, "name": "Główny", "active": True, "station_ids": [31]},
                                       {"id": 2, "user_id": 30, "name": "Zawody", "active": False, "station_ids": []}]})
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    c = sqlite3.connect(DB)
    ok(c.execute("PRAGMA user_version").fetchone()[0] == 12, "schemat 12")
    ok(run("--add-account", URL, stdin=OSOB + "\n").returncode == 0, "konto osobiste SQ8ABC (1)")
    ok(run("--add-account", URL, "--name", "SN0LPU", "--operator", "SQ8ABC", "--club", stdin=KLUB + "\n").returncode == 0, "konto klubowe SN0LPU, członek (2)")
    ok(run("--add-account", URL, stdin=BEZ + "\n").returncode == 0, "konto SQ8XYZ bez station:write (3)")
    c.execute("INSERT INTO location (callsign, name, grid, active, source, created_at, updated_at) VALUES ('SN0LPU','Dom','KO11BB',1,'manual','x','x')")
    c.commit()
    for a in (1, 2, 3):
        rep, err = sync(a)
        ok(rep is not None, f"pierwsza synchronizacja konta {a}{'' if rep else ': ' + err[-300:]}")

    print("zapis lokalizacji:")
    lid, err = add_loc(callsign="sq8abc", grid="ko01xh", pota="pl-0371", account_id=1)
    row = c.execute("SELECT name, grid, my_pota_ref, wavelog_pending, active, source, account_id FROM location WHERE id=?", (lid,)).fetchone() if lid else None
    ok(row == ("Aktywacja POTA PL-0371", "KO01XH", "PL-0371", 1, 0, "manual", 1), f"POTA bez nazwy: {row} {err}")
    _, err = add_loc(callsign="SQ8ABC", grid="KO01XH45", pota="PL-0371", account_id=1)
    ok(err.endswith("loc.err.dup|Aktywacja POTA PL-0371"), f"ta sama (6 znaków lokatora + referencje) odrzucona: {err}")
    _, err = add_loc(callsign="SQ8ABC", grid="KO1", account_id=1)
    ok("loc.err.grid|KO1" in err, f"zły lokator odrzucony: {err}")
    _, err = add_loc(callsign="SQ8ABC", grid="KO11AA", sig="GMA", account_id=1)
    ok("loc.err.sig|" in err, f"SIG bez SIG_INFO odrzucony: {err}")
    lid2, err = add_loc(callsign="SQ8ABC", name="Działka", grid="KO11AB", qth="Puławy", active=True, account_id=1)
    act = c.execute("SELECT name FROM location WHERE callsign='SQ8ABC' AND active=1").fetchall()
    ok(act == [("Działka",)], f"„aktywna” zabiera gwiazdkę poprzedniej: {act}")

    # łączność wpisana na nowej lokalizacji POTA, zanim stacja powstała w Wavelogu
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 my_pota_ref, operator, sync_state, source, created_at, updated_at)
                 VALUES ('t-pota', '2026-11-24T10:00:00.000Z', '2026-11-24T10:00:00.000Z', 'TE5TPA', '40m', 'SSB', 'LSB', 7.15, '59', '59',
                 'SQ8ABC', 'KO01XH', 'PL-0371', 'SQ8ABC', 'local', 'manual', 'x', 'x')""")
    c.commit()

    print("wysyłka zakłada stacje:")
    rep, err = sync(1, "--push")
    S = state()
    new = [x for x in S["stations"] if x["user_id"] == 30 and x["id"] != 31]
    by = {x["name"]: x for x in new}
    pota = by.get("Aktywacja POTA PL-0371", {})
    ok(len(new) == 2 and pota.get("pota") == "PL-0371" and pota.get("gridsquare") == "KO01XH" and (pota.get("dxcc"), pota.get("cq"), pota.get("itu")) == (269, 15, 28),
       f"dwie stacje w Wavelogu; POTA z referencją, kraj i strefy z innej stacji znaku: {[(x['name'], x['gridsquare'], x.get('pota'), x['dxcc']) for x in new]}")
    ok(by.get("Działka", {}).get("city") == "Puławy", f"QTH → city: {by.get('Działka', {}).get('city')}")
    lb = {x["id"]: x["station_ids"] for x in S["logbooks"]}
    ok(sorted(lb[1]) == sorted([31] + [x["id"] for x in new]) and lb[2] == [], f"dopięte do AKTYWNEGO logbooka: {lb}")
    rows = c.execute("SELECT name, wavelog_station_id, wavelog_pending, wavelog_note FROM location WHERE id IN (?,?)", (lid, lid2)).fetchall()
    ok(all(r[1] in [x["id"] for x in new] and r[2] == 0 and r[3] is None for r in rows), f"lokalizacje powiązane: {rows}")
    ok(rep and rep["stations_created"]["n"] == 2, f"raport: {rep and rep['stations_created']}")
    sent = [(q["call"], q["station_id"]) for q in S["qsos"] if q["call"] == "TE5TPA"]
    ok(sent == [("TE5TPA", pota.get("id"))], f"łączność z nowej lokalizacji wysłana na nową stację: {sent}")
    rep, err = sync(1, "--push")
    ok(len([x for x in state()["stations"] if x["user_id"] == 30]) == 3 and rep and rep["stations_created"]["n"] == 0, "kolejna wysyłka: bez nowych stacji")
    nloc = c.execute("SELECT count(*) FROM location WHERE callsign='SQ8ABC'").fetchone()[0]
    rep, err = sync(1)
    ok(rep and rep["stations_new"]["n"] == 0 and c.execute("SELECT count(*) FROM location WHERE callsign='SQ8ABC'").fetchone()[0] == nloc,
       f"pełna synchronizacja: bez zdublowanych lokalizacji ({nloc}, nowe {rep and rep['stations_new']['n']})")

    print("stacja już jest w Wavelogu:")
    post("/__test/seed", {"stations": [st(35, 30, "Wyprawa", "SQ8ABC", "JO90AA")]})
    lid3, err = add_loc(callsign="SQ8ABC", name="Wyprawa JO90", grid="JO90AA", account_id=1)
    rep, err = sync(1, "--push")
    r3 = c.execute("SELECT wavelog_station_id, wavelog_pending FROM location WHERE id=?", (lid3,)).fetchone()
    ok(r3 == (35, 0) and len([x for x in state()["stations"] if x["user_id"] == 30]) == 4, f"powiązana z istniejącą, bez nowej: {r3}")

    print("token klubowy poniżej oficera:")
    lid4, err = add_loc(callsign="SN0LPU", name="Puławy", grid="KO01XJ", account_id=2, dxcc=269, cq=15, itu=28)
    rep, err = sync(2, "--push")
    r4 = c.execute("SELECT wavelog_station_id, wavelog_pending, wavelog_note FROM location WHERE id=?", (lid4,)).fetchone()
    ok(r4[0] is None and r4[1] == 0 and "oficer" in (r4[2] or ""), f"nie założona, uwaga: {r4}")
    ok(rep and rep["errors"]["n"] == 1 and len([x for x in state()["stations"] if x["user_id"] == 20]) == 1, f"jeden błąd w raporcie, w Wavelogu bez zmian: {rep and rep['errors']}")
    rep, err = sync(2, "--push")
    ok(rep and rep["errors"]["n"] == 0, "bez ponawiania przy kolejnej wysyłce")
    # oficer założył ręcznie — synchronizacja wiąże
    post("/__test/seed", {"stations": [st(7, 20, "SN0LPU — Puławy", "SN0LPU", "KO01XJ")]})
    rep, err = sync(2)
    ok(c.execute("SELECT wavelog_station_id FROM location WHERE id=?", (lid4,)).fetchone()[0] == 7, "stacja założona przez oficera — powiązana przy synchronizacji")

    print("bez prawa zakładania i bez konta:")
    lid5, _ = add_loc(callsign="SQ8XYZ", grid="KO11XW", account_id=3)
    lid6, _ = add_loc(callsign="SQ9NEW", grid="KN09AA")
    r5 = c.execute("SELECT wavelog_pending, account_id FROM location WHERE id=?", (lid5,)).fetchone()
    r6 = c.execute("SELECT wavelog_pending, account_id, active FROM location WHERE id=?", (lid6,)).fetchone()
    ok(r5 == (0, 3), f"konto bez station:write: tylko w loggerze, przypisana do konta {r5}")
    ok(r6 == (0, None, 1), f"bez konta: tylko w loggerze; pierwsza lokalizacja znaku jest aktywna {r6}")

    print("zmiana lokalizacji:")
    upd = lambda **kw: run("--update-location", json.dumps(kw))
    r = upd(id=lid2, name="Działka nad Wisłą", qth="Włostowice", active=True)
    ok(r.stdout.strip() == "do wysłania", f"nazwa i QTH powiązanej lokalizacji → do wysłania ({r.stdout.strip()} {r.stderr.strip()})")
    rep, err = sync(1, "--push")
    s43 = next(x for x in state()["stations"] if x["id"] == 43)
    ok((s43["name"], s43["city"]) == ("Działka nad Wisłą", "Włostowice") and rep and rep["stations_updated"]["n"] == 1,
       f"PATCH stacji #43: {(s43['name'], s43['city'])}, raport {rep and rep['stations_updated']}")
    ok(c.execute("SELECT wavelog_patch FROM location WHERE id=?", (lid2,)).fetchone()[0] == 0, "znacznik zdjęty po wysłaniu")
    rep, err = sync(1)
    ok(c.execute("SELECT name FROM location WHERE id=?", (lid2,)).fetchone()[0] == "Działka nad Wisłą", "pełna synchronizacja zostawia nową nazwę")
    dom = c.execute("SELECT id FROM location WHERE callsign='SQ8ABC' AND wavelog_station_id=31").fetchone()[0]
    r = upd(id=dom, name="Dom", qth="", active=True)
    act = c.execute("SELECT name FROM location WHERE callsign='SQ8ABC' AND active=1").fetchall()
    ok(r.stdout.strip() == "zapisane" and act == [("Dom",)], f"sama ★ — tylko w loggerze, gwiazdka przeniesiona ({r.stdout.strip()}, {act})")
    ok(not any(x.get("active") is True and x["id"] != 31 for x in state()["stations"] if x["user_id"] == 30), "aktywna stacja Waveloga nieruszana")
    r = upd(id=dom, name="  ", qth="", active=False)
    ok("loc.err.name|" in r.stderr, f"pusta nazwa odrzucona: {r.stderr.strip()}")
    r = upd(id=lid4, name="Puławy — klub", qth="", active=False)
    rep, err = sync(2, "--push")
    r4 = c.execute("SELECT name, wavelog_patch, wavelog_note FROM location WHERE id=?", (lid4,)).fetchone()
    ok(rep and rep["errors"]["n"] == 1 and r4[1] == 0 and "oficer" in (r4[2] or ""), f"klub poniżej oficera: odmowa z uwagą {r4}")
    rep, err = sync(2)
    ok(c.execute("SELECT name FROM location WHERE id=?", (lid4,)).fetchone()[0] == "SN0LPU — Puławy", "synchronizacja przywraca nazwę z Waveloga (obie strony zgodne)")

    print("przenoszenie łączności:")
    for u, call, mm, state_ in (("m-a", "TE5TMA", "10", "local"), ("m-b", "TE5TMB", "11", "local"), ("m-c", "TE5TMC", "12", "local")):
        c.execute(f"""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                     operator, sync_state, source, created_at, updated_at)
                     VALUES (?, '2026-11-24T{mm}:00:00.000Z', '2026-11-24T{mm}:00:00.000Z', ?, '20m', 'SSB', 'USB', 14.2, '59', '59',
                     'SQ8ABC', 'KO11AA', 'SQ8ABC', ?, 'manual', 'x', 'x')""", (u, call, state_))
    c.commit()
    rep, err = sync(1, "--push")
    wl = {u: c.execute("SELECT wavelog_id FROM qso WHERE uuid=?", (u,)).fetchone()[0] for u in ("m-a", "m-b", "m-c")}
    ok(all(wl.values()), f"trzy łączności w Wavelogu (stacja Dom): {wl}")
    post("/__test/edit", {"id": wl["m-c"], "lotw_qsl_sent": "Y", "qrzcom_qso_upload_status": "M"})
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('m-d', '2026-11-24T13:00:00.000Z', '2026-11-24T13:00:00.000Z', 'TE5TMD', '20m', 'SSB', 'USB', 14.2, '59', '59',
                 'SQ8ABC', 'KO11AA', 'SQ8ABC', 'off', 'manual', 'x', 'x')""")
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('m-x', '2026-11-24T14:00:00.000Z', '2026-11-24T14:00:00.000Z', 'TE5TMX', '20m', 'SSB', 'USB', 14.2, '59', '59',
                 'SQ8XYZ', 'KO11XY', 'SQ8XYZ', 'off', 'manual', 'x', 'x')""")
    c.commit()
    mv = lambda uu, loc, *x: json.loads(run("--move-qsos", ",".join(uu), "--location", str(loc), *x).stdout or "null")
    before = json.dumps(state()["qsos"], sort_keys=True)
    d = mv(["m-a", "m-b", "m-c", "m-d", "m-x"], lid, "--dry-run")
    why = {b[0]: b[2] for b in d["blocked"]} if d else {}
    ok(d and len(d["wavelog"]) == 2 and len(d["local"]) == 1 and set(why) == {"m-c", "m-x"} and d["done"] == 0,
       f"próba: 2 usunąć i wysłać na nowo, 1 lokalnie, 2 nieruszane — {d and (d['wavelog'], d['local'])}")
    ok("LoTW wysłana" in why.get("m-c", "") and "QRZ.com wysłana" in why.get("m-c", ""), f"powód: {why.get('m-c')}")
    ok("inny znak" in why.get("m-x", ""), f"powód: {why.get('m-x')}")
    ok(json.dumps(state()["qsos"], sort_keys=True) == before and c.execute("SELECT my_grid FROM qso WHERE uuid='m-d'").fetchone()[0] == "KO11AA",
       "próba niczego nie zmienia (ani w Wavelogu, ani tutaj)")
    d = mv(["m-a", "m-b", "m-c", "m-d"], lid)
    S = state()
    ids = {q["id"] for q in S["qsos"]}
    ok(d and d["done"] == 3 and wl["m-a"] not in ids and wl["m-b"] not in ids and wl["m-c"] in ids, f"naprawdę: 3 przeniesione, w Wavelogu usunięte A i B, C zostaje ({d and d['done']})")
    rows = {r[0]: r[1:] for r in c.execute("SELECT uuid, my_grid, my_pota_ref, wavelog_id, sync_state FROM qso WHERE uuid IN ('m-a','m-c','m-d')")}
    ok(rows["m-a"] == ("KO01XH", "PL-0371", None, "send") and rows["m-d"][:2] == ("KO01XH", "PL-0371") and rows["m-c"][0] == "KO11AA",
       f"lokalnie: A do wysłania z nowym lokatorem i POTA, D przeniesiona, C bez zmian {rows}")
    rep, err = sync(1, "--push")
    S = state()
    a = [(q["call"], q["station_id"]) for q in S["qsos"] if q["call"] in ("TE5TMA", "TE5TMB")]
    ok(sorted(a) == [("TE5TMA", pota["id"]), ("TE5TMB", pota["id"])], f"wysyłka: A i B na stacji POTA, po jednej ({a})")
    rep, err = sync(1)
    ok(rep and rep["conflicts"]["n"] == 0 and rep["inserted"]["n"] == 0 and rep["remote_deleted"]["n"] == 0,
       f"pełna synchronizacja potem: bez konfliktów, dopisań i usunięć ({rep and (rep['conflicts']['n'], rep['inserted']['n'], rep['remote_deleted']['n'])})")
    las, _ = add_loc(callsign="SQ8ABC", name="Las", grid="KO11AD")
    d = mv(["m-a"], las, "--dry-run")
    ok(d and d["blocked"] and "nie ma stacji" in d["blocked"][0][2], f"do lokalizacji bez stacji — wysłana nieruszana ({d and d['blocked']})")
    post("/__test/noadif", {"on": True})
    d = mv(["m-a"], dom, "--dry-run")
    ok(d and d["blocked"] and "nie umiem odczytać" in d["blocked"][0][2], f"serwer bez listy ADIF — nieruszana ({d and d['blocked']})")
    post("/__test/noadif", {"on": False})

    print("usuwanie lokalizacji:")
    post("/__test/delstation", {"id": 43})
    rep, err = sync(1)
    r2 = c.execute("SELECT wavelog_station_id, wavelog_note FROM location WHERE id=?", (lid2,)).fetchone()
    ok(r2[0] is None and "#43 usunięta" in (r2[1] or "") and rep and rep["stations_notes"]["n"] >= 1, f"stacja usunięta w Wavelogu → lokalizacja odpięta z uwagą {r2}")
    dl = lambda i: run("--delete-location", str(i))
    r = dl(lid)
    ok(r.returncode != 0 and "loc.err.used|" in r.stderr, f"z łącznościami — nie usuwa ({r.stderr.strip()})")
    act_before = c.execute("SELECT id FROM location WHERE callsign='SQ8ABC' AND active=1").fetchone()[0]
    r = upd(id=lid2, name="Działka nad Wisłą", qth="Włostowice", active=True)
    r = dl(lid2)
    left = c.execute("SELECT count(*) FROM location WHERE id=?", (lid2,)).fetchone()[0]
    act = c.execute("SELECT name FROM location WHERE callsign='SQ8ABC' AND active=1").fetchall()
    ok(r.returncode == 0 and left == 0 and len(act) == 1, f"pusta i domyślna — usunięta, ★ przechodzi dalej ({act}, przedtem lokalizacja {act_before})")
    rep, err = sync(1)
    ok(c.execute("SELECT count(*) FROM location WHERE name LIKE 'Działka%'").fetchone()[0] == 0, "synchronizacja jej nie odtwarza (stacji już nie ma)")

    print("usunięta łączność, potem usunięta stacja:")
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('m-w', '2026-11-24T15:00:00.000Z', '2026-11-24T15:00:00.000Z', 'TE5TMW', '20m', 'SSB', 'USB', 14.2, '59', '59',
                 'SQ8ABC', 'JO90AA', 'SQ8ABC', 'local', 'manual', 'x', 'x')""")
    c.execute("UPDATE qso SET grid='JN99LQ' WHERE uuid='m-w'")
    c.commit()
    sync(1, "--push")
    ok(c.execute("SELECT wavelog_station_id FROM qso WHERE uuid='m-w'").fetchone()[0] == 35, "łączność wysłana na stację #35 (Wyprawa)")
    dist = [q.get("distance") for q in state()["qsos"] if q["call"] == "TE5TMW"]
    ok(dist == [DIST_JO90AA_JN99LQ], f"dystans wysłany jak liczy Wavelog (JO90AA → JN99LQ, wzorzec z PHP Waveloga): {dist}")
    c.execute("UPDATE qso SET deleted_at='2026-11-24T16:00:00.000Z', sync_version=sync_version+1, sync_state='queued' WHERE uuid='m-w'"); c.commit()
    sync(1, "--push")
    ok(c.execute("SELECT sync_state FROM qso WHERE uuid='m-w'").fetchone()[0] == "synced" and not [q for q in state()["qsos"] if q["call"] == "TE5TMW"],
       "usunięta tutaj i w Wavelogu (potwierdzone)")
    post("/__test/delstation", {"id": 35})
    rep, err = sync(1)
    ok(rep and rep["foreign_station"]["n"] == 0, f"stacja usunięta potem — potwierdzone usunięcie nie wraca jako „spoza konta” ({rep and rep['foreign_station']})")

    print("brak sieci:")
    lid7, _ = add_loc(callsign="SQ8ABC", name="Ogród", grid="KO11AC", account_id=1)
    srv.terminate(); srv.wait()
    rep, err = sync(1, "--push")
    r7 = c.execute("SELECT wavelog_station_id, wavelog_pending FROM location WHERE id=?", (lid7,)).fetchone()
    ok(r7 == (None, 1), f"czeka na następny przebieg: {r7}")
finally:
    srv.terminate()
    for uid in (20, 30, 40):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"katalog {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
