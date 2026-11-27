#!/usr/bin/env python3
"""Test danych o korespondencie (logger --lookup) na atrapie Waveloga i pustej bazie w nowym katalogu.

Sprawdzamy: konto bez zakresu lookup:read → czytelny błąd; z zakresem → dane callbooka (imię, QTH, lokator, zdjęcie),
DXCC i strefy; domyślny obrazek HamQTH odfiltrowany; znak nieznany → bez callbooka, bez błędu; pamięć wyników: drugie
pytanie nie idzie do serwera; nieznany znak pamiętany krócej (1 dzień), więc po „postarzeniu” wpisu o 2 dni — znowu
z sieci, a znany (10 dni) — nadal z pamięci.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
T = tempfile.mkdtemp(prefix="logger-test-lookup.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1

def clear_test_tokens(url):
    """Wszystkie wpisy sejfu z testowym adresem (127.0.0.1) — także klucze z operatorem (schemat 12: „wavelog:20/SQ8BWM@…”),
    których dawne sprzątanie po user_id nie łapało (27.11: 8 takich wpisów zostało w sejfie Marka)."""
    if not url.startswith("http://127.0.0.1:"):
        return
    r = subprocess.run(["secret-tool", "search", "--all", "service", "pl.sq8bwm.log4wave"], capture_output=True, text=True)
    for line in (r.stdout + r.stderr).splitlines():
        if line.startswith("attribute.username = ") and line.endswith("@" + url):
            subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", line.split(" = ", 1)[1]], capture_output=True)



s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
BEZ, Z = "wl2_" + "1" * 40, "wl2_" + "2" * 40


def run(*a, stdin=None):
    return subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)


def lookup(call, *extra):
    r = run("--lookup", call, *extra)
    try:
        return json.loads(r.stdout), r.stderr
    except ValueError:
        return None, r.stderr + r.stdout


def lookups():
    return json.loads(urllib.request.urlopen(URL + "/__test/lookups").read())["lookups"]


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port),
                        "--token", f"{BEZ}=SQ8ABC:40", "--token", f"{Z}=SQ8ABD:41:qso:read,station:read,lookup:read"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    run("--add-account", URL, stdin=BEZ + "\n")
    d, err = lookup("SP9JMP")
    ok(d is None and "lookup:read" in err, f"konto bez zakresu: {err.strip()[:110]}")
    run("--add-account", URL, stdin=Z + "\n")
    d, err = lookup("sp9jmp", "--cache-days", "10")
    cb = (d or {}).get("callbook") or {}
    ok(cb.get("name") == "Janek" and cb.get("qth") == "Kraków" and cb.get("grid") == "KN09XX" and cb.get("source") == "HamQTH",
       f"callbook: {cb.get('name')}, {cb.get('qth')}, {cb.get('grid')}, {cb.get('source')}")
    ok(cb.get("photo") == "https://www.hamqth.com/userfiles/s/sp/sp9jmp.jpg", f"zdjęcie: {cb.get('photo')}")
    ok(d and d["dxcc"] == "Poland" and d["cqz"] == 15 and d["ituz"] == 28 and d["lotw_days"] == 5 and d["account"] == "SQ8ABD" and not d["cached"],
       f"DXCC i strefy, LoTW, konto z zakresem: {d and (d['dxcc'], d['cqz'], d['ituz'], d['lotw_days'], d['account'])}")
    d2, _ = lookup("SP9JMP", "--cache-days", "10")
    ok(d2 and d2["cached"] and d2["callbook"]["name"] == "Janek" and lookups() == ["SP9JMP"], f"drugie pytanie z pamięci (do serwera: {lookups()})")
    d, _ = lookup("SQ5RJA", "--cache-days", "10")
    ok(d and d["callbook"]["name"] == "Rysiek" and d["callbook"]["photo"] is None, "domyślny obrazek HamQTH odfiltrowany")
    d, err = lookup("TE5TNX", "--cache-days", "10")
    ok(d and d["callbook"] is None and "Not found" in (d.get("callbook_error") or "") and d["dxcc"] == "Poland", f"znak nieznany: bez callbooka, DXCC jest ({d and d.get('callbook_error')})")
    lookup("TE5TNX", "--cache-days", "10")
    ok(lookups().count("TE5TNX") == 1, "nieznany — też z pamięci (w ciągu doby)")
    c = sqlite3.connect(DB)
    c.execute("UPDATE lookup_cache SET fetched_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-2 days')")
    c.commit()
    lookup("TE5TNX", "--cache-days", "10"); lookup("SP9JMP", "--cache-days", "10")
    ok(lookups().count("TE5TNX") == 2 and lookups().count("SP9JMP") == 1, f"po 2 dniach: nieznany znowu z sieci, znany z pamięci ({lookups()})")
    lookup("SP9JMP", "--cache-days", "0")
    ok(lookups().count("SP9JMP") == 2, "pamięć 0 dni → zawsze z sieci")
finally:
    srv.terminate()
    for uid in (40, 41):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"katalog {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
