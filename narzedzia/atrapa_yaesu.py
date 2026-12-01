#!/usr/bin/env python3
"""Atrapa radia Yaesu (CAT „newcat”: FTDX10, FT-991A, FTX-1) na wirtualnym porcie szeregowym — do testów źródła CAT
„radio przez USB” bez radia (1.12.2026, Marek: SP8X testuje w czwartek FTDX10 / FTX-1 / FT-991A; u nas tylko IC-7300
za wfweb). Para pseudoterminali (os.openpty): atrapa trzyma stronę główną, rigctld (Hamlib, prawdziwy sterownik Yaesu)
otwiera drugą jak port szeregowy — np. `log4wave --cat … --rig 1042:/dev/pts/7:38400`.

Użycie: atrapa_yaesu.py [--model ftdx10|ft991a|ftx1] [--log plik] [--link /ścieżka]
  Wypisuje w pierwszym wierszu ścieżkę portu (stdout), potem działa do zakończenia. --link: dowiązanie do portu
  (stała nazwa w testach). Stan radia: dwa VFO, emisja, moc, nadawanie; nieznane polecenia — „?;” (jak radio) i wpis do
  dziennika (--log), żeby było widać, czego sterownik potrzebuje.

Protokół (instrukcje CAT Yaesu): polecenie = 2 litery + parametry + „;”. Odczyt: same litery (czasem z parametrem P1),
odpowiedź: litery + wartość + „;”. Zapis: litery + wartość + „;”, bez odpowiedzi.
"""
import argparse, os, sys, termios, tty, time

ap = argparse.ArgumentParser()
ap.add_argument("--model", default="ftdx10", choices=["ftdx10", "ft991a", "ftx1"])
ap.add_argument("--log")
ap.add_argument("--link")
ap.add_argument("--head", default="spa1", choices=["spa1", "field"], help="FTX-1: głowica Optima / SPA-1 (5–100 W) albo Field (0,5–10 W)")
a = ap.parse_args()

# identyfikatory z instrukcji CAT (odpowiedź na „ID;”)
IDS = {"ftdx10": "0761", "ft991a": "0670", "ftx1": "0840"}
# kody emisji MD (newcat): 1 LSB, 2 USB, 3 CW-U, 4 FM, 5 AM, 6 RTTY-L, 7 CW-L, 8 DATA-L, 9 RTTY-U, A DATA-FM, B FM-N,
# C DATA-U, D AM-N, E PSK, F DATA-FM-N
st = {"FA": 14074000, "FB": 7074000, "MD": "C", "PC": 50, "TX": 0, "VS": 0, "FT": 0, "PS": 1, "AI": 0, "SH": "000",
      "NA": 0, "RA": "00", "PA": "00", "AG": 128, "RG": 255, "SQ": 0, "MG": 50, "BS": "05", "KS": 20, "SC": 0}
MD_SUB = {"1": "C"}          # emisja drugiego odbiornika / VFO (MD1)
EX = {}                      # menu (EX + numer + wartość); nieznany numer — „0”
RF = {"0": "1", "1": "1"}    # filtr dachowy (roofing) głównego i drugiego odbiornika
if a.model == "ftx1" and a.head == "field":
    st["PC"] = 5
logf = open(a.log, "a") if a.log else None
def log(s):
    if logf:
        logf.write(f"{time.strftime('%H:%M:%S')} {s}\n"); logf.flush()

master, slave = os.openpty()
tty.setraw(master)
path = os.ttyname(slave)
if a.link:
    try: os.unlink(a.link)
    except FileNotFoundError: pass
    os.symlink(path, a.link)
print(a.link or path, flush=True)

