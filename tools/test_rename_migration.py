#!/usr/bin/env python3
"""Test of the program rename (logger → Log4Wave): moving the data on first start.

1) Data directory: in a temporary XDG_DATA_HOME (real data untouched) the old "pl.sq8bwm.logger" directory with a database,
   a backup, window settings and logger.log → the program without --db moves it to "pl.sq8bwm.log4wave", a symlink stays
   in the old place, logger.log → log4wave.log; a second start touches nothing; when the new directory already exists the
   old one stays.
2) Secret store: an account token under the old service name ("pl.sq8bwm.logger") → on first read (sync against the
   Wavelog mock) moved to "pl.sq8bwm.log4wave", the old entry removed.
"""
import os, socket, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
OLD, NEW = "pl.sq8bwm.logger", "pl.sq8bwm.log4wave"
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


print("data directory:")
X = tempfile.mkdtemp(prefix="logger-test-migration.")
env = {**os.environ, "XDG_DATA_HOME": X}
old, new = os.path.join(X, OLD), os.path.join(X, NEW)
os.makedirs(os.path.join(old, "kopie")); os.makedirs(os.path.join(old, "localstorage"))
subprocess.run([LOGGER, "--stats", "--db", os.path.join(old, "log.sqlite")], capture_output=True, check=True)   # a database as in real use
open(os.path.join(old, "logger.log"), "w").write("old log\n")
open(os.path.join(old, "localstorage", "settings"), "w").write("theme, CAT, map\n")
open(os.path.join(old, "kopie", "log-dzienna-x.sqlite.gz"), "w").write("backup\n")
r = subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env=env)
ok(r.returncode == 0 and os.path.isdir(new) and not os.path.islink(new), f"first start: new directory {NEW} ({r.stderr.strip()[:120]})")
ok(os.path.islink(old) and os.path.realpath(old) == os.path.realpath(new), "a symlink to the new one in the old place")
ok(all(os.path.exists(os.path.join(new, p)) for p in ("log.sqlite", "kopie/log-dzienna-x.sqlite.gz", "localstorage/settings")),
   "database, backups and window settings moved")
ok(open(os.path.join(new, "log4wave.log")).read().startswith("old log") and not os.path.exists(os.path.join(new, "logger.log")),
   "logger.log → log4wave.log")
ok(r.stdout.strip() != "" and "łączności" in r.stdout or r.returncode == 0, f"the program works on the moved database: {r.stdout.strip()[:80]}")
before = sorted(os.listdir(new))
r2 = subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env=env)
ok(r2.returncode == 0 and sorted(os.listdir(new)) == before and os.path.islink(old) and "przeniesiony" not in r2.stderr, "second start — no changes")
# both directories at once (e.g. the new version was already started on an empty database) — nothing is overwritten
Y = tempfile.mkdtemp(prefix="logger-test-migration-both.")
os.makedirs(os.path.join(Y, OLD)); os.makedirs(os.path.join(Y, NEW))
open(os.path.join(Y, OLD, "x"), "w").write("old\n")
subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env={**os.environ, "XDG_DATA_HOME": Y})
ok(os.path.isdir(os.path.join(Y, OLD)) and not os.path.islink(os.path.join(Y, OLD)) and os.path.exists(os.path.join(Y, OLD, "x")),
   "when the new directory already exists — the old one stays untouched")

print("secret store:")
T = tempfile.mkdtemp(prefix="logger-test-migration-secrets.")
DB = os.path.join(T, "log.sqlite")
s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
TOK = "wl2_" + "9" * 40
srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port), "--token", f"{TOK}=SQ8ZZZ:77"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
user = f"wavelog:77@{URL}"
lookup = lambda svc: subprocess.run(["secret-tool", "lookup", "service", svc, "username", user], capture_output=True, text=True).stdout.strip()
try:
    time.sleep(0.8)
    import json, urllib.request
    urllib.request.urlopen(urllib.request.Request(URL + "/__test/seed", json.dumps({"stations": [{"id": 1, "user_id": 77, "uuid": "s1", "name": "Dom",
        "callsign": "SQ8ZZZ", "gridsquare": "KO11BB", "city": "", "dxcc": 269, "cq": 15, "itu": 28, "active": 1}]}).encode(), {"Content-Type": "application/json"}))
    r = subprocess.run([LOGGER, "--add-account", URL, "--db", DB], input=TOK + "\n", capture_output=True, text=True)
    ok(r.returncode == 0 and lookup(NEW) == TOK, "account added — token under the new service name")
    # as before the rename: the token only under the old name
    subprocess.run(["secret-tool", "store", "--label", "migration test", "service", OLD, "username", user], input=TOK, text=True, check=True)
    subprocess.run(["secret-tool", "clear", "service", NEW, "username", user], check=True)
    ok(lookup(OLD) == TOK and lookup(NEW) == "", "setup: token only under the old name")
    r = subprocess.run([LOGGER, "--sync", "--account", "1", "--json", "--dry-run", "--db", DB], capture_output=True, text=True)
    ok(r.returncode == 0 and lookup(NEW) == TOK and lookup(OLD) == "", f"sync: token moved, old one removed ({r.stderr.strip()[-120:]})")
finally:
    srv.terminate()
    for svc in (OLD, NEW):
        subprocess.run(["secret-tool", "clear", "service", svc, "username", user], capture_output=True)
print(f"directories: {X} {Y} {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
