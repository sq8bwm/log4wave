#!/usr/bin/env python3
"""Test wyboru stacji konta (schemat 7) na atrapie Waveloga i pustej bazie w nowym katalogu.

23.11: token klubowy oficera widzi cały log klubu (SN0LPU: 7 stacji, 5755 QSO, nasze 464 z domu). Sprawdzamy:
token klubowy domyślnie bierze tylko stacje odpowiadające lokalizacjom loggera (bez nowych lokalizacji i cudzych
łączności); jawny wybór; odznaczenie stacji po synchronizacji nie jest „usunięciem w Wavelogu”; wysyłka nie idzie na
niewybraną stację; konto osobiste domyślnie bierze wszystkie stacje.
"""
import json, os, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
T = tempfile.mkdtemp(prefix="logger-test-stacje.")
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
KLUB, OSOB = "wl2_" + "e" * 40, "wl2_" + "f" * 40


def st(i, uid, name, call, grid, pota=""):
    return {"id": i, "user_id": uid, "uuid": f"s{i}", "name": name, "callsign": call, "gridsquare": grid, "city": "", "dxcc": 269,
            "cq": 15, "itu": 28, "pota": pota, "wwff": "", "sota": "", "sig": "", "sig_info": "", "power": 100, "active": 0}


def qso(sid, call, d):
    return {"station_id": sid, "call": call, "qso_date": d, "band": "40m", "mode": "SSB", "submode": "LSB", "freq": 7150000,
            "rst_sent": "59", "rst_rcvd": "57", "gridsquare": "KO22", "name": "", "qth": "", "comment": "", "notes": None,
            "sota_ref": None, "pota_ref": None, "wwff_ref": None, "iota": None, "sig": None, "sig_info": None}


def post(path, body):
    r = urllib.request.urlopen(urllib.request.Request(URL + path, json.dumps(body).encode(), {"Content-Type": "application/json"}))
    return json.loads(r.read())


def run(*a, stdin=None):
    return subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)


def sync(*extra):
    r = run("--sync", "--account", "1", "--json", *extra)
    js = [json.loads(x) for x in r.stdout.splitlines() if x.startswith("{")]
    return (js[0]["report"] if js else None), r.stderr


srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port),
                        "--token", f"{KLUB}=SN0LPU:20", "--token", f"{OSOB}=SQ8ABC:30"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    time.sleep(0.8)
    post("/__test/seed", {
        "stations": [st(6, 20, "SN0LPU — Dom", "SN0LPU", "KO11BB"), st(1, 20, "SN0LPU — Puławy (klub)", "SN0LPU", "KO01XJ"),
                     st(10, 20, "SN0LPU — POTA", "SN0LPU", "KO01XH", "PL-0371"),
                     st(31, 30, "Dom", "SQ8ABC", "KO11AA"), st(32, 30, "Działka", "SQ8ABC", "KO11AB")],
        "qsos": [qso(6, "TE5TMA", "2026-10-10 17:00:00"), qso(6, "TE5TMB", "2026-10-10 17:05:00"),
                 qso(1, "TE5TPA", "2025-05-01 10:00:00"), qso(1, "TE5TPB", "2025-05-01 10:05:00"), qso(1, "TE5TPC", "2025-05-01 10:10:00"),
                 qso(10, "TE5TPO", "2026-09-19 12:00:00"),
                 qso(31, "TE5TOA", "2026-01-01 10:00:00"), qso(32, "TE5TOB", "2026-01-02 10:00:00")]})
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)
    c = sqlite3.connect(DB)
    now = "2026-11-23T12:00:00.000Z"
    c.execute("INSERT INTO location (callsign, name, grid, active, source, created_at, updated_at) VALUES ('SN0LPU','Dom','KO11BB',1,'manual',:n,:n)", {"n": now})
    c.commit()
    r = run("--add-account", URL, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM", "--club", stdin=KLUB + "\n")
    ok(r.returncode == 0, "konto klubowe dodane")

    print("token klubowy, domyślnie:")
    ch = [json.loads(x) for x in run("--account-stations", "1").stdout.splitlines() if x.startswith("{")]
    sel = {x["id"]: (x["selected"], x["default"], x["location"]) for x in ch}
    ok(sel == {6: (True, True, "Dom"), 1: (False, False, None), 10: (False, False, None)}, f"okno wyboru: {sel}")
    rep, err = sync("--dry-run")
    ok(rep and rep["remote_total"] == 2 and rep["inserted"]["n"] == 2 and rep["stations_new"]["n"] == 0, f"próba: tylko Dom — {rep and (rep['remote_total'], rep['inserted']['n'], rep['stations_new']['n'])}")
    ok(rep and rep["stations_skipped"]["n"] == 2 and all("Dom" not in x for x in rep["stations_skipped"]["ex"]), f"pominięte: {rep and rep['stations_skipped']['ex']}")
    rep, err = sync()
    calls = sorted(x[0] for x in c.execute("SELECT call FROM qso WHERE deleted_at IS NULL"))
    ok(calls == ["TE5TMA", "TE5TMB"], f"w bazie tylko łączności z domu: {calls}")
    ok(c.execute("SELECT count(*) FROM location").fetchone()[0] == 1, "bez nowych lokalizacji")

    print("jawny wybór:")
    run("--account-stations", "1", "--set", "6,1")
    rep, err = sync()
    calls = sorted(x[0] for x in c.execute("SELECT call FROM qso WHERE deleted_at IS NULL"))
    ok(rep and rep["inserted"]["n"] == 3 and rep["stations_new"]["n"] == 1 and len(calls) == 5, f"+ Puławy: dopisane {rep and rep['inserted']['n']}, nowa lokalizacja, razem {len(calls)}")
    run("--account-stations", "1", "--set", "6")
    rep, err = sync()
    calls = sorted(x[0] for x in c.execute("SELECT call FROM qso WHERE deleted_at IS NULL"))
    ok(rep and rep["remote_deleted"]["n"] == 0 and len(calls) == 5 and rep["foreign_station"]["n"] == 0,
       f"Puławy odznaczone: nic nie „usunięte w Wavelogu” ({rep and rep['remote_deleted']['n']}), łączności zostają ({len(calls)})")
    # łączność wpisana tutaj na lokalizacji Puław (powiązanej, ale niewybranej) — nie idzie do Waveloga
    lid = c.execute("SELECT id FROM location WHERE grid='KO01XJ'").fetchone()[0]
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('t-pul', '2026-11-23T10:00:00.000Z', '2026-11-23T10:00:00.000Z', 'TE5TNP', '40m', 'SSB', 'LSB', 7.15, '59', '59',
                 'SN0LPU', 'KO01XJ', 'SQ8BWM', 'local', 'manual', :n, :n)""", {"n": now})
    c.execute("""INSERT INTO qso (uuid, start_utc, end_utc, call, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, station_callsign, my_grid,
                 operator, sync_state, source, created_at, updated_at)
                 VALUES ('t-mot', '2026-11-23T10:05:00.000Z', '2026-11-23T10:05:00.000Z', 'TE5TNM', '40m', 'SSB', 'LSB', 7.15, '59', '59',
                 'SN0LPU', 'KO11BB', 'SQ8BWM', 'local', 'manual', :n, :n)""", {"n": now})
    c.commit()
    rep, err = sync("--push")
    state = json.loads(urllib.request.urlopen(URL + "/__test/state").read())
    sent = {q["call"]: q.get("station_id") for q in state["qsos"] if q["call"] in ("TE5TNP", "TE5TNM")}
    ok(sent == {"TE5TNM": 6}, f"wysyłka: tylko na wybraną stację (Dom), nie na Puławy — {sent}")

    print("konto osobiste, domyślnie wszystkie:")
    r = run("--add-account", URL, stdin=OSOB + "\n")
    rep2 = run("--sync", "--account", "2", "--json", "--dry-run")
    js = [json.loads(x) for x in rep2.stdout.splitlines() if x.startswith("{")]
    rr = js[0]["report"] if js else {}
    ok(rr.get("remote_total") == 2 and rr.get("stations_skipped", {}).get("n") == 0 and rr.get("stations_new", {}).get("n") == 2,
       f"obie stacje SQ8ABC: {rr.get('remote_total')}, pominięte {rr.get('stations_skipped', {}).get('n')}")
    run("--account-stations", "1", "--set", "default")
    ok(c.execute("SELECT stations FROM account WHERE id=1").fetchone()[0] is None, "„default” → z powrotem reguła domyślna")
finally:
    srv.terminate()
    for uid in (20, 30):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"katalog {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
