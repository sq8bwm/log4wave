#!/usr/bin/env python3
"""WSJT-X listener test — end to end through the program: `logger --udp-listen … --seconds N` on a copy of the database,
datagrams in the WSJT-X NetworkMessage format (QDataStream) sent by this script. Test ports 22390 (multicast 224.0.0.222)
and 22380 (127.0.0.1) — not the real 2239/2238 and never 12060 (RadioDyplom Bridge / HamConnect).

Usage: test_wsjtx_udp.py <logger database>   (read only — the test works on a copy, accounts are removed from the copy)
"""
import json, os, socket, sqlite3, struct, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
MCAST, MPORT, UPORT = "224.0.0.222", 22390, 22380
T = tempfile.mkdtemp(prefix="logger-test-wsjtx.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


def qs(s):
    b = s.encode()
    return struct.pack(">I", len(b)) + b


def msg(kind, ident, body=b""):
    return struct.pack(">III", 0xADBCCBDA, 3, kind) + qs(ident) + body


def qdt(y, mo, d, h, mi, s):
    import datetime
    jd = (datetime.date(y, mo, d) - datetime.date(1970, 1, 1)).days + 2440588
    return struct.pack(">QIB", jd, ((h * 60 + mi) * 60 + s) * 1000, 1)


def heartbeat(ident):
    return msg(0, ident, struct.pack(">I", 3) + qs("2.7.0") + qs("abc"))


def status(ident, dial, mode, de, tx=False):
    return msg(1, ident, struct.pack(">Q", dial) + qs(mode) + qs("") + qs("") + qs(mode) + struct.pack(">???II", False, tx, False, 1000, 1000)
               + qs(de) + qs(HOME6) + qs("") + struct.pack(">?", False) + qs("") + struct.pack(">?BII", False, 0, 0, 15) + qs("Default") + qs(""))


def logged5(ident, call, on, off, freq, mode, rs, rr, my, grid="JO01"):
    return msg(5, ident, qdt(*off) + qs(call) + qs(grid) + struct.pack(">Q", freq) + qs(mode) + qs(rs) + qs(rr) + qs("50") + qs("") + qs("")
               + qdt(*on) + qs(my) + qs(my) + qs(HOME6) + qs("") + qs("") + qs(""))


def adif12(ident, fields):
    rec = "".join(f"<{k}:{len(v)}>{v} " for k, v in fields.items())
    return msg(12, ident, qs(f"<adif_ver:5>3.1.0\n<programid:6>WSJT-X\n<EOH>\n{rec}<eor>"))


src = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
HOME = (src.execute("SELECT upper(grid) FROM location WHERE callsign = 'SQ8BWM' AND active = 1").fetchone() or [""])[0]   # home locator from the sample database
HOME6 = HOME[:6]
dst = sqlite3.connect(DB)
src.backup(dst)
src.close()
dst.executescript("UPDATE location SET account_id=NULL, wavelog_station_id=NULL; UPDATE qso SET wavelog_id=NULL, wavelog_account_id=NULL; DELETE FROM account;")
dst.commit()
dst.close()
subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)   # migrate before the listener starts
before = sqlite3.connect(DB).execute("SELECT count(*) FROM qso").fetchone()[0]

# a second group listener (like GridTracker) — before the logger, with SO_REUSEADDR
gt = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
gt.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
gt.bind(("", MPORT))
gt.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, socket.inet_aton(MCAST) + socket.inet_aton("0.0.0.0"))
gt.settimeout(0.2)

lg = subprocess.Popen([LOGGER, "--udp-listen", f"{MCAST}:{MPORT},127.0.0.1:{UPORT},127.0.0.1:{UPORT}", "--seconds", "12", "--db", DB],
                      stdout=subprocess.PIPE, stderr=open(os.path.join(T, "logger.err"), "w"), text=True)
