#!/usr/bin/env python3
"""CAT tuning test with a slow radio — a rigctld mock like wfweb: "F <Hz>" is acknowledged at once ("RPRT 0"), but
executed on the radio one by one, every CI_V_MS (like slow CI-V). The logger imitates turning the dial
(`logger --cat … --sweep`). The bug: the radio kept retuning long after tuning, even after the logger was closed —
a command queue in wfweb.

Checks: how many "F" commands waited in the mock's queue at once (at most), whether the radio ended on the LAST requested
frequency and whether nothing was left to execute after the logger exited. Test port 24532 — never a real radio.
"""
import json, os, socket, subprocess, sys, threading, time, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
PORT, CI_V_MS = 24532, 250
# wfweb 0.9.6 (IC-7300) reply to \\dump_state, recorded from a real setup; no terminator ("done" only exists in Hamlib 4)
DUMP_STATE = """1
3073
0
30000.000000 74800000.000000 0x620617fff -1 -1 0x10000003 0x0
0 0 0 0 0 0 0
70000000.000000 70500000.000000 0x620617fff 2000 100000 0x16000000 0x0
50000000.000000 54000000.000000 0x620617fff 2000 100000 0x16000000 0x0
28000000.000000 29700000.000000 0x620617fff 2000 100000 0x16000000 0x0
24890000.000000 24990000.000000 0x620617fff 2000 100000 0x16000000 0x0
21000000.000000 21450000.000000 0x620617fff 2000 100000 0x16000000 0x0
18068000.000000 18168000.000000 0x620617fff 2000 100000 0x16000000 0x0
14000000.000000 14350000.000000 0x620617fff 2000 100000 0x16000000 0x0
10100000.000000 10150000.000000 0x620617fff 2000 100000 0x16000000 0x0
7000000.000000 7300000.000000 0x620617fff 2000 100000 0x16000000 0x0
7000000.000000 7200000.000000 0x620617fff 2000 100000 0x16000000 0x0
7000000.000000 7200000.000000 0x620617fff 2000 100000 0x16000000 0x0
5250000.000000 5450000.000000 0x620617fff 2000 100000 0x16000000 0x0
3500000.000000 4000000.000000 0x620617fff 2000 100000 0x16000000 0x0
3500000.000000 3900000.000000 0x620617fff 2000 100000 0x16000000 0x0
3500000.000000 3800000.000000 0x620617fff 2000 100000 0x16000000 0x0
1800000.000000 2000000.000000 0x620617fff 2000 100000 0x16000000 0x0
472000.000000 479000.000000 0x620617fff 2000 100000 0x16000000 0x0
135000.000000 138000.000000 0x620617fff 2000 100000 0x16000000 0x0
30000.000000 74800000.000000 0x620617fff 2000 100000 0x16000000 0x0
0 0 0 0 0 0 0
0x620617fff 100
0x620617fff 1000
0x620617fff 5000
0x620617fff 9000
0x620617fff 10000
0x620617fff 12500
0x620617fff 20000
0x620617fff 25000
0 0
0x6c0c 3000
0x6c0c 2400
0x6c0c 1800
0x20410201 9000
0x20410201 6000
0x20410201 3000
0x82 1200
0x82 500
0x82 200
0x600201060 15000
0x600201060 10000
0x600201060 7000
0x110 2400
0x110 500
0x110 250
0 0
9900
9900
10000
0
 10 20
 20
0x00000001241033fe
0x00000001241033fe
0x0000000bfa677f7f
0x0000000bfa677f7f
0x0000000000000010
0x0000000000000010
"""
st = {"freq": 7000000, "asked": 7000000, "echo": False, "queue": [], "maxq": 0, "sets": 0, "lock": threading.Lock(), "stop": False}


def radio():   # "radio": executes the queue every CI_V_MS; like wfweb 0.9.5 — every 1 s a radio read overwrites the cache (with the old value)
    n = 0
    while not st["stop"]:
        time.sleep(st.get("civ", CI_V_MS) / 1000)
        n += 1
        with st["lock"]:
            if st.get("stale"):        # radio read BEFORE the command runs — the cache gets the old value
                st["asked"] = st["freq"]; st["stale_hits"] = st.get("stale_hits", 0) + (1 if st["queue"] else 0)
            if st["queue"]:
                st["freq"] = st["queue"].pop(0)


