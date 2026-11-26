#!/usr/bin/env python3
"""Test DX Clustra (krok 7) — całość przez program (`logger --dxc …`) z atrapą węzła DXSpider na porcie testowym.
Sprawdza: logowanie znakiem po zachęcie „login:”, polecenia po zalogowaniu, historię `sh/dx`, spoty na żywo (z dzwonkiem,
lokatorem, spotującym „-#”), sekwencje telnetu w strumieniu, zdarzenie zerwania połączenia.
"""
import json, os, socket, subprocess, sys, threading, time, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
PORT = 27300
fails = 0
got = {"call": None, "cmds": []}


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


def node():
    srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    srv.bind(("127.0.0.1", PORT)); srv.listen(1)
    c, _ = srv.accept()
    c.sendall(bytes([255, 251, 1]) + b"\r\nWelcome to TEST DXSpider\r\nlogin: ")
    f = c.makefile("rb")
    got["call"] = f.readline().decode().strip()
    c.sendall(f"Hello {got['call']}\r\n{got['call']} de TEST 23-Nov-2026 2100Z dxspider >\r\n".encode())
    def reader():   # wszystkie wiersze od klienta (polecenia po zalogowaniu, spot z okna) do zamknięcia połączenia
        try:
            for l in f:
                got["cmds"].append(l.decode().strip())
        except (OSError, ValueError):
            pass
    threading.Thread(target=reader, daemon=True).start()
    time.sleep(2)
    c.sendall(b"   14074.0  DL1ABC      23-Nov-2026 2034Z  FT8 -10 dB              <SP9XYZ>\r\n"
              b"    7012.5  SP9JMP      23-Nov-2026 2040Z  CW                      <OK1ABC-#>\r\n")
    time.sleep(0.3)
    c.sendall(b"DX de SQ5ABC:     3729.4  SQ8BWM       59 Dom tnx                  2101Z KO11\x07\r\n")
    c.sendall(b"To ALL de SP5XX: zawody w sobote\r\n")
    time.sleep(3)   # czas na spot wysłany z okna (--send po 3 s od startu)
    c.shutdown(socket.SHUT_RDWR)   # samo close() nie zamyka, póki wątek czytający trzyma plik gniazda
    c.close(); srv.close()


th = threading.Thread(target=node, daemon=True); th.start()
time.sleep(0.3)
r = subprocess.run([LOGGER, "--dxc", f"127.0.0.1:{PORT}", "--call", "sq8bwm", "--cmd", "sh/dx 30;set/nobeep", "--send", "DX 14025.0 TE5TXX test spota", "--seconds", "9"],
                   capture_output=True, text=True, timeout=30)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
spots = [e for e in ev if e["type"] == "spot"]
ok(any(e["type"] == "state" and e["connected"] for e in ev), "połączono (zdarzenie state)")
ok(got["call"] == "SQ8BWM", f"logowanie znakiem po „login:” (wielkie litery): {got['call']!r}")
ok(got["cmds"][:2] == ["sh/dx 30", "set/nobeep"], f"polecenia po zalogowaniu: {got['cmds'][:2]}")
ok("DX 14025.0 TE5TXX test spota" in got["cmds"] and any(e["type"] == "sent" and e["text"].startswith("DX 14025.0") for e in ev),
   f"spot z okna doszedł do serwera i zdarzenie „sent”: {got['cmds'][2:]}")
hist = [s for s in spots if not s["live"]]
ok(len(hist) == 2 and hist[0]["call"] == "DL1ABC" and hist[0]["date"] == "2026-11-23" and hist[1]["spotter"] == "OK1ABC",
   f"historia sh/dx (spotujący bez „-#”): {[(s['call'], s['spotter'], s['date'], s['time']) for s in hist]}")
live = [s for s in spots if s["live"]]
ok(len(live) == 1 and live[0]["call"] == "SQ8BWM" and live[0]["freq_khz"] == 3729.4 and live[0]["grid"] == "KO11" and live[0]["comment"] == "59 Dom tnx",
   f"spot na żywo: {live}")
ok(any(e["type"] == "line" and "zawody" in e["text"] for e in ev), "pozostałe wiersze serwera jako „line”")
ok(any(e["type"] == "lost" for e in ev), f"zerwanie połączenia zgłoszone: {[e for e in ev if e['type'] == 'lost']}")
print("NIEUDANE: %d" % fails if fails else "wszystko OK")
sys.exit(1 if fails else 0)
