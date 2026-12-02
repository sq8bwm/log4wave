#!/usr/bin/env python3
"""Test of the program rename (logger → Log4Wave): moving the data on first start.

1) Data directory: in a temporary XDG_DATA_HOME (real data untouched) the old "pl.sq8bwm.logger" directory with a database,
   a backup, window settings and logger.log → the program without --db moves it to "pl.sq8bwm.log4wave", a symlink stays
   in the old place, logger.log → log4wave.log; a second start touches nothing; when the new directory already exists the
   old one stays.
2) Names inside the data directory that used to be Polish: kopie/ → backups/ (and the backup kinds in the file names:
   log-dzienna-… → log-daily-…, log-reczna-… → log-manual-…, log-przed-schematem-N-… → log-before-schema-N-…),
   zdjecia/ → photos/, kafelki/ → tiles/, okno.json → window.json, katalog-<prog>.json → catalog-<prog>.json — at the
   first start (together with the directory move), once; a new name that already exists is never overwritten, a foreign
   file in kopie/ stays, nothing is deleted. The program then uses the new names (backup list, tile cache).
3) Secret store: an account token under the old service name ("pl.sq8bwm.logger") → on first read (sync against the
   Wavelog mock) moved to "pl.sq8bwm.log4wave", the old entry removed.
"""
import os, socket, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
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
subprocess.run([LOGGER, "--stats", "--db", os.path.join(old, "log.sqlite")], capture_output=True, check=True)   # a database as in real use
for d in ("kopie", "localstorage", "zdjecia", "kafelki/5/17"):   # after it: that run already renames old names in its directory
    os.makedirs(os.path.join(old, d))
open(os.path.join(old, "logger.log"), "w").write("old log\n")
open(os.path.join(old, "localstorage", "settings"), "w").write("theme, CAT, map\n")
BK = {"log-dzienna-20261121-183000Z.sqlite.gz": "log-daily-20261121-183000Z.sqlite.gz",
      "log-reczna-20261120-100000Z.sqlite.gz": "log-manual-20261120-100000Z.sqlite.gz",
      "log-przed-schematem-12-20261119-090000Z.sqlite.gz": "log-before-schema-12-20261119-090000Z.sqlite.gz"}
for n in BK:
    open(os.path.join(old, "kopie", n), "w").write("backup " + n + "\n")
PNG = b"\x89PNG\r\n\x1a\n" + b"\0" * 32
open(os.path.join(old, "kafelki", "5", "17", "10.png"), "wb").write(PNG)
open(os.path.join(old, "zdjecia", "abc.jpg"), "w").write("photo\n")
open(os.path.join(old, "okno.json"), "w").write('{"x":1,"y":2,"w":1500,"h":900,"max":false}')
open(os.path.join(old, "katalog-pota.json"), "w").write('{"n":1}')
open(os.path.join(old, "katalog-pota.json.nowy"), "w").write("partial")   # leftover of an interrupted write — left alone
r = subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env=env)
ok(r.returncode == 0 and os.path.isdir(new) and not os.path.islink(new), f"first start: new directory {NEW} ({r.stderr.strip()[:120]})")
ok(os.path.islink(old) and os.path.realpath(old) == os.path.realpath(new), "a symlink to the new one in the old place")
ok(all(os.path.exists(os.path.join(new, p)) for p in ("log.sqlite", "localstorage/settings")), "database and window settings moved")
ok(sorted(os.listdir(os.path.join(new, "backups"))) == sorted(BK.values()) and not os.path.exists(os.path.join(new, "kopie"))
   and all(open(os.path.join(new, "backups", v)).read() == "backup " + k + "\n" for k, v in BK.items()),
   f"kopie/ → backups/, kinds renamed, contents kept: {sorted(os.listdir(os.path.join(new, 'backups')))}")
ok(open(os.path.join(new, "tiles", "5", "17", "10.png"), "rb").read() == PNG and open(os.path.join(new, "photos", "abc.jpg")).read() == "photo\n"
   and not os.path.exists(os.path.join(new, "kafelki")) and not os.path.exists(os.path.join(new, "zdjecia")), "kafelki/ → tiles/, zdjecia/ → photos/")
ok(open(os.path.join(new, "window.json")).read().startswith('{"x":1') and not os.path.exists(os.path.join(new, "okno.json")), "okno.json → window.json")
ok(open(os.path.join(new, "catalog-pota.json")).read() == '{"n":1}' and not os.path.exists(os.path.join(new, "katalog-pota.json"))
   and os.path.exists(os.path.join(new, "katalog-pota.json.nowy")), "katalog-pota.json → catalog-pota.json (leftover temp file untouched)")