def client(c):
    f = c.makefile("rb")
    for raw in f:
        cmd = raw.decode().strip()
        with st["lock"]:
            # wfweb with the fix from 5.12: radio off → changes refused with RPRT -20 (RIG_EPOWER); "rig_off_stale" — the
            # \get_powerstat read still says 1 (state lagging behind), so the logger sends and gets refused
            if st.get("rig_off") and (cmd.startswith(("F ", "M ", "L ")) or cmd in ("T 1", "T 0")):
                st.setdefault("refused", []).append(cmd)
                try:
                    c.sendall(b"RPRT -20\n")
                except OSError:
                    return
                continue
            if cmd.startswith("F "):
                st["queue"].append(int(cmd[2:])); st["sets"] += 1; st["asked"] = int(cmd[2:])
                st["maxq"] = max(st["maxq"], len(st["queue"]))
                out = "RPRT 0\n"
            elif cmd == "f":   # wfweb: the requested one at once (from its own cache); Hamlib: the one the radio is on
                out = f"{st['asked'] if st['echo'] else st['freq']}\n"
            elif cmd == "m":
                out = "CW\n500\n"
            elif cmd == "l RFPOWER":
                out = f"{st.get('pwr', 0.5)}\n"
            elif cmd.startswith("\\power2mW"):   # 100 W radio: fraction × 100 000 mW
                out = f"{float(cmd.split()[1]) * 100000:.0f}\n"
            elif cmd.startswith("\\mW2power"):
                out = f"{int(cmd.split()[1]) / 100000}\n"
            elif cmd.startswith("L RFPOWER "):
                st["pwr"] = float(cmd.split()[2]); st.setdefault("pwr_sets", []).append(cmd); out = "RPRT 0\n"
            elif cmd == "\\dump_state":   # TX ranges → band list in the window
                out = DUMP_STATE if st.get("dump_state", True) else "RPRT -11\n"
            elif cmd == "\\dump_caps":
                out = "Mfg Name: Mock\nModel Name: Slow CI-V\nRPRT 0\n"
            elif cmd.startswith("M "):
                out = "RPRT 0\n"
            elif cmd == "\\get_powerstat":   # power on/off — like wfweb: 0/1
                out = "1\n" if st.get("pwr_on", True) and (not st.get("rig_off") or st.get("rig_off_stale")) else "0\n"
            elif cmd.startswith("\\set_powerstat "):
                st["pwr_on"] = cmd.split()[1] == "1"; st.setdefault("powerstat", []).append(cmd); out = "RPRT 0\n"
            elif cmd in ("T 1", "T 0"):   # transmit — with a timestamp, to check the time limit
                st.setdefault("ptt", []).append((cmd, time.time())); st["ptt_on"] = cmd == "T 1"; out = "RPRT 0\n"
            elif cmd == "t":   # transmit state — like wfweb: 0/1; "radio_tx" — transmitting started outside the logger
                out = ("1" if st.get("ptt_on") or st.get("radio_tx") else "0") + "\n"
            elif cmd.startswith("\\set_clock "):   # radio clock — remembered for checking
                st.setdefault("clock", []).append(cmd.split(" ", 1)[1]); out = "RPRT 0\n"
            elif cmd == "\\get_clock":   # like the fixed wfweb: RPRT -5 the first time, then HH:MM without seconds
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
        with st["lock"]:
            st["conns"] = st.get("conns", 0) + 1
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


# 40 steps of 100 Hz every 25 ms (fast dial turning: 1 s) — last requested: 7 003 900 Hz; two kinds of rigctld
# (echo, CI-V ms, stale): Hamlib and wfweb at 250 ms; Hamlib with a slow radio (700 ms); wfweb 0.9.5 with a slow radio
# — cache overwritten with the radio's old value (seen in real use: "it jumps back to the previous one")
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
    print(f"CI-V {civ} ms, " + ("wfweb (reports the requested one at once" + (", cache overwritten with the old one)" if stale else ")") if echo else "Hamlib (reports the actual one)") +
          f": F sent: {sets}, longest queue: {maxq}, left in queue after exit: {left}, radio: {freq} → after 1 s {freq_late}")
    ok(maxq <= 1, f"at most one command at a time in the radio queue (was {maxq})")
    ok(left == 0 and freq == freq_late, "after the logger exits the radio no longer retunes")
    ok(freq == 7003900 or (civ > 500 and freq_late == 7003900), f"radio on the last requested frequency (7003900): {freq} → {freq_late}")
    ok(sets <= 2, f"one second of turning sends at most 2 commands to the radio (after a pause / every 1.5 s): {sets}")
    ok(not back and (not states or states[-1] == 7003900), f"the window does not jump back to an older frequency (reads sent to the window: {states})")
    if stale:
        ok(st.get("stale_hits", 0) > 0, f"the mock really reported the old frequency after sending ({st.get('stale_hits', 0)} times)")
