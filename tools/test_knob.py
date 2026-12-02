#!/usr/bin/env python3
"""USB knob test (knob.rs) without a real knob: a virtual device through /dev/uinput with the same id (413d:553a), so
the udev rule tools/70-knob-logger.rules grants access to it. A different name than the real one ("HID 413d:553a") —
input-remapper will not take it over; the logger runs with --remapper "" (leaves input-remapper alone).

Checks: turning right / left → "turn" events ±1 with a timestamp; another key → "key"; exclusive access (a second grab
gets EBUSY); unplugging → "disconnected" status, plugging in again → "ok" again.
"""
import json, os, subprocess, sys, time, tempfile
import evdev
from evdev import _uinput
from evdev import ecodes as e

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
NAME = "Logger knob test"
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


def make():
    ui = evdev.UInput({e.EV_KEY: [e.KEY_VOLUMEUP, e.KEY_VOLUMEDOWN, e.KEY_MUTE]}, name=NAME, vendor=0x413D, product=0x553A)
    time.sleep(0.6)   # udev: device node and ACL
    # device node from sysfs (python-evdev does not give it when it cannot open it — e.g. without the udev rule)
    sysname = _uinput.get_sysname(ui.fd)
    ev = next(x for x in os.listdir(f"/sys/devices/virtual/input/{sysname}") if x.startswith("event"))
    node = f"/dev/input/{ev}"
    for _ in range(30):   # the uaccess ACL arrives after a moment (~1 s)
        if os.access(node, os.R_OK):
            break
        time.sleep(0.1)
    return ui, node


def tap(ui, code, n=1, gap=0.15):
    for _ in range(n):
        ui.write(e.EV_KEY, code, 1); ui.syn(); ui.write(e.EV_KEY, code, 0); ui.syn()
        time.sleep(gap)


ui, node = make()
ok(os.access(node, os.R_OK), f"virtual knob {node} readable (udev rule with uaccess)")
if not os.access(node, os.R_OK):
    print("no access — install tools/70-knob-logger.rules"); sys.exit(1)
p = subprocess.Popen([LOGGER, "--knob", node, "--remapper", "", "--seconds", "6"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
time.sleep(1.0)
d = evdev.InputDevice(node)
try:
    d.grab(); d.ungrab(); grabbed = False
except OSError:
    grabbed = True
ok(grabbed, "the logger holds the device exclusively (second grab refused)")
tap(ui, e.KEY_VOLUMEUP, 3); tap(ui, e.KEY_VOLUMEDOWN, 2, gap=0.01); tap(ui, e.KEY_MUTE, 1)
ui.close()                     # unplug
time.sleep(1.0)
ui, node2 = make()             # plug in again (the node number may differ — the logger waits for the same path)
out, err = p.communicate(timeout=30)
ui.close()
ev = [json.loads(l)["data"] for l in out.splitlines() if l.startswith("{")]
turns = [x["n"] for x in ev if x["type"] == "turn"]
keys = [x["code"] for x in ev if x["type"] == "key"]
st = [(x["ok"], x.get("error", "")) for x in ev if x["type"] == "status"]
ok(turns == [1, 1, 1, -1, -1], f"turns: {turns}")
t = [x["t"] for x in ev if x["type"] == "turn"]
ok(len(t) == 5 and t[4] - t[3] < 60 and t[1] - t[0] >= 100, f"detent times (fast / slow): {t}")
ok(keys == [e.KEY_MUTE], f"another key as \"key\": {keys}")
ok(st and st[0][0] is True and any(not o for o, _ in st[1:]), f"status: connected, then disconnected {st}")
if node2 == node:
    ok(len([1 for o, _ in st if o]) >= 2, "after plugging in again — connected again")
print(err.strip()[-400:])
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
