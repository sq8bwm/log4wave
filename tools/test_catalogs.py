#!/usr/bin/env python3
"""Test of the reference catalogs (catalogs.rs): a mock server (PGA in HTML, POTA and WWFF in CSV as on spga.pl, pota.app,
wwff.co), the program `log4wave --db … --catalogs --force --names …` with the mock URLs (LOG4WAVE_CATALOG_*). No network.

Checks: full catalogs are saved and names come from them (PGA, POTA, WWFF; deleted — active 0; unknown — null); an
incomplete or damaged catalog (truncated download, server error) does NOT replace the previous one — the old one stays,
the error is reported.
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

def pga(n):
    rows = "".join(f'<tr><td> <a class=text3 align=center>{chr(65 + i // 2600 % 26)}{chr(65 + i // 100 % 26)}{i % 100:02d}</td><td> <a class=text3>Gmina {i}</td>'
                   f'<td> <a class=text3>Powiat</td><td> <a class=text3>Łódzkie</td><td> <a class=text3>tak</td>' for i in range(n))
    return rows.replace("AA00", "UL02").replace("Gmina 0<", "Szadek<")
def pota(n):
    return '"reference","name","active","entityId","locationDesc","latitude","longitude"\n' + "".join(f'"PL-{i:04d}","Park {i}","1","269","PL-LU","51.2479","22.5684"\n' for i in range(n)).replace("Park 371", "Kazimierski Landscape Park")
def wwff(n):
    return "reference,status,name,program\n" + "".join(f'SPFF-{i:04d},{"deleted" if i == 1 else "active"},"Obszar {i}, Polska",SPFF\n' for i in range(n))

def iota(n):
    return json.dumps([{"refno": f"EU-{i:03d}" if i < 1000 else f"AS-{i - 999:03d}", "name": "Balearic Islands" if i == 4 else f"Grupa {i}", "dxcc_num": "21"} for i in range(n)])
def llota(n):
    return json.dumps([{"reference_code": f"LLPL-{i:04d}", "name": "Zalew Zemborzycki" if i == 137 else f"Jezioro {i}", "region": "Lubelskie", "country_name": "Poland"} for i in range(n)])
def sota(n):
    rows = "".join(f'SP/BZ-{i:03d},Poland,Beskidy,"Szczyt {i}",{1000 + i % 700},0,01/01/2010,{"31/12/2019" if i == 99 else "31/12/2099"}\n' for i in range(n))
    return "SOTA Summits List (Date=01/12/2026)\nSummitCode,AssociationName,RegionName,SummitName,AltM,AltFt,ValidFrom,ValidTo\n" + rows.replace('"Szczyt 1"', '"Diablak (Babia Góra)"')
FULL = {"/pga": pga(2100), "/pota": pota(51000), "/wwff": wwff(51000), "/iota": iota(1100), "/llota": llota(5100), "/sota": sota(100500)}
SHORT = {"/pga": pga(300), "/pota": pota(10), "/wwff": "reference,status", "/iota": "[{\"refno\": \"EU-004\"", "/llota": llota(10), "/sota": sota(5)}
mode = {"v": FULL}

class H(BaseHTTPRequestHandler):
    def do_GET(self):
        if mode["v"] is None:
            self.send_response(503); self.end_headers(); return
        body = mode["v"].get(self.path, "").encode()
        self.send_response(200); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass

srv = HTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
base = f"http://127.0.0.1:{srv.server_address[1]}"
d = tempfile.mkdtemp(prefix="test-catalogs.")
env = dict(os.environ, LOG4WAVE_CATALOG_LLOTA=base + "/llota", LOG4WAVE_CATALOG_SOTA=base + "/sota", LOG4WAVE_CATALOG_IOTA=base + "/iota", LOG4WAVE_CATALOG_PGA=base + "/pga", LOG4WAVE_CATALOG_POTA=base + "/pota", LOG4WAVE_CATALOG_WWFF=base + "/wwff", LOG4WAVE_KNOB="off")

def run(force=True):
    r = subprocess.run([LOGGER, "--db", os.path.join(d, "log.sqlite"), "--catalogs", *(["--force"] if force else []), "--names",
                        "PGA:UL02,POTA:PL-0371,WWFF:SPFF-0001,WWFF:XXFF-0001,IOTA:EU-004,LLOTA:LLPL-0137,SOTA:SP/BZ-001,SOTA:SP/BZ-099"], capture_output=True, text=True, env=env, timeout=120)
    out = [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
    return {o["prog"]: o for o in out if "prog" in o}, next((o["info"] for o in out if "info" in o), {}), next((o["names"] for o in out if "names" in o), {})

print("full catalogs:")
res, info, names = run()
ok(res["PGA"]["n"] == 2100 and res["POTA"]["n"] == 51000 and res["WWFF"]["n"] == 51000 and res["IOTA"]["n"] == 1100 and names.get("IOTA EU-004", [None])[0] == "Balearic Islands"
   and res["LLOTA"]["n"] == 5100 and names.get("LLOTA LLPL-0137", [None])[0] == "Zalew Zemborzycki" and res["SOTA"]["n"] == 100500
   and names.get("SOTA SP/BZ-001", [None])[0] == "Diablak (Babia Góra)" and names.get("SOTA SP/BZ-099", [None, None])[1] == 0, f"downloaded: {[(p, r['n']) for p, r in res.items()]}")
ok(names.get("PGA UL02", [None])[0] == "Szadek" and names.get("POTA PL-0371", [None])[0] == "Kazimierski Landscape Park"
   and names.get("WWFF SPFF-0001", [None, None])[1] == 0 and names.get("WWFF XXFF-0001", "x") is None, f"names: {names}")
ok(names.get("WWFF SPFF-0001", [""])[0] == "Obszar 1, Polska", "comma inside CSV quotes — the whole name")
ok((names.get("POTA PL-0371") or [None] * 4)[3] == "KO11gf", f"locator from POTA coordinates: {names.get('POTA PL-0371')}")

print("refresh without --force (every 30 days) and the old format without a locator:")
res, info, names = run(False)
ok(all(r["n"] is None and r["error"] is None for r in res.values()), f"fresh catalogs — nothing downloaded ({ {p: r['n'] for p, r in res.items()} })")
f = os.path.join(d, "catalog-pota.json"); v = json.load(open(f, encoding="utf-8")); v.pop("v", None); json.dump(v, open(f, "w", encoding="utf-8"))
res, info, names = run(False)
ok(res["POTA"]["n"] == 51000 and all(r["n"] is None for p, r in res.items() if p != "POTA"), f"POTA catalog in the old format (no \"v\") — downloaded at once, the others not ({ {p: r['n'] for p, r in res.items()} })")

print("truncated download and server error:")
mode["v"] = SHORT
res, info, names = run()
ok(all(r["error"] and "niepełny" in r["error"] for r in res.values()) and info["POTA"]["n"] == 51000 and names.get("PGA UL02", [None])[0] == "Szadek",
   f"incomplete — error reported, the previous ones stay ({info})")
mode["v"] = None
res, info, names = run()
ok(all(r["error"] and "503" in r["error"] for r in res.values()) and info["WWFF"]["n"] == 51000, "server 503 — the previous ones stay")

srv.shutdown()
print(f"directory {d}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
