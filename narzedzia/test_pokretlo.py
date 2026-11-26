#!/usr/bin/env python3
"""Test pokrętła USB (knob.rs, 25.11) bez prawdziwego pokrętła: wirtualne urządzenie przez /dev/uinput z tym samym
identyfikatorem (413d:553a), więc reguła udev narzedzia/70-pokretlo-logger.rules daje do niego dostęp. Inna nazwa niż
prawdziwe („HID 413d:553a”) — input-remapper go nie przejmie; logger uruchamiany z --remapper "" (input-remappera nie rusza).

Sprawdza: obrót w prawo / w lewo → zdarzenia „turn” ±1 z czasem; inny klawisz → „key”; urządzenie na wyłączność (drugie
przejęcie — EBUSY); odłączenie → stan „odłączone”, podłączenie od nowa → znowu „ok”.
"""
import json, os, subprocess, sys, time, tempfile
import evdev
from evdev import _uinput
from evdev import ecodes as e

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
NAME = "Test pokretla loggera"
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


def make():
    ui = evdev.UInput({e.EV_KEY: [e.KEY_VOLUMEUP, e.KEY_VOLUMEDOWN, e.KEY_MUTE]}, name=NAME, vendor=0x413D, product=0x553A)
    time.sleep(0.6)   # udev: węzeł i ACL
    # węzeł z sysfs (python-evdev sam go nie poda, gdy nie może go otworzyć — np. bez reguły udev)
    sysname = _uinput.get_sysname(ui.fd)
    ev = next(x for x in os.listdir(f"/sys/devices/virtual/input/{sysname}") if x.startswith("event"))
    node = f"/dev/input/{ev}"
    for _ in range(30):   # ACL z uaccess przychodzi po chwili (u Marka ~1 s)
        if os.access(node, os.R_OK):
            break
        time.sleep(0.1)
    return ui, node


def tap(ui, code, n=1, gap=0.15):
    for _ in range(n):
        ui.write(e.EV_KEY, code, 1); ui.syn(); ui.write(e.EV_KEY, code, 0); ui.syn()
        time.sleep(gap)


ui, node = make()
ok(os.access(node, os.R_OK), f"wirtualne pokrętło {node} czytelne (reguła udev z uaccess)")
if not os.access(node, os.R_OK):
    print("brak dostępu — zainstaluj narzedzia/70-pokretlo-logger.rules"); sys.exit(1)
p = subprocess.Popen([LOGGER, "--knob", node, "--remapper", "", "--seconds", "6"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
time.sleep(1.0)
d = evdev.InputDevice(node)
try:
    d.grab(); d.ungrab(); grabbed = False
except OSError:
    grabbed = True
ok(grabbed, "logger trzyma urządzenie na wyłączność (drugie przejęcie odrzucone)")
tap(ui, e.KEY_VOLUMEUP, 3); tap(ui, e.KEY_VOLUMEDOWN, 2, gap=0.01); tap(ui, e.KEY_MUTE, 1)
ui.close()                     # odłączenie
time.sleep(1.0)
ui, node2 = make()             # podłączenie od nowa (może być inny numer węzła — logger czeka na tę samą ścieżkę)
out, err = p.communicate(timeout=30)
ui.close()
ev = [json.loads(l)["data"] for l in out.splitlines() if l.startswith("{")]
turns = [x["n"] for x in ev if x["type"] == "turn"]
keys = [x["code"] for x in ev if x["type"] == "key"]
st = [(x["ok"], x.get("error", "")) for x in ev if x["type"] == "status"]
ok(turns == [1, 1, 1, -1, -1], f"obrót: {turns}")
t = [x["t"] for x in ev if x["type"] == "turn"]
ok(len(t) == 5 and t[4] - t[3] < 60 and t[1] - t[0] >= 100, f"czasy ząbków (szybkie / wolne): {t}")
ok(keys == [e.KEY_MUTE], f"inny klawisz jako „key”: {keys}")
ok(st and st[0][0] is True and any(not o for o, _ in st[1:]), f"stan: podłączone, potem odłączone {st}")
if node2 == node:
    ok(len([1 for o, _ in st if o]) >= 2, "po ponownym podłączeniu — znowu podłączone")
print(err.strip()[-400:])
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