time.sleep(1.5)
tx = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
tx.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_TTL, 1)
tx.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_LOOP, 1)
M, U = (MCAST, MPORT), ("127.0.0.1", UPORT)
BWM, BWA = "WSJT-X - SQ8BWM", "WSJT-X - SQ8BWA"
tx.sendto(heartbeat(BWM), M)
tx.sendto(status(BWM, 14074000, "FT8", "SQ8BWM"), M)
# 1) QSO Logged + Logged ADIF of the same QSO → one QSO (from ADIF)
tx.sendto(logged5(BWM, "TE5TWA", (2026, 11, 23, 10, 15, 0), (2026, 11, 23, 10, 16, 15), 14075123, "FT8", "-10", "-12", "SQ8BWM"), M)
tx.sendto(adif12(BWM, {"call": "TE5TWA", "gridsquare": "JO01", "mode": "FT8", "rst_sent": "-10", "rst_rcvd": "-12", "qso_date": "20261123",
                       "time_on": "101500", "qso_date_off": "20261123", "time_off": "101615", "band": "20m", "freq": "14.075123",
                       "station_callsign": "SQ8BWM", "my_gridsquare": HOME6, "tx_pwr": "50", "comment": "Łódź FT8", "prop_mode": "F2"}), M)
# 2) SQ8BWA through the unicast address, FT4 (→ MFSK/FT4)
tx.sendto(adif12(BWA, {"call": "TE5TWB", "mode": "FT4", "rst_sent": "+02", "rst_rcvd": "-05", "qso_date": "20261123", "time_on": "102000",
                       "time_off": "102030", "band": "40m", "freq": "7.047500", "station_callsign": "SQ8BWA", "my_gridsquare": HOME6}), U)
# 3) ADIF without STATION_CALLSIGN — callsign from the instance's "Status"
tx.sendto(adif12(BWM, {"call": "TE5TWD", "mode": "FT8", "qso_date": "20261123", "time_on": "103000", "time_off": "103100",
                       "freq": "14.074600", "rst_sent": "-01", "rst_rcvd": "-03"}), M)
# 6) the program's locator differs from the active location (MSHV left on KO01 after operating elsewhere) → the active
#    location (HOME), not a match by locator (KO01XH = a POTA activation); a warning in the event
tx.sendto(adif12(BWM, {"call": "TE5TWE", "mode": "FT8", "qso_date": "20261123", "time_on": "104500", "time_off": "104600", "band": "20m",
                       "freq": "14.074700", "rst_sent": "-02", "rst_rcvd": "-04", "station_callsign": "SQ8BWM", "my_gridsquare": "KO01"}), M)
# 4) QSO Logged alone (no ADIF — another program) → saved after 1.5 s
tx.sendto(logged5("JTDX", "TE5TWC", (2026, 11, 23, 10, 40, 0), (2026, 11, 23, 10, 41, 0), 7074500, "FT8", "-07", "-09", "SQ8BWM"), M)
time.sleep(0.5)
# 5) the same ADIF again → duplicate
tx.sendto(adif12(BWM, {"call": "TE5TWA", "mode": "FT8", "qso_date": "20261123", "time_on": "101500", "band": "20m", "freq": "14.075123",
                       "station_callsign": "SQ8BWM"}), M)
out, _ = lg.communicate(timeout=30)
events = [json.loads(l) for l in out.splitlines() if l.startswith("{")]
gt_got = 0
try:
    while True:
        gt.recv(65536)
        gt_got += 1
except socket.timeout:
    pass

