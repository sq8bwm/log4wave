#!/usr/bin/env python3
"""Test zmiany nazwy programu (26.11: logger → Log4Wave) — przeniesienie danych przy pierwszym starcie.

1) Katalog danych: w tymczasowym XDG_DATA_HOME (prawdziwe dane nietknięte) stary katalog „pl.sq8bwm.logger” z bazą,
   kopią, ustawieniami okna i logger.log → program bez --db przenosi go do „pl.sq8bwm.log4wave”, w starym miejscu zostaje
   dowiązanie, logger.log → log4wave.log; drugi start niczego nie rusza; gdy nowy katalog już jest — stary zostaje.
2) Sejf haseł: token konta pod starą nazwą usługi („pl.sq8bwm.logger”) → przy pierwszym odczycie (synchronizacja na atrapie
   Waveloga) przeniesiony pod „pl.sq8bwm.log4wave”, stary wpis usunięty.
"""
import os, socket, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
OLD, NEW = "pl.sq8bwm.logger", "pl.sq8bwm.log4wave"
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


print("katalog danych:")
X = tempfile.mkdtemp(prefix="logger-test-przeniesienie.")
env = {**os.environ, "XDG_DATA_HOME": X}
old, new = os.path.join(X, OLD), os.path.join(X, NEW)
os.makedirs(os.path.join(old, "kopie")); os.makedirs(os.path.join(old, "localstorage"))
subprocess.run([LOGGER, "--stats", "--db", os.path.join(old, "log.sqlite")], capture_output=True, check=True)   # baza jak u Marka
open(os.path.join(old, "logger.log"), "w").write("stary dziennik\n")
open(os.path.join(old, "localstorage", "ustawienia"), "w").write("skórka, CAT, mapa\n")
open(os.path.join(old, "kopie", "log-dzienna-x.sqlite.gz"), "w").write("kopia\n")
r = subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env=env)
ok(r.returncode == 0 and os.path.isdir(new) and not os.path.islink(new), f"pierwszy start: nowy katalog {NEW} ({r.stderr.strip()[:120]})")
ok(os.path.islink(old) and os.path.realpath(old) == os.path.realpath(new), "w starym miejscu dowiązanie do nowego")
ok(all(os.path.exists(os.path.join(new, p)) for p in ("log.sqlite", "kopie/log-dzienna-x.sqlite.gz", "localstorage/ustawienia")),
   "baza, kopie i ustawienia okna przeniesione")
ok(open(os.path.join(new, "log4wave.log")).read().startswith("stary dziennik") and not os.path.exists(os.path.join(new, "logger.log")),
   "logger.log → log4wave.log")
ok(r.stdout.strip() != "" and "łączności" in r.stdout or r.returncode == 0, f"program działa na przeniesionej bazie: {r.stdout.strip()[:80]}")
before = sorted(os.listdir(new))
r2 = subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env=env)
ok(r2.returncode == 0 and sorted(os.listdir(new)) == before and os.path.islink(old) and "przeniesiony" not in r2.stderr, "drugi start — bez zmian")
# oba katalogi naraz (np. ktoś już uruchomił nową wersję na pustej bazie) — nic nie nadpisujemy
Y = tempfile.mkdtemp(prefix="logger-test-przeniesienie-oba.")
os.makedirs(os.path.join(Y, OLD)); os.makedirs(os.path.join(Y, NEW))
open(os.path.join(Y, OLD, "x"), "w").write("stare\n")
subprocess.run([LOGGER, "--stats"], capture_output=True, text=True, env={**os.environ, "XDG_DATA_HOME": Y})
ok(os.path.isdir(os.path.join(Y, OLD)) and not os.path.islink(os.path.join(Y, OLD)) and os.path.exists(os.path.join(Y, OLD, "x")),
   "gdy nowy katalog już jest — stary zostaje nietknięty")

print("sejf haseł:")
T = tempfile.mkdtemp(prefix="logger-test-przeniesienie-sejf.")
DB = os.path.join(T, "log.sqlite")
s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
TOK = "wl2_" + "9" * 40
srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port), "--token", f"{TOK}=SQ8ZZZ:77"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
user = f"wavelog:77@{URL}"
lookup = lambda svc: subprocess.run(["secret-tool", "lookup", "service", svc, "username", user], capture_output=True, text=True).stdout.strip()
try:
    time.sleep(0.8)
    import json, urllib.request
    urllib.request.urlopen(urllib.request.Request(URL + "/__test/seed", json.dumps({"stations": [{"id": 1, "user_id": 77, "uuid": "s1", "name": "Dom",
        "callsign": "SQ8ZZZ", "gridsquare": "KO11BB", "city": "", "dxcc": 269, "cq": 15, "itu": 28, "active": 1}]}).encode(), {"Content-Type": "application/json"}))
    r = subprocess.run([LOGGER, "--add-account", URL, "--db", DB], input=TOK + "\n", capture_output=True, text=True)
    ok(r.returncode == 0 and lookup(NEW) == TOK, "konto dodane — token pod nową nazwą usługi")
    # jak u Marka przed zmianą nazwy: token tylko pod starą nazwą
    subprocess.run(["secret-tool", "store", "--label", "test przeniesienia", "service", OLD, "username", user], input=TOK, text=True, check=True)
    subprocess.run(["secret-tool", "clear", "service", NEW, "username", user], check=True)
    ok(lookup(OLD) == TOK and lookup(NEW) == "", "przygotowanie: token tylko pod starą nazwą")
    r = subprocess.run([LOGGER, "--sync", "--account", "1", "--json", "--dry-run", "--db", DB], capture_output=True, text=True)
    ok(r.returncode == 0 and lookup(NEW) == TOK and lookup(OLD) == "", f"synchronizacja: token przeniesiony, stary usunięty ({r.stderr.strip()[-120:]})")
finally:
    srv.terminate()
    for svc in (OLD, NEW):
        subprocess.run(["secret-tool", "clear", "service", svc, "username", user], capture_output=True)
print(f"katalogi: {X} {Y} {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
