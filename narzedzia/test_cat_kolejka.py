#!/usr/bin/env python3
"""Test strojenia CAT przy wolnym radiu — atrapa rigctld jak wfweb: „F <Hz>” potwierdza od razu („RPRT 0”), ale do radia
wykonuje po kolei, co CI_V_MS (jak wolne CI-V). Logger naśladuje kręcenie gałką (`logger --cat … --sweep`).
24.11 Marek: radio przestawiało się długo po strojeniu, nawet po zamknięciu loggera — kolejka poleceń w wfweb.

Sprawdza: ile poleceń „F” czekało naraz w kolejce atrapy (najwyżej), czy radio skończyło na OSTATNIEJ żądanej
częstotliwości i czy po zakończeniu loggera nic już nie zostało do wykonania. Port testowy 24532 — nigdy prawdziwe radio.
"""
import json, os, socket, subprocess, sys, threading, time, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
PORT, CI_V_MS = 24532, 250
st = {"freq": 7000000, "asked": 7000000, "echo": False, "queue": [], "maxq": 0, "sets": 0, "lock": threading.Lock(), "stop": False}


def radio():   # „radio”: wykonuje kolejkę co CI_V_MS; jak wfweb 0.9.5 — co 1 s odczyt radia nadpisuje pamięć (starą wartością)
    n = 0
    while not st["stop"]:
        time.sleep(st.get("civ", CI_V_MS) / 1000)
        n += 1
        with st["lock"]:
            if st.get("stale"):        # odczyt radia PRZED wykonaniem polecenia — pamięć dostaje starą wartość
                st["asked"] = st["freq"]; st["stale_hits"] = st.get("stale_hits", 0) + (1 if st["queue"] else 0)
            if st["queue"]:
                st["freq"] = st["queue"].pop(0)


def client(c):
    f = c.makefile("rb")
    for raw in f:
        cmd = raw.decode().strip()
        with st["lock"]:
            if cmd.startswith("F "):
                st["queue"].append(int(cmd[2:])); st["sets"] += 1; st["asked"] = int(cmd[2:])
                st["maxq"] = max(st["maxq"], len(st["queue"]))
                out = "RPRT 0\n"
            elif cmd == "f":   # wfweb: od razu żądana (z własnej pamięci); Hamlib: ta, na której stoi radio
                out = f"{st['asked'] if st['echo'] else st['freq']}\n"
            elif cmd == "m":
                out = "CW\n500\n"
            elif cmd == "l RFPOWER":
                out = f"{st.get('pwr', 0.5)}\n"
            elif cmd.startswith("\\power2mW"):   # radio 100 W: ułamek × 100 000 mW
                out = f"{float(cmd.split()[1]) * 100000:.0f}\n"
            elif cmd.startswith("\\mW2power"):
                out = f"{int(cmd.split()[1]) / 100000}\n"
            elif cmd.startswith("L RFPOWER "):
                st["pwr"] = float(cmd.split()[2]); st.setdefault("pwr_sets", []).append(cmd); out = "RPRT 0\n"
            elif cmd == "\\dump_caps":
                out = "Mfg Name: Atrapa\nModel Name: Wolne CI-V\nRPRT 0\n"
            elif cmd.startswith("M "):
                out = "RPRT 0\n"
            elif cmd == "\\get_powerstat":   # zasilanie (25.11) — jak wfweb: 0/1
                out = "1\n" if st.get("pwr_on", True) else "0\n"
            elif cmd.startswith("\\set_powerstat "):
                st["pwr_on"] = cmd.split()[1] == "1"; st.setdefault("powerstat", []).append(cmd); out = "RPRT 0\n"
            elif cmd in ("T 1", "T 0"):   # nadawanie (25.11) — z czasem, do sprawdzenia limitu
                st.setdefault("ptt", []).append((cmd, time.time())); out = "RPRT 0\n"
            elif cmd.startswith("\\set_clock "):   # zegar radia (24.11) — zapamiętany do sprawdzenia
                st.setdefault("clock", []).append(cmd.split(" ", 1)[1]); out = "RPRT 0\n"
            elif cmd == "\\get_clock":   # jak poprawiony wfweb: za pierwszym razem RPRT -5, potem HH:MM bez sekund
                st["gets"] = st.get("gets", 0) + 1
                clk = st.get("clock") or []
                out = "RPRT -5\n" if st["gets"] == 1 or not clk else f"{clk[-1][:16]}:00.000+00:00\n"
            else:
                out = "RPRT -11\n"
        try:
            c.sendall(out.encode())
        except OSError:
            return