ok("old names renamed" in r.stderr and "kopie" in r.stderr and "okno.json → window.json" in r.stderr, f"one line in the log: {r.stderr.strip()[-200:]}")
ok(open(os.path.join(new, "log4wave.log")).read().startswith("old log") and not os.path.exists(os.path.join(new, "logger.log")),
   "logger.log → log4wave.log")
ok(r.returncode == 0 and "QSOs:" in r.stdout, f"the program works on the moved database: {r.stdout.strip()[:80]}")
before = sorted(os.listdir(new))
r2 = subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env=env)
ok(r2.returncode == 0 and sorted(os.listdir(new)) == before and os.path.islink(old) and "moved" not in r2.stderr and "renamed" not in r2.stderr
   and sorted(os.listdir(os.path.join(new, "backups"))) == sorted(BK.values()), f"second start — no changes ({r2.stderr.strip()[:120]})")
r3 = subprocess.run([LOGGER, "--backups"], capture_output=True, text=True, env=env)
ok(r3.returncode == 0 and os.path.join(new, "backups") in r3.stdout and all(v in r3.stdout for v in BK.values()), "backup list: the new directory and names")
r3 = subprocess.run([LOGGER, "--tile", "5/17/10"], capture_output=True, text=True, env={**env, "LOG4WAVE_TILE_URL": "http://127.0.0.1:9/{z}/{x}/{y}.png"})
ok(r3.returncode == 0 and r3.stdout.startswith("ok"), f"tile from the renamed cache, no network ({(r3.stdout + r3.stderr).strip()[:80]})")
# both directories at once (e.g. the new version was already started on an empty database) — nothing is overwritten
Y = tempfile.mkdtemp(prefix="logger-test-migration-both.")
os.makedirs(os.path.join(Y, OLD)); os.makedirs(os.path.join(Y, NEW))
open(os.path.join(Y, OLD, "x"), "w").write("old\n")
subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env={**os.environ, "XDG_DATA_HOME": Y})
ok(os.path.isdir(os.path.join(Y, OLD)) and not os.path.islink(os.path.join(Y, OLD)) and os.path.exists(os.path.join(Y, OLD, "x")),
   "when the new directory already exists — the old one stays untouched")

print("names in a data directory where some new ones already exist (--db):")
Z = tempfile.mkdtemp(prefix="logger-test-names.")
w = lambda p, t: (os.makedirs(os.path.dirname(os.path.join(Z, p)), exist_ok=True), open(os.path.join(Z, p), "w").write(t))
w("kopie/notes.txt", "mine")                                           # a foreign file: kopie/ is not renamed as a whole
w("kopie/log-dzienna-20261121-183000Z.sqlite.gz", "old daily")         # name taken in backups/ — stays
w("kopie/log-reczna-20261120-100000Z.sqlite.gz", "old manual")         # moves (with the new kind name)
w("backups/log-daily-20261121-183000Z.sqlite.gz", "new daily")
w("kafelki/1/0/0.png", "old tile"); w("tiles/1/0/0.png", "new tile")   # both — the old one stays untouched
w("okno.json", "old window"); w("window.json", "new window")
w("katalog-wwff.json", "old wwff")                                     # only the old one — renamed
r = subprocess.run([LOGGER, "--stats", "--db", os.path.join(Z, "log.sqlite")], capture_output=True, text=True)
rd = lambda p: open(os.path.join(Z, p)).read()
ok(r.returncode == 0 and sorted(os.listdir(os.path.join(Z, "kopie"))) == ["log-dzienna-20261121-183000Z.sqlite.gz", "notes.txt"]
   and rd("kopie/notes.txt") == "mine" and rd("kopie/log-dzienna-20261121-183000Z.sqlite.gz") == "old daily",
   f"kopie/: the foreign file and the backup whose new name is taken stay ({r.stderr.strip()[-160:]})")
ok(rd("backups/log-daily-20261121-183000Z.sqlite.gz") == "new daily" and rd("backups/log-manual-20261120-100000Z.sqlite.gz") == "old manual",
   "backups/: nothing overwritten, the free one moved in")
ok(rd("kafelki/1/0/0.png") == "old tile" and rd("tiles/1/0/0.png") == "new tile" and rd("okno.json") == "old window" and rd("window.json") == "new window",
   "kafelki/ and okno.json next to existing new ones — both sides untouched")
ok(rd("catalog-wwff.json") == "old wwff" and not os.path.exists(os.path.join(Z, "katalog-wwff.json")), "katalog-wwff.json → catalog-wwff.json")
tree = lambda: sorted((d, tuple(sorted(x for x in f if not x.startswith(("log.sqlite", "log4wave"))))) for d, _, f in os.walk(Z))
snap = tree()
subprocess.run([LOGGER, "--stats", "--db", os.path.join(Z, "log.sqlite")], capture_output=True, text=True)
ok(tree() == snap, "second start — no changes")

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
print(f"directories: {X} {Y} {Z} {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