# radio clock: without the option — nothing; with --set-clock — once on connect, Hamlib format, computer UTC time
import datetime, re
for flag in ([], ["--set-clock", "--clock-mode", "utc"]):
    st["clock"] = []
    st["gets"] = 0
    r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", *flag, "--seconds", "3"], capture_output=True, text=True, timeout=60,
                       env={**os.environ, "LOG4WAVE_CLOCK_NOW": "1"})   # without waiting for the first second of a minute
    ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
    if not flag:
        ok(st["clock"] == [], f"without the option the radio clock is untouched ({st['clock']})")
        continue
    c = st["clock"]
    m = re.fullmatch(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)\.\d{3}\+00", c[0]) if len(c) == 1 else None
    dt = abs((datetime.datetime.strptime(m.group(1), "%Y-%m-%dT%H:%M:%S") - datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)).total_seconds()) if m else 999
    ok(m is not None and dt < 10, f"with the option: one \\set_clock in Hamlib format, computer UTC time ({c}, difference {dt:.1f} s)")
    ce = [e for e in ev if e.get("type") == "clock"]
    # local time: the argument carries the computer's zone offset (TZ=Europe/Warsaw → +01 in winter / +02 in summer)
    st["clock"] = []; st["gets"] = 0
    subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--set-clock", "--seconds", "3"], capture_output=True, text=True, timeout=60,
                   env={**os.environ, "LOG4WAVE_CLOCK_NOW": "1", "TZ": "Europe/Warsaw"})
    ok(len(st["clock"]) == 1 and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}\+0[12]", st["clock"][0]) is not None,
       f"\"local time\" mode: with the zone offset ({st['clock']})")
    ok(ce and ce[0].get("ok") and ce[0].get("verified") is True and st["gets"] >= 2,
       f"\"clock\" event: set and verified with \\get_clock (retried after RPRT -5; {ce and ce[0].get('read')})")
# power from the window: 25 W → \mW2power → L RFPOWER 0.250, and the next read shows 25 W
st["pwr"] = 0.5; st["pwr_sets"] = []
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--set-power", "25", "--seconds", "2"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pw = [e.get("power_w") for e in ev if e.get("type") == "state"]
# 25 W = 63.75 of 255 → level 64 (rounded up; wfweb truncates fraction × 255 — the radio showed 4 W instead of 5 W)
lv = int(float(st["pwr_sets"][0].split()[2]) * 255) if len(st["pwr_sets"]) == 1 else None
ok(lv == 64 and pw and round(pw[-1]) == 25, f"power 25 W → {st['pwr_sets']} (level after truncation {lv}), read sent to the window {pw}")
# transmit: half a second → T 1, T 0; without switching off — the limit (--ptt-max-s 5; minimum 5 s) switches it off
st["ptt"] = []
subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--ptt-ms", "500", "--seconds", "2"], capture_output=True, text=True, timeout=60)
p1 = st["ptt"]
ok([x[0] for x in p1] == ["T 1", "T 0"] and 0.3 < p1[1][1] - p1[0][1] < 1.5, f"transmit 0.5 s: {[(x[0], round(x[1] - p1[0][1], 2)) for x in p1]}")
# transmit state from the radio: the radio transmits without the logger (microphone, WSJT-X) → "state" event ptt_rig true, then false
st["radio_tx"] = True
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--seconds", "2"], capture_output=True, text=True, timeout=60)
on = [json.loads(l)["data"].get("ptt_rig") for l in r.stdout.splitlines() if l.startswith("{") and json.loads(l)["data"].get("type") == "state"]
st["radio_tx"] = False
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--seconds", "2"], capture_output=True, text=True, timeout=60)
off = [json.loads(l)["data"].get("ptt_rig") for l in r.stdout.splitlines() if l.startswith("{") and json.loads(l)["data"].get("type") == "state"]
ok(on and on[-1] is True and off and off[-1] is False, f"transmit state from the radio: transmitting {on[-1:]}, not transmitting {off[-1:]}")
st["ptt"] = []
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--ptt-ms", "0", "--ptt-max-s", "5", "--seconds", "8"], capture_output=True, text=True, timeout=60)
p2 = st["ptt"]
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pe = [(e.get("on"), e.get("reason")) for e in ev if e.get("type") == "ptt"]
ok([x[0] for x in p2] == ["T 1", "T 0"] and 4.5 < p2[1][1] - p2[0][1] < 6.5 and (False, "timeout") in pe,
   f"forgotten transmit — 5 s limit: {[(x[0], round(x[1] - p2[0][1], 1)) for x in p2]}, events {pe}")