def server():
    s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1); s.bind(("127.0.0.1", PORT)); s.listen(4)
    s.settimeout(0.5)
    while not st["stop"]:
        try:
            c, _ = s.accept()
        except socket.timeout:
            continue
        threading.Thread(target=client, args=(c,), daemon=True).start()
    s.close()


threading.Thread(target=radio, daemon=True).start()
threading.Thread(target=server, daemon=True).start()
time.sleep(0.3)
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


# 40 kroków po 100 Hz co 25 ms (szybkie kręcenie gałką: 1 s) — ostatnia żądana: 7 003 900 Hz; dwa rodzaje rigctld
# (echo, CI-V ms, stale): Hamlib i wfweb przy 250 ms; Hamlib przy wolnym radiu (700 ms); wfweb 0.9.5 przy wolnym radiu
# — pamięć nadpisywana starą wartością radia (jak u Marka 24.11: „wraca do poprzedniej”)
for echo, civ, stale in ((False, 250, False), (True, 250, False), (False, 700, False), (True, 1500, True)):
    with st["lock"]:
        st.update({"freq": 7000000, "asked": 7000000, "echo": echo, "civ": civ, "stale": stale, "queue": [], "maxq": 0, "sets": 0})
    r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--sweep", "7000000,100,40,25", "--seconds", "5"], capture_output=True, text=True, timeout=60)
    with st["lock"]:
        left, sets, maxq, freq = len(st["queue"]), st["sets"], st["maxq"], st["freq"]
    time.sleep(2.0)
    with st["lock"]:
        freq_late = st["freq"]
    states = [json.loads(l)["data"]["freq_hz"] for l in r.stdout.splitlines() if l.startswith("{") and json.loads(l)["data"].get("type") == "state"]
    back = [b for a, b in zip(states, states[1:]) if b < a]
    print(f"CI-V {civ} ms, " + ("wfweb (podaje od razu żądaną" + (", pamięć nadpisywana starą)" if stale else ")") if echo else "Hamlib (podaje rzeczywistą)") +
          f": wysłanych F: {sets}, najdłuższa kolejka: {maxq}, po zamknięciu w kolejce: {left}, radio: {freq} → po 1 s {freq_late}")
    ok(maxq <= 1, f"najwyżej jedno polecenie naraz w kolejce radia (było {maxq})")
    ok(left == 0 and freq == freq_late, "po zamknięciu loggera radio już się nie przestawia")
    ok(freq == 7003900 or (civ > 500 and freq_late == 7003900), f"radio na ostatniej żądanej częstotliwości (7003900): {freq} → {freq_late}")
    ok(sets <= 2, f"przy sekundzie kręcenia do radia najwyżej 2 polecenia (po przerwie / co 1,5 s): {sets}")
    ok(not back and (not states or states[-1] == 7003900), f"okno nie cofa się do starszej częstotliwości (odczyty do okna: {states})")
    if stale:
        ok(st.get("stale_hits", 0) > 0, f"atrapa rzeczywiście podała starą częstotliwość po wysłaniu ({st.get('stale_hits', 0)} razy)")
