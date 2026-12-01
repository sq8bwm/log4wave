#!/usr/bin/env python3
"""Test źródła CAT „radio przez USB” z atrapą Yaesu (narzedzia/atrapa_yaesu.py) — prawdziwy rigctld z Hamliba z systemu
i prawdziwe sterowniki FTDX10 (1042), FT-991A (1035), FTX-1 (1051) na wirtualnym porcie szeregowym; Log4Wave
(`--cat … --rig MODEL:PORT:38400`) sam uruchamia rigctld, stroi, ustawia moc i nadaje. 1.12.2026: przed pierwszym testem
SP8X (FTDX10, FTX-1, FT-991A). Wymaga rigctld w PATH (Hamlib 4.7 — FTX-1). Bez radia, bez sieci; port 4532 może być zajęty
(rigctld Log4Wave weźmie wtedy inny).

Sprawdza dla każdego modelu: nazwa radia z Hamliba, odczyt częstotliwości / emisji / mocy, zakresy nadawania, strojenie
z potwierdzeniem, moc 40 W, nadawanie 1,5 s (T 1 / T 0, stan z radia), zamknięcie rigctld po wyjściu.
Znana niezgodność (Hamlib 4.7, sterownik FTX-1 Beta): głowica Field — `l RFPOWER` względem 10 W, `\\power2mW` względem
100 W → moc w watach 10× za duża; test sprawdza tylko SPA-1 / Optima i wypisuje Field jako uwagę.
"""
import json, os, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
fails = 0
def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m)
    if not c: fails += 1

if not shutil.which("rigctld"):
    sys.exit("brak rigctld w PATH (Hamlib) — test pominięty")

def run(model, rig_id, head="spa1"):
    d = tempfile.mkdtemp(prefix="test-yaesu.")
    ap = subprocess.Popen([sys.executable, os.path.join(ROOT, "narzedzia/atrapa_yaesu.py"), "--model", model, "--head", head,
                           "--log", os.path.join(d, "atrapa.log")], stdout=subprocess.PIPE, text=True)
    port = ap.stdout.readline().strip()
    env = dict(os.environ, XDG_DATA_HOME=d, LOGGER_KNOB="off")
    try:
        r = subprocess.run([LOGGER, "--cat", "127.0.0.1:1", "--rig", f"{rig_id}:{port}:38400", "--sweep", "7074000,1000,3,300",
                            "--set-power", "40", "--ptt-ms", "1500", "--seconds", "9"], capture_output=True, text=True, env=env, timeout=90)
    finally:
        ap.terminate(); ap.wait()
    ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
    return ev, r.stderr

for model, rig_id, name in [("ftdx10", 1042, "Yaesu FTDX-10"), ("ft991a", 1035, "Yaesu FT-991"), ("ftx1", 1051, "Yaesu FTX-1")]:
    print(f"{name} ({rig_id}):")
    ev, err = run(model, rig_id)
    st = [e for e in ev if e.get("type") == "state"]
    ok(bool(st) and st[0].get("rig") == name, f"połączenie przez własny rigctld: {st[0].get('rig') if st else '—'}")
    if not st:
        print(err[-600:]); continue
    f, l = st[0], st[-1]
    ok(f.get("freq_hz") == 14074000 and f.get("mode") == "PKTUSB" and f.get("power_w") == 50.0,
       f"odczyt: {f.get('freq_hz')} Hz, {f.get('mode')}, {f.get('power_w')} W")
    ok(len(f.get("tx_ranges") or []) >= 2, f"zakresy nadawania z radia: {len(f.get('tx_ranges') or [])}")
    ok(l.get("freq_hz") == 7076000 and "F 7076000 potwierdzone" in err, f"strojenie 7076000 potwierdzone ({l.get('freq_hz')})")
    ok(l.get("power_w") == 40.0, f"moc 40 W → {l.get('power_w')} W")
    ptt = [e for e in ev if e.get("type") == "ptt"]
    ok([p.get("on") for p in ptt] == [True, False] and all(p.get("ok") for p in ptt) and True in {e.get("ptt_rig") for e in st},
       "nadawanie: T 1, T 0, stan „nadaje” odczytany z radia")
    ok("rigctld: zamknięty" in err, "rigctld zamknięty po wyjściu")

print("FTX-1, głowica Field (uwaga, nie błąd testu):")
ev, err = run("ftx1", 1051, head="field")
st = [e for e in ev if e.get("type") == "state"]
print(f"  radio 5 W → Log4Wave pokazuje {st[0].get('power_w') if st else '—'} W (Hamlib: RFPOWER względem 10 W, \\power2mW względem 100 W)")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
