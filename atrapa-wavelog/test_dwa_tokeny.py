#!/usr/bin/env python3
"""Dwa tokeny jednej stacji klubowej (schemat 12) — atrapa Waveloga, pusta baza w nowym katalogu.

26.11, Marek: „oba konta mogą mieć i będą mieć token SN0LPU” — token Marka (oficer, poziom 9) i token Agnieszki (członek,
poziom 3). Wavelog (Qso_resource od 3.1): członek widzi i zmienia tylko własne łączności, a przy wysyłce serwer zawsze wpisuje
jego znak jako operatora; oficer widzi cały log klubu i zostawia operatora z programu. Sprawdzamy:
1) drugi token tego samego klubu = drugie konto (dawniej nadpisywał pierwszy), osobne wpisy w sejfie haseł; token pierwszego
   zapisany przed schematem 12 (klucz bez operatora) przechodzi pod klucz z operatorem;
2) synchronizacja drugim tokenem wiąże stację z TĄ SAMĄ lokalizacją i nie dubluje łączności, które zna pierwszy token;
3) nowa łączność idzie tokenem swojego operatora: SQ8BWA — tokenem Agnieszki, SQ8BWM — tokenem Marka; operator bez własnego
   tokenu — tokenem głównym lokalizacji (oficer, operator zostaje z programu);
4) token członka nie uznaje za „usunięte w Wavelogu” łączności, których nie widzi; usunięcie ocenia token, który je powiązał;
5) odnowienie tokenu z operatorem — to samo konto; token bez operatora przy dwóch kontach klubu — odmowa.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
T = tempfile.mkdtemp(prefix="logger-test-dwa-tokeny.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1


s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
TM, TA, TX = "wl2_" + "a1" * 20, "wl2_" + "b2" * 20, "wl2_" + "c3" * 20
SC = "qso:read,qso:write,qso:delete,station:read"
KEY = lambda op: f"wavelog:77/{op}@{URL}"
OLDKEY = f"wavelog:77@{URL}"


def secret(user):
    return subprocess.run(["secret-tool", "lookup", "service", "pl.sq8bwm.log4wave", "username", user], capture_output=True, text=True).stdout.strip()


def secret_set(user, value):
    subprocess.run(["secret-tool", "store", "--label", "test dwóch tokenów", "service", "pl.sq8bwm.log4wave", "username", user], input=value, text=True, check=True)


def secret_clear(user):
    subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", user], capture_output=True)


def post(path, body):
    r = urllib.request.urlopen(urllib.request.Request(URL + path, json.dumps(body).encode(), {"Content-Type": "application/json"}))
    return json.loads(r.read())


def state():
    return json.loads(urllib.request.urlopen(URL + "/__test/state").read())


def run(*a, stdin=None):
    return subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)


def sync(acc, *extra):
    r = run("--sync", "--account", str(acc), "--json", *extra)
    js = [json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
    return (js[0]["report"] if js else None), r.stderr


def q(sql, *a):
    c = sqlite3.connect(DB)
    try:
        return c.execute(sql, a).fetchall()
    finally:
        c.close()


def rq(i, call, op, d):
    return {"id": i, "station_id": 6, "call": call, "qso_date": d, "band": "40m", "mode": "SSB", "submode": "LSB", "freq": 7150000,
            "rst_sent": "59", "rst_rcvd": "57", "gridsquare": "KO22", "name": "", "qth": "", "comment": "", "notes": None,
            "sota_ref": None, "pota_ref": None, "wwff_ref": None, "iota": None, "sig": None, "sig_info": None, "operator": op}


def local(uuid, call, op, t):
    c = sqlite3.connect(DB)
    now = time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime())
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES (?, ?, ?, ?, '40m', 'SSB', 'LSB', 7.15, '59', '59', 'SN0LPU', 'KO11BB', ?, 'local', 'manual', ?, ?)""",
              (uuid, t, t, call, op, now, now))
    c.commit()
    c.close()


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port),
                        "--token", f"{TM}=SN0LPU:77:{SC},club_level=9,member=SQ8BWM",
                        "--token", f"{TA}=SN0LPU:77:{SC},club_level=3,member=SQ8BWA",
                        "--token", f"{TX}=SN0LPU:77:{SC},club_level=3,member=SQ8XYZ"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {"stations": [{"id": 6, "user_id": 77, "uuid": "s6", "name": "SN0LPU — Dom", "callsign": "SN0LPU", "gridsquare": "KO11BB",
                                        "city": "", "dxcc": 269, "cq": 15, "itu": 28, "pota": "", "wwff": "", "sota": "", "sig": "", "sig_info": "",
                                        "power": 100, "active": 1}],
                          "qsos": [rq(101, "TE5TM", "SQ8BWM", "2026-11-20 10:00:00"), rq(102, "TE5TA", "SQ8BWA", "2026-11-20 11:00:00")]})

    print("konta i sejf haseł:")
    r = run("--add-account", URL, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM", "--club", stdin=TM + "\n")
    ok(r.returncode == 0 and secret(KEY("SQ8BWM")) == TM, f"token Marka pod kluczem z operatorem ({r.stderr.strip()[-100:]})")
    # jak u Marka przed schematem 12: token klubowy pod kluczem bez operatora
    secret_clear(KEY("SQ8BWM")); secret_set(OLDKEY, TM)
    run("--account-stations", "1", "--set", "6")   # pusta baza: token klubowy bez lokalizacji niczego domyślnie nie bierze
    rep, err = sync(1)
    ok(rep is not None and rep["inserted"]["n"] == 2, f"pierwsza synchronizacja tokenem Marka: dopisane obie łączności ({rep and rep['inserted']['n']}) {err.strip()[-150:] if not rep else ''}")
    ok(secret(KEY("SQ8BWM")) == TM and secret(OLDKEY) == "", "token sprzed schematu 12 przeniesiony pod klucz z operatorem, stary wpis usunięty")
    secret_clear(KEY("SQ8BWM")); secret_set(OLDKEY, TM)   # jeszcze raz stary klucz — dodanie drugiego tokenu ma go przenieść
    r = run("--add-account", URL, "--name", "SN0LPU op SQ8BWA", "--operator", "SQ8BWA", stdin=TA + "\n")
    accs = q("SELECT id, name, operator FROM account ORDER BY id")
    ok(r.returncode == 0 and accs == [(1, "SN0LPU op SQ8BWM", "SQ8BWM"), (2, "SN0LPU op SQ8BWA", "SQ8BWA")],
       f"token Agnieszki — drugie konto, pierwsze bez zmian: {accs} {r.stderr.strip()[-120:]}")
    ok(secret(KEY("SQ8BWA")) == TA and secret(KEY("SQ8BWM")) == TM and secret(OLDKEY) == "",
       "w sejfie dwa osobne tokeny; token Marka spod starego klucza przeniesiony przed dodaniem drugiego")
    r = run("--add-account", URL, "--operator", "SQ8BWA", stdin=TA + "\n")
    ok(r.returncode == 0 and len(q("SELECT id FROM account")) == 2, "odnowienie tokenu z tym samym operatorem — to samo konto")
    r = run("--add-account", URL, stdin=TA + "\n")
    ok(r.returncode != 0 and "kilka kont" in (r.stdout + r.stderr) and len(q("SELECT id FROM account")) == 2,
       f"token bez operatora przy dwóch kontach klubu — odmowa: {(r.stdout + r.stderr).strip()[:110]}")

    print("synchronizacja drugim tokenem:")
    rep, err = sync(2)
    locs = q("SELECT id, wavelog_station_id FROM location")
    links = q("SELECT location_id, account_id FROM location_account ORDER BY account_id")
    ok(rep is not None and len(locs) == 1 and links == [(locs[0][0], 1), (locs[0][0], 2)],
       f"stacja #6 przy tej samej lokalizacji, oba tokeny powiązane: {locs} {links} {err.strip()[-150:] if not rep else ''}")
    n = q("SELECT count(*) FROM qso WHERE deleted_at IS NULL")[0][0]
    ok(rep is not None and rep["inserted"]["n"] == 0 and n == 2, f"bez duplikatów: dopisane {rep and rep['inserted']['n']}, łączności {n}")

    print("wysyłka tokenem operatora:")
    local("n-bwa", "TE5NA", "SQ8BWA", "2026-11-26T12:00:00.000Z")
    local("n-bwm", "TE5NM", "SQ8BWM", "2026-11-26T12:05:00.000Z")
    local("n-kjc", "TE5NK", "SQ8KJC", "2026-11-26T12:10:00.000Z")   # gość bez tokenu — idzie tokenem oficera
    rep, err = sync(1, "--push")
    calls = {x["call"]: x.get("operator") for x in state()["qsos"]}
    ok("TE5NM" in calls and "TE5NK" in calls and "TE5NA" not in calls,
       f"token Marka wysłał SQ8BWM i gościa, nie wysłał łączności SQ8BWA: {sorted(calls)}")
    ok(calls.get("TE5NK") == "SQ8KJC", f"gość wysłany tokenem oficera z własnym operatorem: {calls.get('TE5NK')}")
    rep, err = sync(2, "--push")
    calls = {x["call"]: x.get("operator") for x in state()["qsos"]}
    acc = dict(q("SELECT uuid, wavelog_account_id FROM qso WHERE uuid IN ('n-bwa','n-bwm','n-kjc')"))
    ok(calls.get("TE5NA") == "SQ8BWA" and acc == {"n-bwa": 2, "n-bwm": 1, "n-kjc": 1},
       f"łączność SQ8BWA wysłana tokenem Agnieszki ({calls.get('TE5NA')}); powiązania kont: {acc}")
    # pełna synchronizacja tokenem Marka po wysyłce Agnieszki — zna ją (wspólny numer), nie dopisuje drugi raz
    rep, err = sync(1)
    n = q("SELECT count(*) FROM qso WHERE deleted_at IS NULL")[0][0]
    ok(rep is not None and rep["inserted"]["n"] == 0 and rep["posted"]["n"] == 0 and n == 5,
       f"token Marka widzi łączność Agnieszki jako znaną: dopisane {rep and rep['inserted']['n']}, wysłane {rep and rep['posted']['n']}, łączności {n}")

    print("usunięcia w Wavelogu:")
    wl_m = q("SELECT wavelog_id FROM qso WHERE call = 'TE5TM'")[0][0]
    post("/__test/delete", {"ids": [wl_m]})
    rep, err = sync(2)
    gone = q("SELECT deleted_at IS NOT NULL FROM qso WHERE call = 'TE5TM'")[0][0]
    ok(rep is not None and rep["remote_deleted"]["n"] == 0 and not gone and rep["sent_but_missing"]["n"] == 0,
       f"token Agnieszki nie ocenia cudzych łączności (usunięte {rep and rep['remote_deleted']['n']}, „brak” {rep and rep['sent_but_missing']['n']})")
    rep, err = sync(1)
    gone = q("SELECT deleted_at IS NOT NULL FROM qso WHERE call = 'TE5TM'")[0][0]
    ok(rep is not None and rep["remote_deleted"]["n"] == 1 and gone, f"token Marka: usunięta w Wavelogu ({rep and rep['remote_deleted']['n']})")

    print("trzeci token, odpięcie:")
    # token członka, który stacji już nie widzi (np. wypisany z klubu): odpięty tylko on, lokalizacja zostaje przy innych
    r = run("--add-account", URL, "--operator", "SQ8XYZ", stdin=TX + "\n")
    rep, err = sync(3)
    ok(rep is not None and len(q("SELECT * FROM location_account")) == 3, f"trzeci token powiązany ({err.strip()[-100:] if not rep else ''})")
    ok(q("SELECT count(*) FROM location")[0][0] == 1, "nadal jedna lokalizacja")
    r = run("--remove-account", "3")
    ok(r.returncode == 0 and secret(KEY("SQ8XYZ")) == "" and secret(KEY("SQ8BWA")) == TA, "usunięcie konta kasuje tylko jego token")
finally:
    srv.terminate()
    for k in (KEY("SQ8BWM"), KEY("SQ8BWA"), KEY("SQ8XYZ"), OLDKEY):
        secret_clear(k)
print(f"katalog: {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