# zegar radia: bez opcji — nic; z --set-clock — raz przy połączeniu, format Hamliba, czas UTC komputera
import datetime, re
for flag in ([], ["--set-clock", "--clock-mode", "utc"]):
    st["clock"] = []
    st["gets"] = 0
    r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", *flag, "--seconds", "3"], capture_output=True, text=True, timeout=60,
                       env={**os.environ, "LOGGER_CLOCK_NOW": "1"})   # bez czekania na pierwszą sekundę minuty
    ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
    if not flag:
        ok(st["clock"] == [], f"bez opcji zegar radia nieruszany ({st['clock']})")
        continue
    c = st["clock"]
    m = re.fullmatch(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)\.\d{3}\+00", c[0]) if len(c) == 1 else None
    dt = abs((datetime.datetime.strptime(m.group(1), "%Y-%m-%dT%H:%M:%S") - datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)).total_seconds()) if m else 999
    ok(m is not None and dt < 10, f"z opcją: jedno \\set_clock w formacie Hamliba, czas UTC komputera ({c}, różnica {dt:.1f} s)")
    ce = [e for e in ev if e.get("type") == "clock"]
    # czas lokalny: argument z przesunięciem strefy komputera (TZ=Europe/Warsaw → +01 zimą / +02 latem)
    st["clock"] = []; st["gets"] = 0
    subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--set-clock", "--seconds", "3"], capture_output=True, text=True, timeout=60,
                   env={**os.environ, "LOGGER_CLOCK_NOW": "1", "TZ": "Europe/Warsaw"})
    ok(len(st["clock"]) == 1 and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}\+0[12]", st["clock"][0]) is not None,
       f"tryb „czas lokalny”: z przesunięciem strefy ({st['clock']})")
    ok(ce and ce[0].get("ok") and ce[0].get("verified") is True and st["gets"] >= 2,
       f"zdarzenie „clock”: ustawiony i sprawdzony przez \\get_clock (po RPRT -5 ponowione; {ce and ce[0].get('read')})")
# moc z okna: 25 W → \mW2power → L RFPOWER 0.250, a następny odczyt pokazuje 25 W
st["pwr"] = 0.5; st["pwr_sets"] = []
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--set-power", "25", "--seconds", "2"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pw = [e.get("power_w") for e in ev if e.get("type") == "state"]
# 25 W = 63,75 z 255 → poziom 64 (w górę; wfweb obcina ułamek × 255 — 24.11: zamiast 5 W radio pokazywało 4)
lv = int(float(st["pwr_sets"][0].split()[2]) * 255) if len(st["pwr_sets"]) == 1 else None
ok(lv == 64 and pw and round(pw[-1]) == 25, f"moc 25 W → {st['pwr_sets']} (poziom po obcięciu {lv}), odczyt do okna {pw}")
# nadawanie: pół sekundy → T 1, T 0; bez wyłączenia — limit (--ptt-max-s 5; najmniej 5 s) wyłącza sam
st["ptt"] = []
subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--ptt-ms", "500", "--seconds", "2"], capture_output=True, text=True, timeout=60)
p1 = st["ptt"]
ok([x[0] for x in p1] == ["T 1", "T 0"] and 0.3 < p1[1][1] - p1[0][1] < 1.5, f"nadawanie 0,5 s: {[(x[0], round(x[1] - p1[0][1], 2)) for x in p1]}")
st["ptt"] = []
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--ptt-ms", "0", "--ptt-max-s", "5", "--seconds", "8"], capture_output=True, text=True, timeout=60)
p2 = st["ptt"]
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pe = [(e.get("on"), e.get("reason")) for e in ev if e.get("type") == "ptt"]
ok([x[0] for x in p2] == ["T 1", "T 0"] and 4.5 < p2[1][1] - p2[0][1] < 6.5 and (False, "timeout") in pe,
   f"zapomniane nadawanie — limit 5 s: {[(x[0], round(x[1] - p2[0][1], 1)) for x in p2]}, zdarzenia {pe}")
# zasilanie: wyłączone radio widać (zdarzenie „power”), włączenie → \set_powerstat 1 i potem „włączone”
st["pwr_on"] = False; st["powerstat"] = []
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--powerstat", "1", "--seconds", "4"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pw = [(e.get("on"), e.get("pending")) for e in ev if e.get("type") == "power"]
ok(st["powerstat"] == ["\\set_powerstat 1"] and pw and pw[0] == (False, None) and (True, None) in pw,
   f"zasilanie: wyłączone widać, potem \\set_powerstat 1 → włączone ({st['powerstat']}, zdarzenia {pw})")
st["stop"] = True
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
