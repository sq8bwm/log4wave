#!/usr/bin/env python3
"""Map tile test (tiles.rs) without OpenStreetMap: a local HTTP server instead of tile.openstreetmap.org
(LOG4WAVE_TILE_URL), database and tile cache in a new directory.

Checks: download and store in the cache, second time without network (from the cache), an old tile is refreshed, no
server — the old copy instead of an error, no server and no copy — an error, a bad tile number — an error without a
request, the program's User-Agent.
"""
import os, socket, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-tiles.")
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
ENV = {**os.environ, "LOG4WAVE_TILE_URL": f"http://127.0.0.1:{port}/{{z}}/{{x}}/{{y}}.png"}


def tile(t, env=ENV):
    return subprocess.run([LOGGER, "--tile", t, "--db", DB], capture_output=True, text=True, env=env, timeout=60)


r = tile("5/17/10")
path = os.path.join(T, "tiles", "5", "17", "10.png")
ok(r.returncode == 0 and r.stdout.startswith("ok ") and hits == ["/5/17/10.png"], f"downloaded: {r.stdout.strip()} {hits}")
ok(os.path.exists(path) and open(path, "rb").read() == PNG, "stored in the cache tiles/5/17/10.png")
ok(agents and agents[0].startswith("Log4Wave/") and "SQ8" not in agents[0], f"the program's User-Agent, without user data: {agents[0] if agents else ''}")
r = tile("5/17/10")
ok(r.returncode == 0 and len(hits) == 1, "second time — from the cache, no request")
old = time.time() - 20 * 24 * 3600
os.utime(path, (old, old))
r = tile("5/17/10")
ok(r.returncode == 0 and len(hits) == 2, "older than 14 days — refreshed")
srv.shutdown(); srv.server_close()
os.utime(path, (old, old))
r = tile("5/17/10")
ok(r.returncode == 0 and r.stdout.startswith("ok "), f"no server — the old copy ({r.stdout.strip() or r.stderr.strip()})")
r = tile("5/18/10")
ok(r.returncode != 0 and "tile 5/18/10" in r.stderr, f"no server and no copy — an error ({r.stderr.strip()[:80]})")
r = tile("3/8/1")
ok(r.returncode != 0 and "bad tile" in r.stderr, "bad number (x ≥ 2^z) — an error without a request")
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
