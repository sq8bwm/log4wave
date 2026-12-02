#!/usr/bin/env python3
"""Test of the other station's data (logger --lookup) against the Wavelog mock and an empty database in a new directory.

Checks: an account without the lookup:read scope → a readable error; with the scope → callbook data (name, QTH,
locator, photo), DXCC and zones; the default HamQTH image filtered out; an unknown callsign → no callbook, no error;
result cache: a second query does not go to the server; an unknown callsign is cached shorter (1 day), so after
"ageing" the entry by 2 days — from the network again, while a known one (10 days) — still from the cache.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-lookup.")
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
WITHOUT, WITH = "wl2_" + "1" * 40, "wl2_" + "2" * 40


def run(*a, stdin=None):
    return subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)


def lookup(call, *extra):
    r = run("--lookup", call, *extra)
    try:
        return json.loads(r.stdout), r.stderr
    except ValueError:
        return None, r.stderr + r.stdout


def lookups():
    return json.loads(urllib.request.urlopen(URL + "/__test/lookups").read())["lookups"]


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port),
                        "--token", f"{WITHOUT}=SQ8ABC:40", "--token", f"{WITH}=SQ8ABD:41:qso:read,station:read,lookup:read"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    run("--add-account", URL, stdin=WITHOUT + "\n")
    d, err = lookup("SP9JMP")
    ok(d is None and "lookup:read" in err, f"account without the scope: {err.strip()[:110]}")
    run("--add-account", URL, stdin=WITH + "\n")
    d, err = lookup("sp9jmp", "--cache-days", "10")
    cb = (d or {}).get("callbook") or {}
    ok(cb.get("name") == "Janek" and cb.get("qth") == "Kraków" and cb.get("grid") == "KN09XX" and cb.get("source") == "HamQTH",
       f"callbook: {cb.get('name')}, {cb.get('qth')}, {cb.get('grid')}, {cb.get('source')}")
    ok(cb.get("photo") == "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg", f"photo: {cb.get('photo')}")
    ok(d and d["dxcc"] == "Poland" and d["cqz"] == 15 and d["ituz"] == 28 and d["lotw_days"] == 5 and d["account"] == "SQ8ABD" and not d["cached"],
       f"DXCC and zones, LoTW, account with the scope: {d and (d['dxcc'], d['cqz'], d['ituz'], d['lotw_days'], d['account'])}")
    d2, _ = lookup("SP9JMP", "--cache-days", "10")
    ok(d2 and d2["cached"] and d2["callbook"]["name"] == "Janek" and lookups() == ["SP9JMP"], f"second query from the cache (to the server: {lookups()})")
    d, _ = lookup("SQ5RJA", "--cache-days", "10")
    ok(d and d["callbook"]["name"] == "Rysiek" and d["callbook"]["photo"] is None, "default HamQTH image filtered out")
    d, err = lookup("TE5TNX", "--cache-days", "10")
    ok(d and d["callbook"] is None and "Not found" in (d.get("callbook_error") or "") and d["dxcc"] == "Poland", f"unknown callsign: no callbook, DXCC present ({d and d.get('callbook_error')})")
    lookup("TE5TNX", "--cache-days", "10")
    ok(lookups().count("TE5TNX") == 1, "unknown — also from the cache (within a day)")
    c = sqlite3.connect(DB)
    c.execute("UPDATE lookup_cache SET fetched_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 days')")
    c.commit()
    lookup("TE5TNX", "--cache-days", "10"); lookup("SP9JMP", "--cache-days", "10")
    ok(lookups().count("TE5TNX") == 2 and lookups().count("SP9JMP") == 1, f"after 2 days: unknown from the network again, known from the cache ({lookups()})")
    lookup("SP9JMP", "--cache-days", "0")
    ok(lookups().count("SP9JMP") == 2, "cache 0 days → always from the network")
finally:
    srv.terminate()
    for uid in (40, 41):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
