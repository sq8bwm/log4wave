#!/usr/bin/env python3
"""DX Cluster test — end to end through the program (`logger --dxc …`) with a mock DXSpider node on a test port.
Checks: login with the callsign after the "login:" prompt, commands after login, `sh/dx` history, live spots (with a bell,
a locator, a "-#" spotter), telnet sequences in the stream, the connection-lost event.
"""
import json, os, socket, subprocess, sys, threading, time, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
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
    def reader():   # every line from the client (commands after login, spot from the window) until the connection closes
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
    time.sleep(3)   # time for the spot sent from the window (--send 3 s after start)
    c.shutdown(socket.SHUT_RDWR)   # close() alone does not close while the reader thread holds the socket file
    c.close(); srv.close()


th = threading.Thread(target=node, daemon=True); th.start()
time.sleep(0.3)
r = subprocess.run([LOGGER, "--dxc", f"127.0.0.1:{PORT}", "--call", "sq8bwm", "--cmd", "sh/dx 30;set/nobeep", "--send", "DX 14025.0 TE5TXX test spota", "--seconds", "9"],
                   capture_output=True, text=True, timeout=30)
ev = [json.loads(l)["data"] for l in r.stdout.splitlines() if l.startswith("{")]
spots = [e for e in ev if e["type"] == "spot"]
ok(any(e["type"] == "state" and e["connected"] for e in ev), "connected (state event)")
ok(got["call"] == "SQ8BWM", f"login with the callsign after \"login:\" (upper case): {got['call']!r}")
ok(got["cmds"][:2] == ["sh/dx 30", "set/nobeep"], f"commands after login: {got['cmds'][:2]}")
ok("DX 14025.0 TE5TXX test spota" in got["cmds"] and any(e["type"] == "sent" and e["text"].startswith("DX 14025.0") for e in ev),
   f"spot from the window reached the server and a \"sent\" event: {got['cmds'][2:]}")
hist = [s for s in spots if not s["live"]]
ok(len(hist) == 2 and hist[0]["call"] == "DL1ABC" and hist[0]["date"] == "2026-11-23" and hist[1]["spotter"] == "OK1ABC",
   f"sh/dx history (spotter without \"-#\"): {[(s['call'], s['spotter'], s['date'], s['time']) for s in hist]}")
live = [s for s in spots if s["live"]]
ok(len(live) == 1 and live[0]["call"] == "SQ8BWM" and live[0]["freq_khz"] == 3729.4 and live[0]["grid"] == "KO11" and live[0]["comment"] == "59 Dom tnx",
   f"live spot: {live}")
ok(any(e["type"] == "line" and "zawody" in e["text"] for e in ev), "other server lines as \"line\"")
ok(any(e["type"] == "lost" for e in ev), f"connection loss reported: {[e for e in ev if e['type'] == 'lost']}")
print("FAILED: %d" % fails if fails else "all OK")
sys.exit(1 if fails else 0)
