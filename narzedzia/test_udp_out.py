#!/usr/bin/env python3
"""Test wysyłki łączności przez UDP (krok 6) — całość przez program, na kopii bazy, porty testowe 22060–22062 i 22380.
NIGDY 12060 (RadioDyplom Bridge / HamConnect): datagram na żywą usługę to prawdziwa łączność w logu akcji.

1) `logger --udp-send <uuid> --to …` — format ADIF (jak BBLogger → HamAward) i WSJT-X „Logged ADIF”; polskie litery
   i długość pól w znakach; wersja ASCII; znacznik `udp_sent_at`.
2) Łączność z WSJT-X (nasłuch) idzie dalej do celu UDP; cel = własny adres nasłuchu nie zapętla (własne datagramy pomijane).

Użycie: test_udp_out.py <baza loggera>   (tylko odczyt — test pracuje na kopii, konta z kopii usuwane)
"""
import json, os, re, socket, sqlite3, struct, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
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
    """Pola rekordu ADIF z długością w ZNAKACH (jak mostek: substr na tekście)."""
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
subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)   # migracja do bieżącego schematu
dst = sqlite3.connect(DB)
now = "2026-11-23T21:00:00.000Z"
dst.execute("""INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode, rst_sent, rst_rcvd,
               name, qth, comment, my_grid, tx_pwr, sync_state, source, created_at, updated_at, name_ascii, qth_ascii, comment_ascii)
               VALUES ('udp-1', 'SN0LPU', 'SQ8BWM', 'SP9JMP', '2026-11-23T20:15:07.000Z', '2026-11-23T20:16:00.000Z', 3.7294, '80m', 'SSB', 'LSB',
                       '59', '57', 'Łukasz', 'Łódź', 'Śląsk <ok>', 'KO11BB', 100, 'local', 'manual', ?1, ?1, 'Lukasz', 'Lodz', 'Slask <ok>')""".replace('?1', '?'), [now] * 2)
dst.commit()
dst.close()
subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)

print("1) wysyłka zapisanej łączności:")
ra, rw = rx(P_ADIF), rx(P_WSJTX)
r = subprocess.run([LOGGER, "--udp-send", "udp-1", "--to", f"127.0.0.1:{P_ADIF}", "--db", DB], capture_output=True, text=True)
res = [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]
ok(res and res[0]["sent"] and res[0]["sent"][0]["ok"], f"wynik: {res}")
d, _ = ra.recvfrom(65536)
t = d.decode("utf-8")
f = adif_fields(t)
ok(t.startswith("<CALL:6>SP9JMP ") and t.rstrip().endswith("<EOR>"), "goły rekord ADIF z <EOR> (mostek: dekoder ADIF po „<nazwa:długość>”)")
ok(f.get("STATION_CALLSIGN") == "SN0LPU" and f.get("OPERATOR") == "SQ8BWM", f"stacja i operator: {f.get('STATION_CALLSIGN')} / {f.get('OPERATOR')}")
ok((f.get("QSO_DATE"), f.get("TIME_ON"), f.get("BAND"), f.get("MODE"), f.get("SUBMODE"), f.get("FREQ")) == ("20261123", "201507", "80m", "SSB", "LSB", "3.7294"),
   f"data, czas co do sekundy, pasmo, emisja, częstotliwość: {[f.get(k) for k in ('QSO_DATE', 'TIME_ON', 'BAND', 'MODE', 'SUBMODE', 'FREQ')]}")
ok(f.get("NAME") == "Łukasz" and f.get("QTH") == "Łódź" and f.get("COMMENT") == "Śląsk <ok>",
   f"polskie litery, długość w znakach, „<” w treści nie psuje odczytu: {f.get('NAME')}, {f.get('QTH')}, {f.get('COMMENT')}")
c = sqlite3.connect(DB)
ok(c.execute("SELECT udp_sent_at FROM qso WHERE uuid='udp-1'").fetchone()[0] is not None, "znacznik „wysłano UDP” w bazie")
subprocess.run([LOGGER, "--udp-send", "udp-1", "--to", f"127.0.0.1:{P_WSJTX}", "--udp-format", "wsjtx", "--ascii", "--db", DB], capture_output=True, text=True)
d, _ = rw.recvfrom(65536)
magic, schema, kind = struct.unpack(">III", d[:12])
n = struct.unpack(">I", d[12:16])[0]
ident = d[16:16 + n].decode()
m = struct.unpack(">I", d[16 + n:20 + n])[0]
body = d[20 + n:20 + n + m].decode()
fw = adif_fields(body)
ok((magic, kind) == (0xADBCCBDA, 12) and ident == "Log4Wave" and "<EOH>" in body, f"WSJT-X Logged ADIF: typ {kind}, id „{ident}”")
ok(fw.get("NAME") == "Lukasz" and fw.get("QTH") == "Lodz" and fw.get("CALL") == "SP9JMP", f"wersja ASCII: {fw.get('NAME')}, {fw.get('QTH')}")
r = subprocess.run([LOGGER, "--udp-send", "brak-takiej", "--to", f"127.0.0.1:{P_ADIF}", "--db", DB], capture_output=True, text=True)
ok(r.returncode == 0 and '"sent":[]' in r.stdout.replace(" ", ""), "łączność, której nie ma — nic nie wysłane, bez błędu")

print("2) łączność z WSJT-X: domyślnie nie idzie dalej; z opcją „też z WSJT-X” — idzie, bez pętli:")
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
ok(d is None and not udp and len(added) == 1, f"bez „też z WSJT-X”: zapisana ({len(added)}), dalej NIE wysłana (datagram: {d is not None}, zdarzenia: {udp})")
d, udp, added = wsjtx_qso("TE5TUO", "2035", "--udp-from-udp")
ff = {}
if d:
    n = struct.unpack(">I", d[12:16])[0]
    m = struct.unpack(">I", d[16 + n:20 + n])[0]
    ff = adif_fields(d[20 + n:20 + n + m].decode())
ok(ff.get("CALL") == "TE5TUO" and ff.get("STATION_CALLSIGN") == "SQ8BWM" and ff.get("OPERATOR") == "SQ8BWM", f"z opcją: przekazana dalej {ff.get('CALL')} {ff.get('STATION_CALLSIGN')}/{ff.get('OPERATOR')}")
ok(len(udp) == 1 and len(udp[0]["sent"]) == 2 and all(x["ok"] for x in udp[0]["sent"]), f"zdarzenie „udp” do okna: {udp}")
ok(c.execute("SELECT count(*) FROM qso WHERE call='TE5TUO'").fetchone()[0] == 1, "cel = własny adres nasłuchu: łączność raz (własny datagram pominięty)")
print(f"katalog {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