def answer(cmd):
    """Odpowiedź na jedno polecenie (bez „;”) albo None (zapis — radio nie odpowiada)."""
    c, arg = cmd[:2], cmd[2:]
    if c == "ID" and not arg: return f"ID{IDS[a.model]};"
    if c in ("FA", "FB"):
        if not arg: return f"{c}{st[c]:09d};"
        st[c] = int(arg); return None
    if c == "MD":
        # MD + P1 (0 — główny, 1 — drugi) [+ emisja]; samo „MD1” to ODCZYT drugiego, nie zapis LSB
        if arg in ("0", ""): return f"MD0{st['MD']};"
        if arg == "1": return f"MD1{MD_SUB['1']};"
        if arg[0] == "1": MD_SUB["1"] = arg[-1]
        else: st["MD"] = arg[-1]
        return None
    if c == "EX":
        # menu: numer 6 cyfr (FTDX10, FTX-1) albo 3 (FT-991A); odczyt — sam numer, zapis — numer + wartość
        n = 6 if a.model != "ft991a" else 3
        if len(arg) == n: return f"EX{arg}{EX.get(arg, '0')};"
        EX[arg[:n]] = arg[n:]; return None
    if c == "RF":
        if len(arg) == 1: return f"RF{arg}{RF.get(arg, '1')};"
        RF[arg[0]] = arg[1:]; return None
    if c == "KS":
        if not arg: return f"KS{st['KS']:03d};"
        st["KS"] = int(arg); return None
    if c == "PC":
        # FTX-1: PC + P1 (1 — głowica Field, 0,5–10 W, bywa ułamek „PC10.5”; 2 — SPA-1 / Optima, 5–100 W) + waty
        if a.model == "ftx1":
            if not arg:
                return f"PC1{st['PC']:.1f};" if a.head == "field" and st["PC"] != int(st["PC"]) else f"PC{1 if a.head == 'field' else 2}{int(st['PC']):03d};"
            st["PC"] = float(arg[1:]); return None
        if not arg: return f"PC{st['PC']:03d};"
        st["PC"] = int(arg); return None
    if c == "TX":
        if not arg: return f"TX{st['TX']};"
        st["TX"] = int(arg); return None
    if c in ("VS", "FT", "PS", "AI", "NA"):
        if not arg or (c == "NA" and arg == "0"): return f"{c}{'0' if c == 'NA' else ''}{st[c]};"
        st[c] = int(arg[-1]); return None
    if c == "IF" and not arg:
        # IF: P1 kanał pamięci (3), P2 częstotliwość (9), P3 clarifier (+0000), P4 RX clar, P5 TX clar, P6 emisja, P7 VFO/MEM,
        # P8 CTCSS, P9 0, P10 shift
        return f"IF001{st['FA']:09d}+000000{st['MD']}00000;"
    if c == "OI" and not arg:
        return f"OI001{st['FB']:09d}+000000{st['MD']}00000;"
    if c == "SH":
        if arg in ("0", ""): return f"SH0{st['SH']};"
        st["SH"] = arg[1:]; return None
    if c in ("RA", "PA"):
        if arg in ("0", ""): return f"{c}0{st[c]};"
        st[c] = arg[1:]; return None
    if c in ("AG", "RG"):
        if arg in ("0", ""): return f"{c}0{st[c]:03d};"
        st[c] = int(arg[1:]); return None
    if c == "SM" and arg == "0": return "SM0100;"
    if c == "RM" and arg: return f"RM{arg}000;"
    if c == "BS" and arg:   # wybór pasma: radio przechodzi na ostatnią częstotliwość pasma (tu: bez zmiany), bez odpowiedzi
        return None
    # nieznane: odczyt (same litery albo litery + jedna cyfra P1) — „?;” jak radio; zapis (z wartością) — radio milczy
    return "?;" if len(arg) <= 1 else None

buf = b""
log(f"start {a.model} {path}")
while True:
    try:
        b = os.read(master, 256)
    except OSError:
        time.sleep(0.05); continue
    if not b:
        time.sleep(0.02); continue
    buf += b
    while b";" in buf:
        raw, buf = buf.split(b";", 1)
        cmd = raw.decode("ascii", "replace").strip()
        if not cmd:
            continue
        r = answer(cmd)
        log(f"> {cmd};  < {r or '(zapis)'}")
        if r:
            os.write(master, r.encode())
