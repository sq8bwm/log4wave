#!/usr/bin/env python3
"""Test of choosing an account's stations (schema 7) against the Wavelog mock and an empty database in a new directory.

An officer's club token sees the whole club log (SN0LPU: 7 stations, 5755 QSOs, only 464 of them from home). Checks:
a club token by default takes only the stations matching the logger's locations (no new locations, no other people's
QSOs); an explicit choice; unselecting a station after sync is not a "deletion in Wavelog"; upload does not go to an
unselected station; a personal account takes all stations by default.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-stations.")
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
CLUB, PERSONAL = "wl2_" + "e" * 40, "wl2_" + "f" * 40


def st(i, uid, name, call, grid, pota=""):
    return {"id": i, "user_id": uid, "uuid": f"s{i}", "name": name, "callsign": call, "gridsquare": grid, "city": "", "dxcc": 269,
            "cq": 15, "itu": 28, "pota": pota, "wwff": "", "sota": "", "sig": "", "sig_info": "", "power": 100, "active": 0}


def qso(sid, call, d):
    return {"station_id": sid, "call": call, "qso_date": d, "band": "40m", "mode": "SSB", "submode": "LSB", "freq": 7150000,
            "rst_sent": "59", "rst_rcvd": "57", "gridsquare": "KO22", "name": "", "qth": "", "comment": "", "notes": None,
            "sota_ref": None, "pota_ref": None, "wwff_ref": None, "iota": None, "sig": None, "sig_info": None}


def post(path, body):
    r = urllib.request.urlopen(urllib.request.Request(URL + path, json.dumps(body).encode(), {"Content-Type": "application/json"}))
    return json.loads(r.read())


def run(*a, stdin=None):
    return subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)


def sync(*extra):
    r = run("--sync", "--account", "1", "--json", *extra)
    js = [json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
    return (js[0]["report"] if js else None), r.stderr


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port),
                        "--token", f"{CLUB}=SN0LPU:20", "--token", f"{PERSONAL}=SQ8ABC:30"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {
        "stations": [st(6, 20, "SN0LPU — Dom", "SN0LPU", "KO11BB"), st(1, 20, "SN0LPU — Puławy (klub)", "SN0LPU", "KO01XJ"),
                     st(10, 20, "SN0LPU — POTA", "SN0LPU", "KO01XH", "PL-0371"),
                     st(31, 30, "Dom", "SQ8ABC", "KO11AA"), st(32, 30, "Działka", "SQ8ABC", "KO11AB")],
        "qsos": [qso(6, "TE5TMA", "2026-10-10 17:00:00"), qso(6, "TE5TMB", "2026-10-10 17:05:00"),
                 qso(1, "TE5TPA", "2025-05-01 10:00:00"), qso(1, "TE5TPB", "2025-05-01 10:05:00"), qso(1, "TE5TPC", "2025-05-01 10:10:00"),
                 qso(10, "TE5TPO", "2026-09-19 12:00:00"),
                 qso(31, "TE5TOA", "2026-01-01 10:00:00"), qso(32, "TE5TOB", "2026-01-02 10:00:00")]})
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    c = sqlite3.connect(DB)
    now = "2026-11-23T12:00:00.000Z"
    c.execute("INSERT INTO location (callsign, name, grid, active, source, created_at, updated_at) VALUES ('SN0LPU','Dom','KO11BB',1,'manual',:n,:n)", {"n": now})
    c.commit()
    r = run("--add-account", URL, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM", "--club", stdin=CLUB + "\n")
    ok(r.returncode == 0, "club account added")

    print("club token, default:")
    ch = [json.loads(x) for x in run("--account-stations", "1").stdout.splitlines() if x.startswith("{")]
    sel = {x["id"]: (x["selected"], x["default"], x["location"]) for x in ch}
    ok(sel == {6: (True, True, "Dom"), 1: (False, False, None), 10: (False, False, None)}, f"selection dialog: {sel}")
    rep, err = sync("--dry-run")
    ok(rep and rep["remote_total"] == 2 and rep["inserted"]["n"] == 2 and rep["stations_new"]["n"] == 0, f"dry run: only Dom — {rep and (rep['remote_total'], rep['inserted']['n'], rep['stations_new']['n'])}")
    ok(rep and rep["stations_skipped"]["n"] == 2 and all("Dom" not in x for x in rep["stations_skipped"]["ex"]), f"skipped: {rep and rep['stations_skipped']['ex']}")
    rep, err = sync()
    calls = sorted(x[0] for x in c.execute("SELECT call FROM qso WHERE deleted_at IS NULL"))
    ok(calls == ["TE5TMA", "TE5TMB"], f"only QSOs from home in the database: {calls}")
    ok(c.execute("SELECT count(*) FROM location").fetchone()[0] == 1, "no new locations")

    print("explicit choice:")
    run("--account-stations", "1", "--set", "6,1")
    rep, err = sync()
    calls = sorted(x[0] for x in c.execute("SELECT call FROM qso WHERE deleted_at IS NULL"))
    ok(rep and rep["inserted"]["n"] == 3 and rep["stations_new"]["n"] == 1 and len(calls) == 5, f"+ Puławy: inserted {rep and rep['inserted']['n']}, a new location, total {len(calls)}")
    run("--account-stations", "1", "--set", "6")
    rep, err = sync()
    calls = sorted(x[0] for x in c.execute("SELECT call FROM qso WHERE deleted_at IS NULL"))
    ok(rep and rep["remote_deleted"]["n"] == 0 and len(calls) == 5 and rep["foreign_station"]["n"] == 0,
       f"Puławy unselected: nothing \"deleted in Wavelog\" ({rep and rep['remote_deleted']['n']}), QSOs stay ({len(calls)})")
    # a QSO logged here on the Puławy location (linked but not selected) — does not go to Wavelog
    lid = c.execute("SELECT id FROM location WHERE grid='KO01XJ'").fetchone()[0]
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('t-pul', '2026-11-23T10:00:00.000Z', '2026-11-23T10:00:00.000Z', 'TE5TNP', '40m', 'SSB', 'LSB', 7.15, '59', '59',
                 'SN0LPU', 'KO01XJ', 'SQ8BWM', 'local', 'manual', :n, :n)""", {"n": now})
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('t-mot', '2026-11-23T10:05:00.000Z', '2026-11-23T10:05:00.000Z', 'TE5TNM', '40m', 'SSB', 'LSB', 7.15, '59', '59',
                 'SN0LPU', 'KO11BB', 'SQ8BWM', 'local', 'manual', :n, :n)""", {"n": now})
    c.commit()
    rep, err = sync("--push")
    state = json.loads(urllib.request.urlopen(URL + "/__test/state").read())
    sent = {q["call"]: q.get("station_id") for q in state["qsos"] if q["call"] in ("TE5TNP", "TE5TNM")}
    ok(sent == {"TE5TNM": 6}, f"upload: only to the selected station (Dom), not to Puławy — {sent}")

    print("personal account, all by default:")
    r = run("--add-account", URL, stdin=PERSONAL + "\n")
    rep2 = run("--sync", "--account", "2", "--json", "--dry-run")
    js = [json.loads(x) for x in rep2.stdout.splitlines() if x.startswith("{")]
    rr = js[0]["report"] if js else {}
    ok(rr.get("remote_total") == 2 and rr.get("stations_skipped", {}).get("n") == 0 and rr.get("stations_new", {}).get("n") == 2,
       f"both SQ8ABC stations: {rr.get('remote_total')}, skipped {rr.get('stations_skipped', {}).get('n')}")
    run("--account-stations", "1", "--set", "default")
    ok(c.execute("SELECT stations FROM account WHERE id=1").fetchone()[0] is None, "\"default\" → back to the default rule")
finally:
    srv.terminate()
    for uid in (20, 30):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
