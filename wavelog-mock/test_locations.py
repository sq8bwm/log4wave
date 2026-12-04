#!/usr/bin/env python3
"""Test of new locations (schema 10) against the Wavelog mock and an empty database in a new directory.

Checks: saving a location (default name, duplicate, bad locator, active ★), creating the station in Wavelog on upload
(country and zones from another station of the callsign, references), attaching it to the active logbook, sending a QSO
from the new location to the new station, no duplicates on later runs and on a full sync, refusal for a club token
below officer (a note, no retries), an account without station:write and a location without an account, no network
(waits).
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-locations.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1

def clear_test_tokens(url):
    """All secret-store entries with the test address (127.0.0.1) — including keys with an operator (schema 12:
    "wavelog:20/SQ8BWM@…"), which the old cleanup by user_id missed (8 such entries were left in a real secret store)."""
    if not url.startswith("http://127.0.0.1:"):
        return
    r = subprocess.run(["secret-tool", "search", "--all", "service", "pl.sq8bwm.log4wave"], capture_output=True, text=True)
    for line in (r.stdout + r.stderr).splitlines():
        if line.startswith("attribute.username = ") and line.endswith("@" + url):
            subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", line.split(" = ", 1)[1]], capture_output=True)



s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
PERSONAL, CLUB, NO_STATION_WRITE = "wl2_" + "a" * 40, "wl2_" + "b" * 40, "wl2_" + "c" * 40
DIST_JO90AA_JN99LQ = 75.4   # calc_distance(qra2latlong) from Wavelog dev (PHP in a container)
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


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port),
                        "--token", f"{PERSONAL}=SQ8ABC:30:{FULL}", "--token", f"{CLUB}=SN0LPU:20:{FULL},club_level=3",
                        "--token", f"{NO_STATION_WRITE}=SQ8XYZ:40"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {"stations": [st(31, 30, "Dom", "SQ8ABC", "KO11AA"), st(6, 20, "SN0LPU — Dom", "SN0LPU", "KO11BB"),
                                       st(41, 40, "Dom", "SQ8XYZ", "KO11XY")],
                          "logbooks": [{"id": 1, "user_id": 30, "name": "Główny", "active": True, "station_ids": [31]},
                                       {"id": 2, "user_id": 30, "name": "Zawody", "active": False, "station_ids": []}]})
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    c = sqlite3.connect(DB)
    ok(c.execute("PRAGMA user_version").fetchone()[0] == 12, "schema 12")
    ok(run("--add-account", URL, stdin=PERSONAL + "\n").returncode == 0, "personal account SQ8ABC (1)")
    ok(run("--add-account", URL, "--name", "SN0LPU", "--operator", "SQ8ABC", "--club", stdin=CLUB + "\n").returncode == 0, "club account SN0LPU, member (2)")
    ok(run("--add-account", URL, stdin=NO_STATION_WRITE + "\n").returncode == 0, "account SQ8XYZ without station:write (3)")
    c.execute("INSERT INTO location (callsign, name, grid, active, source, created_at, updated_at) VALUES ('SN0LPU','Dom','KO11BB',1,'manual','x','x')")
    c.commit()
    for a in (1, 2, 3):
        rep, err = sync(a)
        ok(rep is not None, f"first sync of account {a}{'' if rep else ': ' + err[-300:]}")

    print("saving locations:")
    lid, err = add_loc(callsign="sq8abc", grid="ko01xh", pota="pl-0371", account_id=1)
    row = c.execute("SELECT name, grid, my_pota_ref, wavelog_pending, active, source, account_id FROM location WHERE id=?", (lid,)).fetchone() if lid else None
    ok(row == ("Aktywacja POTA PL-0371", "KO01XH", "PL-0371", 1, 0, "manual", 1), f"POTA without a name: {row} {err}")
    _, err = add_loc(callsign="SQ8ABC", grid="KO01XH45", pota="PL-0371", account_id=1)
    ok(err.endswith("loc.err.dup|Aktywacja POTA PL-0371"), f"the same one (6 locator characters + references) rejected: {err}")
    _, err = add_loc(callsign="SQ8ABC", grid="KO1", account_id=1)
    ok("loc.err.grid|KO1" in err, f"bad locator rejected: {err}")
    _, err = add_loc(callsign="SQ8ABC", grid="KO11AA", sig="GMA", account_id=1)
    ok("loc.err.sig|" in err, f"SIG without SIG_INFO rejected: {err}")
    lid2, err = add_loc(callsign="SQ8ABC", name="Działka", grid="KO11AB", qth="Puławy", active=True, account_id=1)
    act = c.execute("SELECT name FROM location WHERE callsign='SQ8ABC' AND active=1").fetchall()
    ok(act == [("Działka",)], f"\"active\" takes the star from the previous one: {act}")

    # a QSO logged on the new POTA location before the station exists in Wavelog
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 my_pota_ref, operator, sync_state, source, created_at, updated_at)
                 VALUES ('t-pota', '2026-11-24T10:00:00.000Z', '2026-11-24T10:00:00.000Z', 'TE5TPA', '40m', 'SSB', 'LSB', 7.15, '59', '59',
                 'SQ8ABC', 'KO01XH', 'PL-0371', 'SQ8ABC', 'local', 'manual', 'x', 'x')""")
    c.commit()

    print("upload creates stations:")
    rep, err = sync(1, "--push")
    S = state()
    new = [x for x in S["stations"] if x["user_id"] == 30 and x["id"] != 31]
    by = {x["name"]: x for x in new}
    pota = by.get("Aktywacja POTA PL-0371", {})
    ok(len(new) == 2 and pota.get("pota") == "PL-0371" and pota.get("gridsquare") == "KO01XH" and (pota.get("dxcc"), pota.get("cq"), pota.get("itu")) == (269, 15, 28),
       f"two stations in Wavelog; POTA with the reference, country and zones from another station of the callsign: {[(x['name'], x['gridsquare'], x.get('pota'), x['dxcc']) for x in new]}")
    ok(by.get("Działka", {}).get("city") == "Puławy", f"QTH → city: {by.get('Działka', {}).get('city')}")
    lb = {x["id"]: x["station_ids"] for x in S["logbooks"]}
    ok(sorted(lb[1]) == sorted([31] + [x["id"] for x in new]) and lb[2] == [], f"attached to the ACTIVE logbook: {lb}")
    rows = c.execute("SELECT name, wavelog_station_id, wavelog_pending, wavelog_note FROM location WHERE id IN (?,?)", (lid, lid2)).fetchall()
    ok(all(r[1] in [x["id"] for x in new] and r[2] == 0 and r[3] is None for r in rows), f"locations linked: {rows}")
    ok(rep and rep["stations_created"]["n"] == 2, f"report: {rep and rep['stations_created']}")
    sent = [(q["call"], q["station_id"]) for q in S["qsos"] if q["call"] == "TE5TPA"]
    ok(sent == [("TE5TPA", pota.get("id"))], f"QSO from the new location sent to the new station: {sent}")
    rep, err = sync(1, "--push")
    ok(len([x for x in state()["stations"] if x["user_id"] == 30]) == 3 and rep and rep["stations_created"]["n"] == 0, "next upload: no new stations")
    nloc = c.execute("SELECT count(*) FROM location WHERE callsign='SQ8ABC'").fetchone()[0]
    rep, err = sync(1)
    ok(rep and rep["stations_new"]["n"] == 0 and c.execute("SELECT count(*) FROM location WHERE callsign='SQ8ABC'").fetchone()[0] == nloc,
       f"full sync: no duplicated locations ({nloc}, new {rep and rep['stations_new']['n']})")

    print("station already in Wavelog:")
    post("/__test/seed", {"stations": [st(35, 30, "Wyprawa", "SQ8ABC", "JO90AA")]})
    lid3, err = add_loc(callsign="SQ8ABC", name="Wyprawa JO90", grid="JO90AA", account_id=1)
    rep, err = sync(1, "--push")
    r3 = c.execute("SELECT wavelog_station_id, wavelog_pending FROM location WHERE id=?", (lid3,)).fetchone()
    ok(r3 == (35, 0) and len([x for x in state()["stations"] if x["user_id"] == 30]) == 4, f"linked to the existing one, no new one: {r3}")

    print("club token below officer:")
    lid4, err = add_loc(callsign="SN0LPU", name="Puławy", grid="KO01XJ", account_id=2, dxcc=269, cq=15, itu=28)
    rep, err = sync(2, "--push")
    r4 = c.execute("SELECT wavelog_station_id, wavelog_pending, wavelog_note FROM location WHERE id=?", (lid4,)).fetchone()
    ok(r4[0] is None and r4[1] == 0 and "oficer" in (r4[2] or ""), f"not created, note: {r4}")
    ok(rep and rep["errors"]["n"] == 1 and len([x for x in state()["stations"] if x["user_id"] == 20]) == 1, f"one error in the report, Wavelog unchanged: {rep and rep['errors']}")
    rep, err = sync(2, "--push")
    ok(rep and rep["errors"]["n"] == 0, "no retry on the next upload")
    # an officer created it manually — sync links it
    post("/__test/seed", {"stations": [st(7, 20, "SN0LPU — Puławy", "SN0LPU", "KO01XJ")]})
    rep, err = sync(2)
    ok(c.execute("SELECT wavelog_station_id FROM location WHERE id=?", (lid4,)).fetchone()[0] == 7, "station created by an officer — linked on sync")

    print("without the right to create and without an account:")
    lid5, _ = add_loc(callsign="SQ8XYZ", grid="KO11XW", account_id=3)
    lid6, _ = add_loc(callsign="SQ9NEW", grid="KN09AA")
    r5 = c.execute("SELECT wavelog_pending, account_id FROM location WHERE id=?", (lid5,)).fetchone()
    r6 = c.execute("SELECT wavelog_pending, account_id, active FROM location WHERE id=?", (lid6,)).fetchone()
    ok(r5 == (0, 3), f"account without station:write: only in the logger, assigned to the account {r5}")
    ok(r6 == (0, None, 1), f"no account: only in the logger; the first location of a callsign is active {r6}")

    print("editing a location:")
    upd = lambda **kw: run("--update-location", json.dumps(kw))
    r = upd(id=lid2, name="Działka nad Wisłą", qth="Włostowice", active=True)
    ok(r.stdout.strip() == "to send", f"name and QTH of a linked location → to be sent ({r.stdout.strip()} {r.stderr.strip()})")
    rep, err = sync(1, "--push")
    s43 = next(x for x in state()["stations"] if x["id"] == 43)
    ok((s43["name"], s43["city"]) == ("Działka nad Wisłą", "Włostowice") and rep and rep["stations_updated"]["n"] == 1,
       f"PATCH of station #43: {(s43['name'], s43['city'])}, report {rep and rep['stations_updated']}")
    ok(c.execute("SELECT wavelog_patch FROM location WHERE id=?", (lid2,)).fetchone()[0] == 0, "marker cleared after sending")
    rep, err = sync(1)
    ok(c.execute("SELECT name FROM location WHERE id=?", (lid2,)).fetchone()[0] == "Działka nad Wisłą", "full sync keeps the new name")
    dom = c.execute("SELECT id FROM location WHERE callsign='SQ8ABC' AND wavelog_station_id=31").fetchone()[0]
    r = upd(id=dom, name="Dom", qth="", active=True)
    act = c.execute("SELECT name FROM location WHERE callsign='SQ8ABC' AND active=1").fetchall()
    ok(r.stdout.strip() == "saved" and act == [("Dom",)], f"only ★ — logger only, star moved ({r.stdout.strip()}, {act})")
    ok(not any(x.get("active") is True and x["id"] != 31 for x in state()["stations"] if x["user_id"] == 30), "Wavelog's active station untouched")
    r = upd(id=dom, name="  ", qth="", active=False)
    ok("loc.err.name|" in r.stderr, f"empty name rejected: {r.stderr.strip()}")
    r = upd(id=lid4, name="Puławy — klub", qth="", active=False)
    rep, err = sync(2, "--push")
    r4 = c.execute("SELECT name, wavelog_patch, wavelog_note FROM location WHERE id=?", (lid4,)).fetchone()
    ok(rep and rep["errors"]["n"] == 1 and r4[1] == 0 and "oficer" in (r4[2] or ""), f"club below officer: refused with a note {r4}")
    rep, err = sync(2)
    ok(c.execute("SELECT name FROM location WHERE id=?", (lid4,)).fetchone()[0] == "SN0LPU — Puławy", "sync restores the name from Wavelog (both sides consistent)")

    print("moving QSOs:")
    for u, call, mm, state_ in (("m-a", "TE5TMA", "10", "local"), ("m-b", "TE5TMB", "11", "local"), ("m-c", "TE5TMC", "12", "local")):
        c.execute(f"""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                     operator, sync_state, source, created_at, updated_at)
                     VALUES (?, '2026-11-24T{mm}:00:00.000Z', '2026-11-24T{mm}:00:00.000Z', ?, '20m', 'SSB', 'USB', 14.2, '59', '59',
                     'SQ8ABC', 'KO11AA', 'SQ8ABC', ?, 'manual', 'x', 'x')""", (u, call, state_))
    c.commit()
    rep, err = sync(1, "--push")
    wl = {u: c.execute("SELECT wavelog_id FROM qso WHERE uuid=?", (u,)).fetchone()[0] for u in ("m-a", "m-b", "m-c")}
    ok(all(wl.values()), f"three QSOs in Wavelog (station Dom): {wl}")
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
    ok(d and len(d["wavelog"]) == 2 and len(d["local"]) == 2 and set(why) == {"m-c"} and d["done"] == 0,
       f"dry run: 2 to delete and send again, 2 local (also another callsign's), 1 untouched — {d and (d['wavelog'], d['local'])}")
    ok("LoTW wysłana" in why.get("m-c", "") and "QRZ.com wysłana" in why.get("m-c", ""), f"reason: {why.get('m-c')}")
    ok(json.dumps(state()["qsos"], sort_keys=True) == before and c.execute("SELECT my_grid FROM qso WHERE uuid='m-d'").fetchone()[0] == "KO11AA",
       "a dry run changes nothing (neither in Wavelog nor here)")
    d = mv(["m-a", "m-b", "m-c", "m-d"], lid)
    S = state()
    ids = {q["id"] for q in S["qsos"]}
    ok(d and d["done"] == 3 and wl["m-a"] not in ids and wl["m-b"] not in ids and wl["m-c"] in ids, f"for real: 3 moved, A and B deleted in Wavelog, C stays ({d and d['done']})")
    rows = {r[0]: r[1:] for r in c.execute("SELECT uuid, my_grid, my_pota_ref, wavelog_id, sync_state FROM qso WHERE uuid IN ('m-a','m-c','m-d')")}
    ok(rows["m-a"][:2] == ("KO01XH", "PL-0371") and rows["m-a"][2] not in (None, wl["m-a"]) and rows["m-a"][3] == "synced"
       and rows["m-d"][:2] == ("KO01XH", "PL-0371") and rows["m-c"][0] == "KO11AA",
       f"locally: A already linked to its new copy (sent before deleting the old one), D moved, C unchanged {rows}")
    rep, err = sync(1, "--push")
    S = state()
    a = [(q["call"], q["station_id"]) for q in S["qsos"] if q["call"] in ("TE5TMA", "TE5TMB")]
    ok(sorted(a) == [("TE5TMA", pota["id"]), ("TE5TMB", pota["id"])], f"upload: A and B on the POTA station, one each ({a})")
    rep, err = sync(1)
    ok(rep and rep["conflicts"]["n"] == 0 and rep["inserted"]["n"] == 0 and rep["remote_deleted"]["n"] == 0,
       f"full sync afterwards: no conflicts, inserts or deletions ({rep and (rep['conflicts']['n'], rep['inserted']['n'], rep['remote_deleted']['n'])})")
    las, _ = add_loc(callsign="SQ8ABC", name="Las", grid="KO11AD")
    d = mv(["m-a"], las, "--dry-run")
    ok(d and d["blocked"] and "nie ma stacji" in d["blocked"][0][2], f"to a location without a station — an uploaded QSO stays untouched ({d and d['blocked']})")
    post("/__test/noadif", {"on": True})
    d = mv(["m-a"], dom, "--dry-run")
    ok(d and d["blocked"] and "nie umiem odczytać" in d["blocked"][0][2], f"server without the ADIF list — untouched ({d and d['blocked']})")
    post("/__test/noadif", {"on": False})

    print("deleting locations:")
    post("/__test/delstation", {"id": 43})
    rep, err = sync(1)
    r2 = c.execute("SELECT wavelog_station_id, wavelog_note FROM location WHERE id=?", (lid2,)).fetchone()
    ok(r2[0] is None and "#43 usunięta" in (r2[1] or "") and rep and rep["stations_notes"]["n"] >= 1, f"station deleted in Wavelog → location unlinked with a note {r2}")
    dl = lambda i: run("--delete-location", str(i))
    r = dl(lid)
    ok(r.returncode != 0 and "loc.err.used|" in r.stderr, f"with QSOs — not deleted ({r.stderr.strip()})")
    act_before = c.execute("SELECT id FROM location WHERE callsign='SQ8ABC' AND active=1").fetchone()[0]
    r = upd(id=lid2, name="Działka nad Wisłą", qth="Włostowice", active=True)
    r = dl(lid2)
    left = c.execute("SELECT count(*) FROM location WHERE id=?", (lid2,)).fetchone()[0]
    act = c.execute("SELECT name FROM location WHERE callsign='SQ8ABC' AND active=1").fetchall()
    ok(r.returncode == 0 and left == 0 and len(act) == 1, f"empty and default — deleted, ★ moves on ({act}, previously location {act_before})")
    rep, err = sync(1)
    ok(c.execute("SELECT count(*) FROM location WHERE name LIKE 'Działka%'").fetchone()[0] == 0, "sync does not recreate it (the station is gone)")

    print("deleted QSO, then deleted station:")
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('m-w', '2026-11-24T15:00:00.000Z', '2026-11-24T15:00:00.000Z', 'TE5TMW', '20m', 'SSB', 'USB', 14.2, '59', '59',
                 'SQ8ABC', 'JO90AA', 'SQ8ABC', 'local', 'manual', 'x', 'x')""")
    c.execute("UPDATE qso SET grid='JN99LQ' WHERE uuid='m-w'")
    c.commit()
    sync(1, "--push")
    ok(c.execute("SELECT wavelog_station_id FROM qso WHERE uuid='m-w'").fetchone()[0] == 35, "QSO sent to station #35 (Wyprawa)")
    dist = [q.get("distance") for q in state()["qsos"] if q["call"] == "TE5TMW"]
    ok(dist == [DIST_JO90AA_JN99LQ], f"distance sent as Wavelog computes it (JO90AA → JN99LQ, reference value from Wavelog's PHP): {dist}")
    c.execute("UPDATE qso SET deleted_at='2026-11-24T16:00:00.000Z', sync_version=sync_version+1, sync_state='queued' WHERE uuid='m-w'"); c.commit()
    sync(1, "--push")
    ok(c.execute("SELECT sync_state FROM qso WHERE uuid='m-w'").fetchone()[0] == "synced" and not [q for q in state()["qsos"] if q["call"] == "TE5TMW"],
       "deleted here and in Wavelog (confirmed)")
    post("/__test/delstation", {"id": 35})
    rep, err = sync(1)
    ok(rep and rep["foreign_station"]["n"] == 0, f"station deleted afterwards — a confirmed deletion does not come back as \"outside the account\" ({rep and rep['foreign_station']})")

    print("no network:")
    lid7, _ = add_loc(callsign="SQ8ABC", name="Ogród", grid="KO11AC", account_id=1)
    srv.terminate(); srv.wait()
    rep, err = sync(1, "--push")
    r7 = c.execute("SELECT wavelog_station_id, wavelog_pending FROM location WHERE id=?", (lid7,)).fetchone()
    ok(r7 == (None, 1), f"waits for the next run: {r7}")
finally:
    srv.terminate()
    for uid in (20, 30, 40):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
