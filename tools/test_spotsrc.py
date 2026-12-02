#!/usr/bin/env python3
"""Test of spots from the award programs' services (spotsrc.rs): POTA / WWFF / LLOTA mocks (a local HTTP server with
responses shaped like the real ones — fields from api.pota.app, spots.wwff.co/static/spots.json and llota.app/api/spots),
the program in `log4wave --spots …` mode with the mock URLs (LOG4WAVE_SPOTS_*). No network.

Checks: spots from every source with callsign, frequency (LLOTA in MHz → kHz), UTC time, reference in the comment;
skipped: POTA "invalid", inactive LLOTA (QRT); only enabled sources; a source error is reported, the others keep working.
"""
import json, os, subprocess, sys, tempfile, threading
from http.server import BaseHTTPRequestHandler, HTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
fails = 0
def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m)
    if not c: fails += 1

DATA = {
    "/pota": [{"activator": "TE5POTA", "frequency": "7064.95", "mode": "CW", "reference": "PL-0371", "name": "Kozienicki Park",
               "spotTime": "2026-12-01T19:35:51", "comments": "599", "spotter": "SQ8BWM", "grid6": "KO01xh", "invalid": None},
              {"activator": "TE5BAD", "frequency": "14000", "mode": "CW", "reference": "PL-0001", "spotTime": "2026-12-01T19:00:00", "invalid": True}],
    "/wwff": [{"activator": "TE5WWFF", "frequency_khz": 7065, "mode": "SSB", "reference": "SPFF-0049", "reference_name": "Kozienice",
               "remarks": "cq", "spotter": "SQ8BWA", "spot_time": 1796153612}],
    "/llota": [{"callsign": "te5lake/p", "frequency": "7.155", "mode": "SSB", "reference": "LLPL-0672", "reference_name": "Staw Posmyk",
                "updated_at": "2026-12-01T10:04:00Z", "is_active": True, "history": [{"timestamp": "2026-12-01T10:03:00Z", "comment": "QRV", "spotter_callsign": "SQ8BWM"}]},
               {"callsign": "TE5QRT", "frequency": 7155, "is_active": False}],
}

class H(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/broken":
            self.send_response(500); self.end_headers(); return
        body = json.dumps(DATA.get(self.path, [])).encode()
        self.send_response(200); self.send_header("Content-Type", "application/json"); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass

srv = HTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{srv.server_address[1]}"

def run(sources, env_extra):
    env = dict(os.environ, XDG_DATA_HOME=tempfile.mkdtemp(prefix="test-spots."), LOG4WAVE_KNOB="off",
               LOG4WAVE_SPOTS_POTA=base + "/pota", LOG4WAVE_SPOTS_WWFF=base + "/wwff", LOG4WAVE_SPOTS_LLOTA=base + "/llota")
    env.update(env_extra)
    r = subprocess.run([LOGGER, "--spots", sources, "--seconds", "3"], capture_output=True, text=True, env=env, timeout=60)
    return [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")], r.stderr

print("three sources:")
ev, _ = run("pota,wwff,llota", {})
sp = {e["call"]: e for e in ev if e.get("type") == "spot"}
ok(set(sp) == {"TE5POTA", "TE5WWFF", "TE5LAKE/P"}, f"spots: {sorted(sp)} (without POTA \"invalid\" and LLOTA QRT)")
p = sp.get("TE5POTA", {})
ok(p.get("freq_khz") == 7064.95 and p.get("time") == "1935" and p.get("date") == "2026-12-01" and p.get("grid") == "KO01xh" and p.get("source") == "POTA"
   and p.get("comment", "").startswith("POTA PL-0371 · Kozienicki Park"), f"POTA: {p}")
w = sp.get("TE5WWFF", {})
ok(w.get("freq_khz") == 7065 and w.get("time") == "1933" and w.get("comment", "").startswith("WWFF SPFF-0049 · Kozienice"), f"WWFF: {w}")
l = sp.get("TE5LAKE/P", {})
ok(l.get("freq_khz") == 7155 and l.get("spotter") == "SQ8BWM" and l.get("time") == "1004" and l.get("comment", "").startswith("LLOTA LLPL-0672 · Staw Posmyk"), f"LLOTA (MHz → kHz): {l}")
st = {e["source"]: e for e in ev if e.get("type") == "source"}
ok(st.get("POTA", {}).get("n") == 1 and st.get("LLOTA", {}).get("n") == 1 and all(x.get("ok") for x in st.values()), f"source states: {st}")

print("only WWFF, POTA with a server error:")
ev, err = run("wwff", {})
ok({e.get("source") for e in ev if e.get("type") == "spot"} == {"WWFF"}, "disabled sources are not fetched")
ev, err = run("pota,wwff", {"LOG4WAVE_SPOTS_POTA": base + "/broken"})
st = {e["source"]: e for e in ev if e.get("type") == "source"}
ok(st.get("POTA", {}).get("ok") is False and "500" in st["POTA"].get("error", "") and st.get("WWFF", {}).get("ok") is True
   and any(e.get("source") == "WWFF" for e in ev if e.get("type") == "spot"), f"POTA error reported, WWFF keeps working ({st.get('POTA', {}).get('error', '')[:60]})")

srv.shutdown()
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
