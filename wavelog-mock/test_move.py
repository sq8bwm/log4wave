#!/usr/bin/env python3
"""Moving QSOs to a location of another callsign and to another operator (sync::move_qsos) — Wavelog mock, an empty
database in a new directory.

Setup: two personal accounts (SQ8BWM, SQ8BWA) and two tokens of club station SN0LPU (officer SQ8BWM, member SQ8BWA).
Checks:
1) a sent QSO moved to another account's station: first sent there, then deleted from the old one; on a personal callsign
   the operator is always its owner (despite --operator); a full sync of both accounts afterwards — nothing to fix;
2) an unsent QSO — locally only, the upload goes with the new account's token;
3) with uploads/confirmations — untouched; to a location without a Wavelog station — untouched; nothing to change — "same";
4) only the operator on the same club station: deleted and sent again with the new operator's token (Wavelog would refuse
   a second copy on the same station as a duplicate);
5) club → personal: to the personal account's station, deleted from the club one with the member's token;
6) the new account refuses the upload — nothing changes anywhere;
7) the old copy cannot be deleted — the QSO is moved anyway, the old copy waits as a deletion marker: a full sync does not
   bring it back, the next upload deletes it.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
os.environ["LOG4WAVE_LANG"] = "pl"   # the checks match Polish texts
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")   # never the real data directory
T = tempfile.mkdtemp(prefix="logger-test-move.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


def clear_test_tokens(url):
    """All secret-store entries with the test address (including keys with an operator)."""
    if not url.startswith("http://127.0.0.1:"):
        return
    r = subprocess.run(["secret-tool", "search", "--all", "service", "pl.sq8bwm.log4wave"], capture_output=True, text=True)
    for line in (r.stdout + r.stderr).splitlines():
        if line.startswith("attribute.username = ") and line.endswith("@" + url):
            subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", line.split(" = ", 1)[1]], capture_output=True)


s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
BWM, BWA, CLM, CLA = ("wl2_" + ch * 40 for ch in "abcd")
FULL = "qso:read,qso:write,qso:delete,station:read,station:write,logbook:read,logbook:write"


def st(i, uid, name, call, grid):
    return {"id": i, "user_id": uid, "uuid": f"s{i}", "name": name, "callsign": call, "gridsquare": grid, "city": "", "dxcc": 269,
            "cq": 15, "itu": 28, "pota": "", "wwff": "", "sota": "", "sig": "", "sig_info": "", "power": 100, "active": 1}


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


def mv(uu, loc, *x):
    r = run("--move-qsos", ",".join(uu), "--location", str(loc), *x)
    return json.loads(r.stdout) if r.stdout.strip() else {"error": r.stderr.strip()[-300:]}


def add_qso(c, u, call, hh, st_call, grid, op, state_="local"):
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES (?, ?, ?, ?, '20m', 'SSB', 'USB', 14.2, '59', '59', ?, ?, ?, ?, 'manual', 'x', 'x')""",
              (u, f"2026-12-04T{hh}:00:00.000Z", f"2026-12-04T{hh}:00:00.000Z", call, st_call, grid, op, state_))
    c.commit()


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port),
                        "--token", f"{BWM}=SQ8BWM:20:{FULL}", "--token", f"{BWA}=SQ8BWA:30:{FULL}",
                        "--token", f"{CLM}=SN0LPU:77:{FULL},club_level=9,member=SQ8BWM",
                        "--token", f"{CLA}=SN0LPU:77:{FULL},club_level=3,member=SQ8BWA"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {"stations": [st(21, 20, "Dom", "SQ8BWM", "KO11AA"), st(31, 30, "Dom", "SQ8BWA", "KO11AA"),
                                       st(6, 77, "SN0LPU — Dom", "SN0LPU", "KO11BB")]})
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    c = sqlite3.connect(DB)
    q = lambda sql, *a: c.execute(sql, a).fetchall()
    ok(run("--add-account", URL, stdin=BWM + "\n").returncode == 0, "personal account SQ8BWM (1)")
    ok(run("--add-account", URL, stdin=BWA + "\n").returncode == 0, "personal account SQ8BWA (2)")
    ok(run("--add-account", URL, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM", "--club", stdin=CLM + "\n").returncode == 0, "SN0LPU officer SQ8BWM (3)")
    ok(run("--add-account", URL, "--name", "SN0LPU op SQ8BWA", "--operator", "SQ8BWA", stdin=CLA + "\n").returncode == 0, "SN0LPU member SQ8BWA (4)")
    for a in (3, 4):
        run("--account-stations", str(a), "--set", "6")
    for a in (1, 2, 3, 4):
        rep, err = sync(a)
        ok(rep is not None, f"first sync of account {a}{'' if rep else ': ' + err[-300:]}")
    loc = {r[0]: r[1] for r in q("SELECT callsign, id FROM location")}
    ok(set(loc) == {"SQ8BWM", "SQ8BWA", "SN0LPU"}, f"one location per callsign: {loc}")
    sid = lambda call: next(x["station_id"] for x in state()["qsos"] if x["call"] == call)
    row = lambda u: q("SELECT station_callsign, operator, wavelog_id, wavelog_account_id, wavelog_station_id, sync_state FROM qso WHERE uuid=?", u)[0]

    print("personal → personal (sent):")
    add_qso(c, "a1", "TE5TA1", "10", "SQ8BWM", "KO11AA", "SQ8BWM")
    sync(1, "--push")
    old = row("a1")[2]
    ok(old and sid("TE5TA1") == 21, f"in Wavelog on SQ8BWM's station: #{old}")
    before = json.dumps(state()["qsos"], sort_keys=True)
    d = mv(["a1"], loc["SQ8BWA"], "--operator", "SQ8BWM", "--dry-run")
    ok(d.get("wavelog") and "wysłana na „SQ8BWA”, potem usunięta z „SQ8BWM”" in d["wavelog"][0] and d["done"] == 0,
       f"dry run: the plan names both accounts — {d.get('wavelog') or d}")
    ok(json.dumps(state()["qsos"], sort_keys=True) == before and row("a1")[0] == "SQ8BWM", "a dry run changes nothing")
    d = mv(["a1"], loc["SQ8BWA"], "--operator", "SQ8BWM")
    S = state()
    on = [(x["station_id"], x["operator"]) for x in S["qsos"] if x["call"] == "TE5TA1"]
    ok(d.get("done") == 1 and on == [(31, "SQ8BWA")], f"for real: only on SQ8BWA's station, operator = owner despite --operator: {on} {d}")
    r = row("a1")
    ok(r[0] == "SQ8BWA" and r[1] == "SQ8BWA" and r[3] == 2 and r[4] == 31 and r[5] == "synced" and r[2] != old, f"locally linked to the new copy: {r}")
    for a in (1, 2):
        rep, err = sync(a)
        ok(rep and rep["conflicts"]["n"] == 0 and rep["inserted"]["n"] == 0 and rep["remote_deleted"]["n"] == 0 and rep["posted"]["n"] == 0,
           f"full sync of account {a}: nothing to fix {rep and (rep['conflicts']['n'], rep['inserted']['n'], rep['remote_deleted']['n'], rep['posted']['n'])}")

    print("unsent:")
    add_qso(c, "b1", "TE5TB1", "11", "SQ8BWM", "KO11AA", "SQ8BWM", "off")
    d = mv(["b1"], loc["SQ8BWA"])
    ok(d.get("local") and d["done"] == 1 and row("b1")[:2] == ("SQ8BWA", "SQ8BWA") and row("b1")[5] == "off",
       f"locally only, own decision \"don't send\" kept: {row('b1')}")
    add_qso(c, "b2", "TE5TB2", "12", "SQ8BWM", "KO11AA", "SQ8BWM")
    mv(["b2"], loc["SQ8BWA"])
    sync(1, "--push"); sync(2, "--push")
    ok(row("b2")[3:5] == (2, 31) and sid("TE5TB2") == 31, f"upload with SQ8BWA's token to their station: {row('b2')}")

    print("left untouched:")
    add_qso(c, "c1", "TE5TC1", "13", "SQ8BWM", "KO11AA", "SQ8BWM")
    sync(1, "--push")
    post("/__test/edit", {"id": row("c1")[2], "lotw_qsl_sent": "Y"})
    d = mv(["c1"], loc["SQ8BWA"], "--dry-run")
    ok(d.get("blocked") and "LoTW" in d["blocked"][0][2], f"LoTW sent: {d.get('blocked')}")
    r = run("--add-location", json.dumps({"callsign": "SQ8BWA", "name": "Las", "grid": "KO11AD"}))
    las = int(r.stdout.strip()) if r.returncode == 0 else None
    d = mv(["a1"], las, "--dry-run")
    ok(d.get("blocked") and "nie ma stacji" in d["blocked"][0][2], f"to a location without a Wavelog station: {d.get('blocked')}")
    d = mv(["a1"], loc["SQ8BWA"], "--dry-run")
    ok(d.get("same") and not d["wavelog"] and not d["local"], "already there — \"same\"")

    print("club station, only the operator:")
    add_qso(c, "d1", "TE5TD1", "14", "SN0LPU", "KO11BB", "SQ8BWM")
    sync(3, "--push")
    old = row("d1")[2]
    ok(old and row("d1")[3] == 3, f"sent with the officer's token: {row('d1')}")
    d = mv(["d1"], loc["SN0LPU"], "--operator", "SQ8BWA", "--dry-run")
    ok(d.get("wavelog") and "usunięta w Wavelogu i wysłana ponownie" in d["wavelog"][0], f"plan: delete and send again — {d.get('wavelog') or d}")
    d = mv(["d1"], loc["SN0LPU"], "--operator", "SQ8BWA")
    ok(d.get("done") == 1 and not [x for x in state()["qsos"] if x["id"] == old] and row("d1")[1:] == ("SQ8BWA", None, None, None, "send"),
       f"deleted there, here \"to send\" with operator SQ8BWA: {row('d1')}")
    rep3, _ = sync(3, "--push")
    rep4, _ = sync(4, "--push")
    on = [(x["station_id"], x["operator"]) for x in state()["qsos"] if x["call"] == "TE5TD1"]
    ok(on == [(6, "SQ8BWA")] and row("d1")[3] == 4, f"sent again with the member's token SQ8BWA: {on}, account {row('d1')[3]}")

    print("club → personal:")
    d = mv(["d1"], loc["SQ8BWA"])
    on = [(x["station_id"], x["operator"]) for x in state()["qsos"] if x["call"] == "TE5TD1"]
    ok(d.get("done") == 1 and on == [(31, "SQ8BWA")] and row("d1")[:2] == ("SQ8BWA", "SQ8BWA"), f"on SQ8BWA's station only (deleted by the member's token): {on}")

    print("the new account refuses:")
    add_qso(c, "g1", "TE5TG1", "15", "SQ8BWM", "KO11AA", "SQ8BWM")
    sync(1, "--push")
    before_row, before = row("g1"), json.dumps(state()["qsos"], sort_keys=True)
    post("/__test/fail", {"method": "POST", "on": True})
    d = mv(["g1"], loc["SQ8BWA"])
    post("/__test/fail", {"method": "POST", "on": False})
    ok(d.get("done") == 0 and d.get("blocked") and "odrzucona przez „SQ8BWA”" in d["blocked"][0][2], f"untouched with the reason: {d.get('blocked')}")
    ok(row("g1") == before_row and json.dumps(state()["qsos"], sort_keys=True) == before, "nothing changed here or in Wavelog")

    print("the old copy cannot be deleted:")
    old = row("g1")[2]
    post("/__test/fail", {"method": "DELETE", "on": True})
    d = mv(["g1"], loc["SQ8BWA"])
    tomb = q("SELECT wavelog_id, wavelog_account_id, sync_state, deleted_at IS NOT NULL, station_callsign FROM qso WHERE source='move'")
    ok(d.get("done") == 1 and d.get("notes") and f"#{old}" in d["notes"][0] and row("g1")[3:5] == (2, 31),
       f"moved anyway, with a note: {d.get('notes')}")
    ok(tomb == [(old, 1, "queued", 1, "SQ8BWM")], f"the old copy waits as a deletion marker of account 1: {tomb}")
    rep, err = sync(1)
    ok(rep and rep["inserted"]["n"] == 0 and len([x for x in state()["qsos"] if x["call"] == "TE5TG1"]) == 2,
       f"full sync while deletion still fails: the old copy is not brought back ({rep and rep['inserted']['n']})")
    post("/__test/fail", {"method": "DELETE", "on": False})
    sync(1, "--push")
    on = [x["station_id"] for x in state()["qsos"] if x["call"] == "TE5TG1"]
    tomb = q("SELECT sync_state FROM qso WHERE source='move'")
    ok(on == [31] and tomb == [("synced",)], f"next upload deletes the old copy: stations {on}, marker {tomb}")
    for a in (1, 2):
        rep, err = sync(a)
        ok(rep and rep["conflicts"]["n"] == 0 and rep["inserted"]["n"] == 0 and rep["remote_deleted"]["n"] == 0,
           f"full sync of account {a}: nothing to fix")
    n = q("SELECT count(*) FROM qso WHERE deleted_at IS NULL")[0][0]
    ok(n == 6, f"QSOs in the log: {n} (a1, b1, b2, c1, d1, g1) — no duplicates")
finally:
    srv.terminate()
    clear_test_tokens(URL)
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
