#!/usr/bin/env python3
"""Test of sending QSOs over UDP — end to end through the program, on a copy of the database, test ports 22060–22062 and
22380. NEVER 12060 (RadioDyplom Bridge / HamConnect): a datagram to the live service is a real QSO in the award log.

1) `logger --udp-send <uuid> --to …` — ADIF format (like BBLogger → HamAward) and WSJT-X "Logged ADIF"; Polish letters
   and field lengths in characters; ASCII version; the `udp_sent_at` marker.
2) A QSO from WSJT-X (listener) is forwarded to the UDP target; target = our own listen address does not loop (own
   datagrams are skipped).

Usage: test_udp_out.py <logger database>   (read only — the test works on a copy, accounts are removed from the copy)
"""
import json, os, re, socket, sqlite3, struct, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-udpout.")
DB = os.path.join(T, "log.sqlite")
P_ADIF, P_WSJTX, P_FWD, P_LISTEN = 22060, 22061, 22062, 22380
assert 12060 not in (P_ADIF, P_WSJTX, P_FWD, P_LISTEN)
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


def rx(port):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.bind(("127.0.0.1", port))
    s.settimeout(3)
    return s


def adif_fields(text):
    """ADIF record fields with lengths in CHARACTERS (like the bridge: substr on text)."""
    out, i = {}, 0
    while True:
        m = re.compile(r"<([A-Za-z0-9_]+):(\d+)(?::[A-Za-z])?>").search(text, i)
        if not m:
            return out
        n = int(m.group(2))
        out[m.group(1).upper()] = text[m.end():m.end() + n]
        i = m.end() + n


def qs(s):
    b = s.encode()
    return struct.pack(">I", len(b)) + b


src = sqlite3.connect(f"file:{sys.argv[1]}?mode=ro", uri=True)
dst = sqlite3.connect(DB)
src.backup(dst)
src.close()
dst.executescript("UPDATE location SET account_id=NULL, wavelog_station_id=NULL; UPDATE qso SET wavelog_id=NULL, wavelog_account_id=NULL; DELETE FROM account;")
dst.commit()
dst.close()
subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)   # migrate to the current schema
dst = sqlite3.connect(DB)
now = "2026-11-23T21:00:00.000Z"
dst.execute("""INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode, rst_sent, rst_rcvd,
               name, qth, comment, my_grid, tx_pwr, sync_state, source, created_at, updated_at, name_ascii, qth_ascii, comment_ascii)
               VALUES ('udp-1', 'SN0LPU', 'SQ8BWM', 'SP9JMP', '2026-11-23T20:15:07.000Z', '2026-11-23T20:16:00.000Z', 3.7294, '80m', 'SSB', 'LSB',
                       '59', '57', 'Łukasz', 'Łódź', 'Śląsk <ok>', 'KO11BB', 100, 'local', 'manual', ?1, ?1, 'Lukasz', 'Lodz', 'Slask <ok>')""".replace('?1', '?'), [now] * 2)
dst.commit()
dst.close()
subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)