# power: a switched-off radio is visible ("power" event), switching on → \set_powerstat 1 and then "on"
st["pwr_on"] = False; st["powerstat"] = []
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--powerstat", "1", "--seconds", "4"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pw = [(e.get("on"), e.get("pending")) for e in ev if e.get("type") == "power"]
ok(st["powerstat"] == ["\\set_powerstat 1"] and pw and pw[0] == (False, None) and (True, None) in pw,
   f"power: off is visible, then \\set_powerstat 1 → on ({st['powerstat']}, events {pw})")
# bands from the radio: \dump_state like wfweb — 18 TX ranges (40 m and 80 m in several regional variants; the general
# 0.03–74.8 MHz one skipped) in the "state" event;
# reads after it stay in sync (frequency and power as in the mock); rigctld without \dump_state — empty list, no error
st["freq"] = 7074000; st["asked"] = 7074000; st["pwr"] = 0.5
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--seconds", "2"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
sts = [e for e in ev if e.get("type") == "state"]
tx = sts[-1].get("tx_ranges") if sts else None
ok(tx and len(tx) == 18 and [70e6, 70.5e6] in tx and [135e3, 138e3] in tx and not any(b - a > 10e6 for a, b in tx),
   f"TX ranges from \\dump_state: {len(tx or [])} ({tx and tx[:3]} …)")
ok(sts and all(e["freq_hz"] == 7074000 and e["mode"] == "CW" and round(e["power_w"]) == 50 for e in sts),
   f"reads after \\dump_state stay in sync: {[(e['freq_hz'], e['mode'], e['power_w']) for e in sts][:3]}")
st["dump_state"] = False
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--seconds", "2"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
sts = [e for e in ev if e.get("type") == "state"]
ok(sts and sts[-1].get("tx_ranges") == [] and sts[-1]["freq_hz"] == 7074000, f"rigctld without \\dump_state — empty list, reading works ({sts and sts[-1].get('tx_ranges')})")
st["dump_state"] = True
# "Reconnect to the radio" (radio bar menu): the same settings, a new connection; while transmitting — first T 0
st["conns"] = 0
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--reconnect-ms", "700", "--seconds", "2"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
ok(st["conns"] == 2 and len([e for e in ev if e.get("type") == "state"]) >= 2 and not [e for e in ev if e.get("type") in ("lost", "off")],
   f"reconnect: a second connection, reads continue, no \"lost\" / \"off\" ({st['conns']} connections)")
st["conns"] = 0; st["ptt"] = []; st["ptt_on"] = False
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--ptt-ms", "0", "--reconnect-ms", "700", "--seconds", "2"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
pe = [(e.get("on"), e.get("reason")) for e in ev if e.get("type") == "ptt"]
ok([x[0] for x in st["ptt"]] == ["T 1", "T 0"] and (False, "config") in pe and st["conns"] == 2,
   f"reconnect while transmitting: T 0 first ({[x[0] for x in st['ptt']]}, events {pe}, {st['conns']} connections)")
# radio off, wfweb with the fix: F / T 1 refused with RPRT -20 — the connection stays, the change is dropped, the window
# learns that the radio is off ("power" off, refused); transmitting refused → "ptt" off with the reason rig_off
st.update({"rig_off": True, "rig_off_stale": True, "refused": [], "conns": 0, "ptt": [], "ptt_on": False, "pwr_on": True})
r = subprocess.run([LOGGER, "--cat", f"127.0.0.1:{PORT}", "--sweep", "3700000,100,5,25", "--ptt-ms", "0", "--seconds", "3"], capture_output=True, text=True, timeout=60)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
lost = [e for e in ev if e.get("type") == "lost"]
pw = [e for e in ev if e.get("type") == "power" and e.get("refused")]
pe = [(e.get("on"), e.get("reason")) for e in ev if e.get("type") == "ptt"]
ok(not lost and st["conns"] == 1, f"RPRT -20: the connection stays ({st['conns']} connection(s), lost: {[e.get('error') for e in lost]})")
ok(pw and pw[-1]["on"] is False and (False, "rig_off") in pe and "T 1" in st["refused"] and any(x.startswith("F ") for x in st["refused"]),
   f"RPRT -20: \"power\" off (refused), transmitting off with the reason rig_off (refused: {st['refused'][:4]}, ptt events {pe})")
ok(len(st["refused"]) <= 4, f"refused changes are dropped, not retried over and over ({len(st['refused'])} refused)")
st.update({"rig_off": False, "rig_off_stale": False})
st["stop"] = True
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
