#!/usr/bin/env python3
"""Two tokens of one club station (schema 12) — Wavelog mock, an empty database in a new directory.

Both accounts can and will have an SN0LPU token: the officer's token (SQ8BWM, level 9) and a member's token (SQ8BWA,
level 3). Wavelog (Qso_resource since 3.1): a member sees and changes only their own QSOs, and on upload the server always
writes their callsign as the operator; an officer sees the whole club log and keeps the operator from the program. Checks:
1) a second token of the same club = a second account (it used to overwrite the first), separate secret-store entries;
   the first one's token stored before schema 12 (key without an operator) moves to the key with an operator;
2) sync with the second token links the station to THE SAME location and does not duplicate QSOs the first token knows;
3) a new QSO goes with its operator's token: SQ8BWA — with the member's token, SQ8BWM — with the officer's; an operator
   without their own token — with the location's main token (officer, the operator stays from the program);
4) a member's token does not treat QSOs it cannot see as "deleted in Wavelog"; deletion is judged by the token that
   linked them;
5) renewing a token with an operator — the same account; a token without an operator with two club accounts — refused.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-two-tokens.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
TM, TA, TX = "wl2_" + "a1" * 20, "wl2_" + "b2" * 20, "wl2_" + "c3" * 20
SC = "qso:read,qso:write,qso:delete,station:read"
KEY = lambda op: f"wavelog:77/{op}@{URL}"
OLDKEY = f"wavelog:77@{URL}"


def secret(user):
    return subprocess.run(["secret-tool", "lookup", "service", "pl.sq8bwm.log4wave", "username", user], capture_output=True, text=True).stdout.strip()


def secret_set(user, value):
    subprocess.run(["secret-tool", "store", "--label", "two tokens test", "service", "pl.sq8bwm.log4wave", "username", user], input=value, text=True, check=True)


def secret_clear(user):
    subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", user], capture_output=True)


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


def q(sql, *a):
    c = sqlite3.connect(DB)
    try:
        return c.execute(sql, a).fetchall()
    finally:
        c.close()


def rq(i, call, op, d):
    return {"id": i, "station_id": 6, "call": call, "qso_date": d, "band": "40m", "mode": "SSB", "submode": "LSB", "freq": 7150000,
            "rst_sent": "59", "rst_rcvd": "57", "gridsquare": "KO22", "name": "", "qth": "", "comment": "", "notes": None,
            "sota_ref": None, "pota_ref": None, "wwff_ref": None, "iota": None, "sig": None, "sig_info": None, "operator": op}


def local(uuid, call, op, t):
    c = sqlite3.connect(DB)
    now = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES (?, ?, ?, ?, '40m', 'SSB', 'LSB', 7.15, '59', '59', 'SN0LPU', 'KO11BB', ?, 'local', 'manual', ?, ?)""",
              (uuid, t, t, call, op, now, now))
    c.commit()
    c.close()


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port),
                        "--token", f"{TM}=SN0LPU:77:{SC},club_level=9,member=SQ8BWM",
                        "--token", f"{TA}=SN0LPU:77:{SC},club_level=3,member=SQ8BWA",
                        "--token", f"{TX}=SN0LPU:77:{SC},club_level=3,member=SQ8XYZ"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {"stations": [{"id": 6, "user_id": 77, "uuid": "s6", "name": "SN0LPU — Dom", "callsign": "SN0LPU", "gridsquare": "KO11BB",
                                        "city": "", "dxcc": 269, "cq": 15, "itu": 28, "pota": "", "wwff": "", "sota": "", "sig": "", "sig_info": "",
                                        "power": 100, "active": 1}],
                          "qsos": [rq(101, "TE5TM", "SQ8BWM", "2026-11-20 10:00:00"), rq(102, "TE5TA", "SQ8BWA", "2026-11-20 11:00:00")]})

    print("accounts and secret store:")
    r = run("--add-account", URL, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM", "--club", stdin=TM + "\n")
    ok(r.returncode == 0 and secret(KEY("SQ8BWM")) == TM, f"officer's token under the key with an operator ({r.stderr.strip()[-100:]})")
    # as before schema 12: the club token under a key without an operator
    secret_clear(KEY("SQ8BWM")); secret_set(OLDKEY, TM)
    run("--account-stations", "1", "--set", "6")   # empty database: a club token without locations takes nothing by default
    rep, err = sync(1)
    ok(rep is not None and rep["inserted"]["n"] == 2, f"first sync with the officer's token: both QSOs inserted ({rep and rep['inserted']['n']}) {err.strip()[-150:] if not rep else ''}")
    ok(secret(KEY("SQ8BWM")) == TM and secret(OLDKEY) == "", "token from before schema 12 moved under the key with an operator, old entry removed")
    secret_clear(KEY("SQ8BWM")); secret_set(OLDKEY, TM)   # the old key once more — adding the second token must move it
    r = run("--add-account", URL, "--name", "SN0LPU op SQ8BWA", "--operator", "SQ8BWA", stdin=TA + "\n")
    accs = q("SELECT id, name, operator FROM account ORDER BY id")
    ok(r.returncode == 0 and accs == [(1, "SN0LPU op SQ8BWM", "SQ8BWM"), (2, "SN0LPU op SQ8BWA", "SQ8BWA")],
       f"member's token — a second account, the first unchanged: {accs} {r.stderr.strip()[-120:]}")
    ok(secret(KEY("SQ8BWA")) == TA and secret(KEY("SQ8BWM")) == TM and secret(OLDKEY) == "",
       "two separate tokens in the secret store; the officer's token moved from the old key before adding the second one")
    r = run("--add-account", URL, "--operator", "SQ8BWA", stdin=TA + "\n")
    ok(r.returncode == 0 and len(q("SELECT id FROM account")) == 2, "renewing the token with the same operator — the same account")
    r = run("--add-account", URL, stdin=TA + "\n")
    ok(r.returncode != 0 and "kilka kont" in (r.stdout + r.stderr) and len(q("SELECT id FROM account")) == 2,
       f"token without an operator with two club accounts — refused: {(r.stdout + r.stderr).strip()[:110]}")

    print("sync with the second token:")
    rep, err = sync(2)
    locs = q("SELECT id, wavelog_station_id FROM location")
    links = q("SELECT location_id, account_id FROM location_account ORDER BY account_id")
    ok(rep is not None and len(locs) == 1 and links == [(locs[0][0], 1), (locs[0][0], 2)],
       f"station #6 on the same location, both tokens linked: {locs} {links} {err.strip()[-150:] if not rep else ''}")
    n = q("SELECT count(*) FROM qso WHERE deleted_at IS NULL")[0][0]
    ok(rep is not None and rep["inserted"]["n"] == 0 and n == 2, f"no duplicates: inserted {rep and rep['inserted']['n']}, QSOs {n}")

    print("upload with the operator's token:")
    local("n-bwa", "TE5NA", "SQ8BWA", "2026-11-26T12:00:00.000Z")
    local("n-bwm", "TE5NM", "SQ8BWM", "2026-11-26T12:05:00.000Z")
    local("n-kjc", "TE5NK", "SQ8KJC", "2026-11-26T12:10:00.000Z")   # a guest without a token — goes with the officer's token
    rep, err = sync(1, "--push")
    calls = {x["call"]: x.get("operator") for x in state()["qsos"]}
    ok("TE5NM" in calls and "TE5NK" in calls and "TE5NA" not in calls,
       f"the officer's token sent SQ8BWM and the guest, not the SQ8BWA QSO: {sorted(calls)}")
    ok(calls.get("TE5NK") == "SQ8KJC", f"guest sent with the officer's token with their own operator: {calls.get('TE5NK')}")
    rep, err = sync(2, "--push")
    calls = {x["call"]: x.get("operator") for x in state()["qsos"]}
    acc = dict(q("SELECT uuid, wavelog_account_id FROM qso WHERE uuid IN ('n-bwa','n-bwm','n-kjc')"))
    ok(calls.get("TE5NA") == "SQ8BWA" and acc == {"n-bwa": 2, "n-bwm": 1, "n-kjc": 1},
       f"SQ8BWA QSO sent with the member's token ({calls.get('TE5NA')}); account links: {acc}")
    # a full sync with the officer's token after the member's upload — knows it (shared id), does not insert it again
    rep, err = sync(1)
    n = q("SELECT count(*) FROM qso WHERE deleted_at IS NULL")[0][0]
    ok(rep is not None and rep["inserted"]["n"] == 0 and rep["posted"]["n"] == 0 and n == 5,
       f"the officer's token sees the member's QSO as known: inserted {rep and rep['inserted']['n']}, sent {rep and rep['posted']['n']}, QSOs {n}")

    print("deletions in Wavelog:")
    wl_m = q("SELECT wavelog_id FROM qso WHERE call = 'TE5TM'")[0][0]
    post("/__test/delete", {"ids": [wl_m]})
    rep, err = sync(2)
    gone = q("SELECT deleted_at IS NOT NULL FROM qso WHERE call = 'TE5TM'")[0][0]
    ok(rep is not None and rep["remote_deleted"]["n"] == 0 and not gone and rep["sent_but_missing"]["n"] == 0,
       f"the member's token does not judge other people's QSOs (deleted {rep and rep['remote_deleted']['n']}, \"missing\" {rep and rep['sent_but_missing']['n']})")
    rep, err = sync(1)
    gone = q("SELECT deleted_at IS NOT NULL FROM qso WHERE call = 'TE5TM'")[0][0]
    ok(rep is not None and rep["remote_deleted"]["n"] == 1 and gone, f"officer's token: deleted in Wavelog ({rep and rep['remote_deleted']['n']})")

    print("third token, unlinking:")
    # a member token that no longer sees the station (e.g. left the club): only it is unlinked, the location stays with the others
    r = run("--add-account", URL, "--operator", "SQ8XYZ", stdin=TX + "\n")
    rep, err = sync(3)
    ok(rep is not None and len(q("SELECT * FROM location_account")) == 3, f"third token linked ({err.strip()[-100:] if not rep else ''})")
    ok(q("SELECT count(*) FROM location")[0][0] == 1, "still one location")
    r = run("--remove-account", "3")
    ok(r.returncode == 0 and secret(KEY("SQ8XYZ")) == "" and secret(KEY("SQ8BWA")) == TA, "removing the account deletes only its token")
finally:
    srv.terminate()
    for k in (KEY("SQ8BWM"), KEY("SQ8BWA"), KEY("SQ8XYZ"), OLDKEY):
        secret_clear(k)
print(f"directory: {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