print("1) sending a saved QSO:")
ra, rw = rx(P_ADIF), rx(P_WSJTX)
r = subprocess.run([LOGGER, "--udp-send", "udp-1", "--to", f"127.0.0.1:{P_ADIF}", "--db", DB], capture_output=True, text=True)
res = [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
ok(res and res[0]["sent"] and res[0]["sent"][0]["ok"], f"result: {res}")
d, _ = ra.recvfrom(65536)
t = d.decode("utf-8")
f = adif_fields(t)
ok(t.startswith("<CALL:6>SP9JMP ") and t.rstrip().endswith("<EOR>"), "bare ADIF record with <EOR> (bridge: ADIF decoder on \"<name:length>\")")
ok(f.get("STATION_CALLSIGN") == "SN0LPU" and f.get("OPERATOR") == "SQ8BWM", f"station and operator: {f.get('STATION_CALLSIGN')} / {f.get('OPERATOR')}")
ok((f.get("QSO_DATE"), f.get("TIME_ON"), f.get("BAND"), f.get("MODE"), f.get("SUBMODE"), f.get("FREQ")) == ("20261123", "201507", "80m", "SSB", "LSB", "3.7294"),
   f"date, time to the second, band, mode, frequency: {[f.get(k) for k in ('QSO_DATE', 'TIME_ON', 'BAND', 'MODE', 'SUBMODE', 'FREQ')]}")
ok(f.get("NAME") == "Łukasz" and f.get("QTH") == "Łódź" and f.get("COMMENT") == "Śląsk <ok>",
   f"Polish letters, length in characters, \"<\" in the text does not break parsing: {f.get('NAME')}, {f.get('QTH')}, {f.get('COMMENT')}")
c = sqlite3.connect(DB)
ok(c.execute("SELECT udp_sent_at FROM qso WHERE uuid='udp-1'").fetchone()[0] is not None, "\"sent over UDP\" marker in the database")
subprocess.run([LOGGER, "--udp-send", "udp-1", "--to", f"127.0.0.1:{P_WSJTX}", "--udp-format", "wsjtx", "--ascii", "--db", DB], capture_output=True, text=True)
d, _ = rw.recvfrom(65536)
magic, schema, kind = struct.unpack(">III", d[:12])
n = struct.unpack(">I", d[12:16])[0]
ident = d[16:16 + n].decode()
m = struct.unpack(">I", d[16 + n:20 + n])[0]
body = d[20 + n:20 + n + m].decode()
fw = adif_fields(body)
ok((magic, kind) == (0xADBCCBDA, 12) and ident == "Log4Wave" and "<EOH>" in body, f"WSJT-X Logged ADIF: type {kind}, id \"{ident}\"")
ok(fw.get("NAME") == "Lukasz" and fw.get("QTH") == "Lodz" and fw.get("CALL") == "SP9JMP", f"ASCII version: {fw.get('NAME')}, {fw.get('QTH')}")
r = subprocess.run([LOGGER, "--udp-send", "no-such-uuid", "--to", f"127.0.0.1:{P_ADIF}", "--db", DB], capture_output=True, text=True)
ok(r.returncode == 0 and '"sent":[]' in r.stdout.replace(" ", ""), "a QSO that does not exist — nothing sent, no error")

print("2) QSO from WSJT-X: not forwarded by default; with the \"also from WSJT-X\" option — forwarded, without a loop:")
rf = rx(P_FWD)
tx = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)


def wsjtx_qso(call, hhmm, *flags):
    lg = subprocess.Popen([LOGGER, "--udp-listen", f"127.0.0.1:{P_LISTEN}", "--udp-out", f"127.0.0.1:{P_FWD},127.0.0.1:{P_LISTEN}", "--udp-format", "wsjtx",
                           *flags, "--seconds", "5", "--db", DB], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    time.sleep(1.2)
    rec = "".join(f"<{k}:{len(v)}>{v} " for k, v in {"call": call, "mode": "FT8", "qso_date": "20261123", "time_on": hhmm + "00", "time_off": hhmm + "45",
                                                      "band": "20m", "freq": "14.074500", "rst_sent": "-05", "rst_rcvd": "-07", "station_callsign": "SQ8BWM",
                                                      "my_gridsquare": "KO11BB"}.items())
    tx.sendto(struct.pack(">III", 0xADBCCBDA, 3, 12) + qs("WSJT-X - SQ8BWM") + qs(f"<adif_ver:5>3.1.0\n<EOH>\n{rec}<eor>"), ("127.0.0.1", P_LISTEN))
    try:
        d, _ = rf.recvfrom(65536)
    except socket.timeout:
        d = None
    out, _ = lg.communicate(timeout=20)
    ev = [json.loads(l) for l in out.splitlines() if l.startswith("{")]
    return d, [e["data"] for e in ev if e["event"] == "udp"], [e["data"] for e in ev if e["event"] == "qso"]


d, udp, added = wsjtx_qso("TE5TUN", "2030")
ok(d is None and not udp and len(added) == 1, f"without \"also from WSJT-X\": saved ({len(added)}), NOT forwarded (datagram: {d is not None}, events: {udp})")
d, udp, added = wsjtx_qso("TE5TUO", "2035", "--udp-from-udp")
ff = {}
if d:
    n = struct.unpack(">I", d[12:16])[0]
    m = struct.unpack(">I", d[16 + n:20 + n])[0]
    ff = adif_fields(d[20 + n:20 + n + m].decode())
ok(ff.get("CALL") == "TE5TUO" and ff.get("STATION_CALLSIGN") == "SQ8BWM" and ff.get("OPERATOR") == "SQ8BWM", f"with the option: forwarded {ff.get('CALL')} {ff.get('STATION_CALLSIGN')}/{ff.get('OPERATOR')}")
ok(len(udp) == 1 and len(udp[0]["sent"]) == 2 and all(x["ok"] for x in udp[0]["sent"]), f"\"udp\" event to the window: {udp}")
ok(c.execute("SELECT count(*) FROM qso WHERE call='TE5TUO'").fetchone()[0] == 1, "target = own listen address: the QSO once (own datagram skipped)")
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
