#!/usr/bin/env python3
"""Test of the CAT source "radio over USB" with a Yaesu mock (tools/yaesu_mock.py): the real rigctld from the system's
Hamlib and the real FTDX10 (1042), FT-991A (1035), FTX-1 (1051) drivers on a virtual serial port; Log4Wave
(`--cat … --rig MODEL:PORT:38400`) starts rigctld itself, tunes, sets power and transmits. Written before the first
real test on those radios. Needs rigctld in PATH (Hamlib 4.7 for FTX-1). No radio, no network; port 4532 may be taken
(Log4Wave's rigctld then picks another one).

Checks for each model: radio name from Hamlib, reading frequency / mode / power, TX ranges, tuning with confirmation,
power 40 W, transmitting for 1.5 s (T 1 / T 0, state read from the radio), rigctld closed on exit.
Known mismatch (Hamlib 4.7, FTX-1 Beta driver): Field head — `l RFPOWER` relative to 10 W, `\\power2mW` relative to
100 W → power in watts 10× too high; the test checks only SPA-1 / Optima and prints Field as a note.
"""
import json, os, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
fails = 0
def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m)
    if not c: fails += 1

if not shutil.which("rigctld"):
    sys.exit("no rigctld in PATH (Hamlib) — test skipped")

def run(model, rig_id, head="spa1"):
    d = tempfile.mkdtemp(prefix="test-yaesu.")
    ap = subprocess.Popen([sys.executable, os.path.join(ROOT, "tools/yaesu_mock.py"), "--model", model, "--head", head,
                           "--log", os.path.join(d, "mock.log")], stdout=subprocess.PIPE, text=True)
    port = ap.stdout.readline().strip()
    env = dict(os.environ, XDG_DATA_HOME=d, LOG4WAVE_KNOB="off")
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
    ok(bool(st) and st[0].get("rig") == name, f"connected through its own rigctld: {st[0].get('rig') if st else '—'}")
    if not st:
        print(err[-600:]); continue
    f, l = st[0], st[-1]
    ok(f.get("freq_hz") == 14074000 and f.get("mode") == "PKTUSB" and f.get("power_w") == 50.0,
       f"read: {f.get('freq_hz')} Hz, {f.get('mode')}, {f.get('power_w')} W")
    ok(len(f.get("tx_ranges") or []) >= 2, f"TX ranges from the radio: {len(f.get('tx_ranges') or [])}")
    ok(l.get("freq_hz") == 7076000 and "F 7076000 confirmed" in err, f"tuning to 7076000 confirmed ({l.get('freq_hz')})")
    ok(l.get("power_w") == 40.0, f"power 40 W → {l.get('power_w')} W")
    ptt = [e for e in ev if e.get("type") == "ptt"]
    ok([p.get("on") for p in ptt] == [True, False] and all(p.get("ok") for p in ptt) and True in {e.get("ptt_rig") for e in st},
       "transmitting: T 1, T 0, \"transmitting\" state read from the radio")
    ok("rigctld: closed" in err, "rigctld closed on exit")

print("FTX-1, Field head (a note, not a test failure):")
ev, err = run("ftx1", 1051, head="field")
st = [e for e in ev if e.get("type") == "state"]
print(f"  radio 5 W → Log4Wave shows {st[0].get('power_w') if st else '—'} W (Hamlib: RFPOWER relative to 10 W, \\power2mW relative to 100 W)")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
