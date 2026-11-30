#!/usr/bin/env python3
"""Test dodawania kont (logger --add-account) na atrapie Waveloga i pustej bazie w nowym katalogu.

23.11: osobisty token SQ8BWA wklejony jako „token klubowy SN0LPU” po cichu przemianował konto SQ8BWA i dał mu operatora
SQ8BWM. Sprawdzamy: nowe konto z operatorem, token już znanego konta z operatorem → błąd i baza bez zmian, bez operatora
→ wymiana samego tokenu (nazwa i operator zostają), właściciel = operator → błąd.
"""
import os, socket, sqlite3, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
T = tempfile.mkdtemp(prefix="logger-test-konta.")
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
BWA1, BWA2, KLUB, BWM = ("wl2_" + c * 40 for c in "abcd")
srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port),
                        "--token", f"{BWA1}=SQ8BWA:8", "--token", f"{BWA2}=SQ8BWA:8", "--token", f"{KLUB}=SN0LPU:20",
                        "--token", f"{BWM}=SQ8BWM:2"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
# sejf haseł: osobna kolekcja nie istnieje w teście — tokeny trafiają do prawdziwego sejfu pod adresem atrapy
# (klucz wavelog:<user_id>@http://127.0.0.1:<port>), więc na końcu je usuwamy
try:
    time.sleep(0.8)
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)

    def add(token, *extra):
        r = subprocess.run([LOGGER, "--add-account", URL, *extra, "--db", DB], input=token + "\n", capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def accounts():
        return sqlite3.connect(DB).execute("SELECT name, owner, user_id, operator FROM account ORDER BY id").fetchall()

    rc, out = add(BWA1)
    ok(rc == 0 and accounts() == [("SQ8BWA", "SQ8BWA", 8, None)], f"konto osobiste SQ8BWA: {accounts()}")
    rc, out = add(BWA2, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM")
    ok(rc != 0 and "token osobisty" in out and "SQ8BWA" in out, f"token znanego konta z operatorem → błąd: {out.strip()[:160]}")
    ok(accounts() == [("SQ8BWA", "SQ8BWA", 8, None)], "konto SQ8BWA bez zmian (nazwa, operator)")
    rc, out = add(BWA2)
    ok(rc == 0 and "wymieniony sam token" in out and accounts() == [("SQ8BWA", "SQ8BWA", 8, None)], f"bez operatora → wymiana tokenu: {out.strip()[:120]}")
    rc, out = add(BWM, "--operator", "sq8bwm")
    ok(rc != 0 and "token osobisty" in out and len(accounts()) == 1, f"właściciel = operator → błąd: {out.strip()[:120]}")
    # pierwszy token właściciela z operatorem — bez potwierdzenia (--club) nic nie zapisane (30.11: Wavelog nie mówi, czy konto klubowe)
    rc, out = add(KLUB, "--name", "SN0LPU op SQ8BWM", "--operator", " sq8bwm ")
    ok(rc != 0 and "właścicielem tokenu jest SN0LPU" in out and "--club" in out and len(accounts()) == 1, f"bez --club → pytanie, nic nie zapisane: {out.strip()[:140]}")
    rc, out = add(KLUB, "--name", "SN0LPU op SQ8BWM", "--operator", " sq8bwm ", "--club")
    ok(rc == 0 and accounts()[-1] == ("SN0LPU op SQ8BWM", "SN0LPU", 20, "SQ8BWM"), f"token klubowy: {accounts()[-1]}")
    rc, out = add(KLUB)
    ok(rc == 0 and accounts()[-1] == ("SN0LPU op SQ8BWM", "SN0LPU", 20, "SQ8BWM"), "ponowny token klubowy bez operatora → operator i nazwa zostają")
    # usunięcie i ponowne dodanie (wymiana tokenu „na skróty”, 23.11) — powiązania łączności i lokalizacji zostają
    c = sqlite3.connect(DB)
    aid = c.execute("SELECT id FROM account WHERE user_id = 8").fetchone()[0]
    c.execute("INSERT INTO location (callsign, name, grid, active, source, created_at, updated_at, account_id, wavelog_station_id) VALUES ('SQ8BWA','Dom','KO11BB',1,'manual','a','a',?,5)", [aid])
    c.execute("""INSERT INTO qso (uuid, start_utc, call, station_callsign, sync_state, source, created_at, updated_at, wavelog_id, wavelog_account_id, wavelog_station_id, wavelog_snapshot)
                 VALUES ('k-1', '2026-11-23T10:00:00.000Z', 'TE5TKA', 'SQ8BWA', 'synced', 'manual', 'a', 'a', 777, ?, 5, '{}')""", [aid])
    c.commit()
    r = subprocess.run([LOGGER, "--remove-account", str(aid), "--db", DB], capture_output=True, text=True)
    lst = subprocess.run([LOGGER, "--accounts", "--db", DB], capture_output=True, text=True).stdout
    link = lambda: c.execute("SELECT wavelog_id, wavelog_account_id, wavelog_station_id FROM qso WHERE uuid='k-1'").fetchone()
    loc = lambda: c.execute("SELECT account_id, wavelog_station_id FROM location WHERE callsign='SQ8BWA'").fetchone()
    ok(r.returncode == 0 and "SQ8BWA" not in lst and link() == (777, aid, 5) and loc() == (aid, 5), f"usunięte: znika z listy, powiązania zostają {link()} {loc()}")
    rc, out = add(BWA2)
    ok(rc == 0 and "wymieniony sam token" in out and c.execute("SELECT id, removed_at FROM account WHERE user_id = 8").fetchone() == (aid, None)
       and link() == (777, aid, 5) and loc() == (aid, 5), f"dodane ponownie: to samo konto ({aid}), powiązania nietknięte")
    # wymiana tokenu z karty konta (30.11): ten sam użytkownik — nowy token w sejfie, reszta bez zmian; cudzy — odmowa
    def secret(uid):
        return subprocess.run(["secret-tool", "lookup", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True, text=True).stdout.strip()
    before = c.execute("SELECT name, operator, removed_at FROM account WHERE id = ?", [aid]).fetchone()
    r = subprocess.run([LOGGER, "--replace-token", str(aid), "--db", DB], input=BWA1 + "\n", capture_output=True, text=True)
    ok(r.returncode == 0 and "wymieniony" in r.stdout and secret(8) == BWA1 and c.execute("SELECT name, operator, removed_at FROM account WHERE id = ?", [aid]).fetchone() == before
       and link() == (777, aid, 5) and loc() == (aid, 5), f"wymiana tokenu: nowy w sejfie, nazwa i powiązania bez zmian ({r.stdout.strip()[:100]})")
    r = subprocess.run([LOGGER, "--replace-token", str(aid), "--db", DB], input=BWM + "\n", capture_output=True, text=True)
    ok(r.returncode != 0 and "acc.err.token_other|SQ8BWM|SQ8BWA" in r.stderr and secret(8) == BWA1, f"token innego użytkownika — odmowa, sejf bez zmian ({r.stderr.strip()[:100]})")
    r = subprocess.run([LOGGER, "--replace-token", str(aid), "--db", DB], input="wl0123\n", capture_output=True, text=True)
    ok(r.returncode != 0 and "starego API" in r.stderr, "klucz v1 — odmowa bez pytania Waveloga")
finally:
    srv.terminate()
    for uid in (8, 20, 2):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"katalog {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