print(f"directory {T}")
print("listener:")
listen = [e["data"] for e in events if e["event"] == "wsjtx" and e["data"]["type"] == "listen"]
okl = [l for l in listen if l["ok"]]
bad = [l for l in listen if not l["ok"]]
ok(len(okl) == 2 and {l["listener"] for l in okl} == {f"{MCAST}:{MPORT}", f"127.0.0.1:{UPORT}"}, f"multicast and unicast address: {[l['listener'] for l in okl]}")
ok(len(bad) == 1 and "zajęty" in (bad[0]["error"] or ""), f"a second listener on the same port is reported: {bad[0]['error'] if bad else '—'}")
ok(gt_got >= 6, f"a second group listener (like GridTracker) gets the same datagrams: {gt_got}")
seen = [e["data"] for e in events if e["event"] == "wsjtx" and e["data"]["type"] == "seen"]
ok(any(s["id"] == BWM and s["de"] == "SQ8BWM" and s["mode"] == "FT8" and s["dial_hz"] == 14074000 for s in seen), "Status: instance, callsign, mode, frequency")
print("QSOs:")
added = [e["data"]["qso"] for e in events if e["event"] == "qso"]
calls = sorted(q["callsign"] for q in added)
ok(calls == ["TE5TWA", "TE5TWB", "TE5TWC", "TE5TWD", "TE5TWE"], f"\"qso added\" events: {calls} (TE5TWA once, despite QSO Logged + ADIF)")
logged = [e["data"] for e in events if e["event"] == "wsjtx" and e["data"]["type"] == "logged"]
ok(sum(1 for l in logged if l["duplicate"]) == 1, "repeated ADIF TE5TWA → duplicate, skipped")
c = sqlite3.connect(DB)
rows = {r[0]: r for r in c.execute(
    """SELECT q.call, q.station_callsign, q.band, q.mode, coalesce(q.submode,''), q.freq_mhz, q.rst_sent, q.rst_rcvd, q.source, q.sync_state,
              coalesce(l.grid,''), q.my_grid, q.comment, q.comment_ascii, q.adif_extra, q.start_utc, q.end_utc, q.tx_pwr
       FROM qso q LEFT JOIN location l ON l.id = (SELECT id FROM location WHERE callsign = q.station_callsign AND grid = q.my_grid LIMIT 1)
       WHERE q.call LIKE 'TE5TW%'""")}
ok(c.execute("SELECT count(*) FROM qso").fetchone()[0] == before + 5, "exactly 5 new QSOs in the database")
a = rows["TE5TWA"]
ok(a[1:5] == ("SQ8BWM", "20m", "FT8", "") and abs(a[5] - 14.075123) < 1e-9 and a[6:8] == ("-10", "-12"), f"TE5TWA: {a[1:8]}")
ok(a[8:10] == ("wsjtx", "local") and a[11] == HOME, f"TE5TWA: source {a[8]}, state {a[9]} (will go to Wavelog), my locator from the location {a[11]}")
ok(a[12] == "Łódź FT8" and a[13] == "Lodz FT8" and json.loads(a[14]).get("prop_mode") == "F2" and a[17] == 50, "TE5TWA: comment with Polish letters + ASCII, PROP_MODE in adif_extra, power")
ok(a[15] == "2026-11-23T10:15:00.000Z" and a[16] == "2026-11-23T10:16:15.000Z", f"TE5TWA: time {a[15]} – {a[16]}")
b = rows["TE5TWB"]
ok(b[1:5] == ("SQ8BWA", "40m", "MFSK", "FT4"), f"TE5TWB (SQ8BWA, unicast address): {b[1:5]}")
d = rows["TE5TWD"]
ok(d[1] == "SQ8BWM" and d[2] == "20m", f"TE5TWD without STATION_CALLSIGN: callsign from Status → {d[1]}, band from frequency {d[2]}")
cc = rows["TE5TWC"]
ok(cc[1:4] == ("SQ8BWM", "40m", "FT8") and abs(cc[5] - 7.0745) < 1e-9, f"TE5TWC from QSO Logged alone: {cc[1:6]}")
e = rows["TE5TWE"]
ok(e[11] == HOME and e[12] is None and json.loads(e[14] or "{}").get("app_logger_program_grid") == "KO01",
   f"TE5TWE with KO01 in the program: saved in the active location ({e[11]}), not in KO01XH (POTA); KO01 kept for reference in adif_extra")
pota = c.execute("SELECT coalesce(my_pota_ref,'') FROM qso WHERE call='TE5TWE'").fetchone()[0]
ok(pota == "", f"TE5TWE without a POTA activation reference: {pota!r}")
gl = [l for l in logged if l.get("call") == "TE5TWE"]
ok(gl and gl[0].get("grid") and gl[0]["grid"]["program"] == "KO01" and gl[0]["grid"]["location"] == HOME, f"warning in the event: {gl and gl[0].get('grid')}")
ok(all(not l.get("grid") for l in logged if l.get("call") in ("TE5TWA", "TE5TWB")), "matching locator (6 characters of the location) — no warning")
ui = c.execute("SELECT count(*) FROM qso WHERE call LIKE 'TE5TW%' AND source='wsjtx'").fetchone()[0]
print(f"directory with the database: {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
