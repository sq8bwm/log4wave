#!/usr/bin/env python3
"""Test kafelków mapy (tiles.rs, 25.11) bez OpenStreetMap: lokalny serwer HTTP zamiast tile.openstreetmap.org
(LOGGER_TILE_URL), baza i pamięć kafelków w nowym katalogu.

Sprawdza: pobranie i zapis w pamięci, drugi raz bez sieci (z pamięci), stary kafelek odświeżany, bez serwera — stara
kopia zamiast błędu, bez serwera i bez kopii — błąd, zły numer kafelka — błąd bez zapytania, User-Agent programu.
"""
import os, socket, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
T = tempfile.mkdtemp(prefix="logger-test-kafelki.")
DB = os.path.join(T, "log.sqlite")
PNG = bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010806000000"
                    "1f15c4890000000d49444154789c6360000000020001e221bc330000000049454e44ae426082")
hits, agents = [], []
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        hits.append(self.path); agents.append(self.headers.get("User-Agent", ""))
        self.send_response(200); self.send_header("Content-Type", "image/png"); self.send_header("Content-Length", str(len(PNG)))
        self.end_headers(); self.wfile.write(PNG)


s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
srv = ThreadingHTTPServer(("127.0.0.1", port), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
ENV = {**os.environ, "LOGGER_TILE_URL": f"http://127.0.0.1:{port}/{{z}}/{{x}}/{{y}}.png"}


def tile(t, env=ENV):
    return subprocess.run([LOGGER, "--tile", t, "--db", DB], capture_output=True, text=True, env=env, timeout=60)


r = tile("5/17/10")
path = os.path.join(T, "kafelki", "5", "17", "10.png")
ok(r.returncode == 0 and r.stdout.startswith("ok ") and hits == ["/5/17/10.png"], f"pobrany: {r.stdout.strip()} {hits}")
ok(os.path.exists(path) and open(path, "rb").read() == PNG, "zapisany w pamięci kafelki/5/17/10.png")
ok(agents and agents[0].startswith("Log4Wave/") and "SQ8" not in agents[0], f"User-Agent programu, bez danych użytkownika: {agents[0] if agents else ''}")
r = tile("5/17/10")
ok(r.returncode == 0 and len(hits) == 1, "drugi raz — z pamięci, bez zapytania")
old = time.time() - 20 * 24 * 3600
os.utime(path, (old, old))
r = tile("5/17/10")
ok(r.returncode == 0 and len(hits) == 2, "starszy niż 14 dni — odświeżony")
srv.shutdown(); srv.server_close()
os.utime(path, (old, old))
r = tile("5/17/10")
ok(r.returncode == 0 and r.stdout.startswith("ok "), f"bez serwera — stara kopia ({r.stdout.strip() or r.stderr.strip()})")
r = tile("5/18/10")
ok(r.returncode != 0 and "kafelek 5/18/10" in r.stderr, f"bez serwera i bez kopii — błąd ({r.stderr.strip()[:80]})")
r = tile("3/8/1")
ok(r.returncode != 0 and "zły kafelek" in r.stderr, "zły numer (x ≥ 2^z) — błąd bez zapytania")
print(f"katalog {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
