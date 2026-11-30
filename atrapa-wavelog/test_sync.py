#!/usr/bin/env python3
"""Test synchronizacji z Wavelogiem na atrapie — całość przez program (`logger --sync --json`, `--resolve`, `--pending`).

Użycie: test_sync.py <baza loggera z importem QLoga (tylko odczyt — test pracuje na kopii)>

Przebieg: kopia bazy i atrapa z danymi z zasiej.py (nowy katalog w /tmp, wolny port) → próba (nic nie zapisuje,
do atrapy tylko odczyty) → pierwsza synchronizacja (wyniki jak w oczekiwane.json) → druga (bez zmian) → zmiany po obu
stronach (scalanie, konflikty, usunięcia, ponowienie błędu, nowe łączności, „nie wysyłaj”, łączność z importu)
→ decyzje → kolejne przebiegi. Konto testowe usuwane na końcu (także z sejfu haseł), atrapa zatrzymywana po PID.
"""
import json, os, secrets, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")   # LOGGER=…/release/logger — pomiar czasu
# katalog danych programu tymczasowy — test nigdy nie sięga do prawdziwego ~/.local/share (26.11: test bez --db przeniósł
# prawdziwy katalog danych przy zmianie nazwy na Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-dane.")
SRC = sys.argv[1]
T = tempfile.mkdtemp(prefix="logger-test-sync.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    if not c:
        fails += 1


def run(*a, stdin=None, check=True):
    r = subprocess.run([LOGGER, *a, "--db", DB], input=stdin, capture_output=True, text=True)
    if check and r.returncode != 0:
        raise SystemExit(f"logger {' '.join(a)}: {r.returncode}\n{r.stderr}")
    return r


def sync(*extra):
    # zawsze tylko konto atrapy (20.11: bez --account test zsynchronizował też konto prawdziwego Waveloga z kopii bazy)
    r = run("--sync", "--json", "--account", str(acc), *extra)
    tx = [l for l in r.stderr.splitlines() if "uzgadnianie w transakcji" in l]
    return json.loads(r.stdout.strip().splitlines()[-1])["report"], (tx[-1] if tx else "")


def q(sql, *p):
    c = sqlite3.connect(DB)
    try:
        return c.execute(sql, p).fetchall()
    finally:
        c.close()


def w(sql, *p):
    c = sqlite3.connect(DB)
    c.execute(sql, p)
    c.commit()
    c.close()


port = (lambda s: (s.bind(("127.0.0.1", 0)), s.getsockname()[1], s.close())[1])(socket.socket())
URL = f"http://127.0.0.1:{port}"


def atrapa(path, body=None):
    req = urllib.request.Request(URL + path, data=None if body is None else json.dumps(body).encode(), method="GET" if body is None else "POST")
    return json.load(urllib.request.urlopen(req))


src = sqlite3.connect(f"file:{SRC}?mode=ro", uri=True)
HOME = (src.execute("SELECT upper(grid) FROM location WHERE callsign = 'SQ8BWM' AND active = 1").fetchone() or [""])[0]   # domowy lokator z bazy próbnej
dst = sqlite3.connect(DB)
src.backup(dst)
src.close(), dst.close()
# kopia bazy może mieć konta prawdziwych serwerów — usuwane tylko z kopii (SQL, bez sejfu haseł: wpis jest wspólny
# z oryginalną bazą), razem z powiązaniami; test pracuje wyłącznie na koncie atrapy
_c = sqlite3.connect(DB)
_c.executescript("""UPDATE location SET account_id = NULL, wavelog_station_id = NULL;
    UPDATE qso SET wavelog_id = NULL, wavelog_account_id = NULL, wavelog_station_id = NULL, wavelog_snapshot = NULL;
    DELETE FROM account;""")
_c.commit(); _c.close()
run("--stats")   # migracja schematu (zasiej.py czyta kolumny *_ascii, schemat 5)
seed = subprocess.run([sys.executable, os.path.join(ROOT, "atrapa-wavelog/zasiej.py"), DB, os.path.join(T, "oczekiwane.json")],
                      capture_output=True, text=True, check=True).stdout
exp = json.load(open(os.path.join(T, "oczekiwane.json")))
token = "wl2_" + secrets.token_hex(20)
srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port), "--token", f"{token}=SQ8BWM:1"],
                       stdout=open(os.path.join(T, "atrapa.log"), "w"), stderr=subprocess.STDOUT)
acc = None
try:
    for _ in range(50):
        try:
            atrapa("/__test/state"); break
        except OSError:
            time.sleep(0.1)
    atrapa("/__test/seed", json.loads(seed))
    out = run("--add-account", URL, stdin=token + "\n").stdout
    accs = q("SELECT id, base_url FROM account")
    if len(accs) != 1 or accs[0][1] != URL:
        raise SystemExit(f"w kopii bazy są inne konta niż atrapa: {accs} — przerywam")
    acc = accs[0][0]
    print(f"katalog {T}, atrapa {URL} (PID {srv.pid}), konto {acc}")

    print("próba (--dry-run):")
    before = q("SELECT count(*), total(sync_version), group_concat(DISTINCT sync_state) FROM qso")
    n_log = len(atrapa("/__test/log?n=100000")["log"])
    diffs_path = os.path.join(T, "roznice.jsonl")
    rep, _ = sync("--dry-run", "--diffs", diffs_path)
    dl = [json.loads(x) for x in open(diffs_path)]
    ok(sorted(k for d in dl for k in d["diffs"]) == ["name", "start"] and all(len(v) == 2 for d in dl for v in d["diffs"].values()),
       f"--diffs: {len(dl)} łączności z różnicami, pola {[list(d['diffs']) for d in dl]}")
    ok(rep["dry_run"] and rep["linked_now"]["n"] == exp["remote_total"] - exp["inserted"] and rep["inserted"]["n"] == exp["inserted"],
       f"raport próby: powiązane {rep['linked_now']['n']}, dopisane {rep['inserted']['n']}")
    ok(q("SELECT count(*), total(sync_version), group_concat(DISTINCT sync_state) FROM qso") == before
       and q("SELECT count(*) FROM location WHERE account_id IS NOT NULL")[0][0] == 0, "baza bez zmian")
    meth = {m for m, p, s in atrapa("/__test/log?n=100000")["log"][n_log:]}
    ok(meth == {"GET"}, f"do atrapy tylko odczyty: {sorted(meth)}")

    print("pierwsza synchronizacja:")
    rep, tx = sync()
    ok(rep["remote_total"] == exp["remote_total"], f"w Wavelogu {rep['remote_total']}")
    ok(rep["linked_now"]["n"] == exp["remote_total"] - exp["inserted"], f"powiązane {rep['linked_now']['n']}")
    ok(rep["inserted"]["n"] == exp["inserted"], f"dopisane {rep['inserted']['n']}")
    ok(rep["link_diffs"] == {"name": 1, "start": 1}, f"różnice przy powiązaniu {rep['link_diffs']}")
    missing = rep["sent_but_missing"]["ex"]
    ok(rep["sent_but_missing"]["n"] == 3 and all(any(m.startswith(o) for m in missing) for o in exp["omitted"]),
       "3 „wysłane według QLoga”, a nieobecne — te pominięte w atrapie")
    ok(rep["no_station_total"] == exp["local_without_station"], f"bez stacji {rep['no_station_total']}")
    ok(rep["conflicts"]["n"] == 0 and rep["errors"]["n"] == 0, "bez konfliktów i błędów")
    ok(q("SELECT count(*) FROM qso WHERE sync_state = 'missing'")[0][0] == 3, "3 łączności w stanie „missing” (do decyzji)")
    print("   ", tx)

    print("druga synchronizacja:")
    rep, _ = sync()
    ok(rep["unchanged"] == exp["remote_total"] and rep["posted"]["n"] == rep["patched"]["n"] == 0, f"bez zmian {rep['unchanged']}, nic nie wysłane")

    print("zmiany po obu stronach:")
    rows = q("SELECT id, uuid, wavelog_id, coalesce(name,''), coalesce(qth,'') FROM qso WHERE wavelog_account_id = ? AND sync_state = 'synced' "
             "AND deleted_at IS NULL ORDER BY id LIMIT 8", acc)
    A, B, C, D, E, F, G, H = rows
    loc_edit = lambda r, **kv: w(f"UPDATE qso SET {', '.join(k + ' = ?' for k in kv)}, sync_version = sync_version + 1, "
                                 f"sync_state = 'queued' WHERE id = ?", *kv.values(), r[0])
    atrapa("/__test/edit", {"id": A[2], "name": "Zdalne A"})                          # tylko w Wavelogu
    loc_edit(B, qth="Lokalne QTH B"); atrapa("/__test/edit", {"id": B[2], "name": "Zdalne B"})   # różne pola → scalenie
    loc_edit(C, name="Lokalne C"); atrapa("/__test/edit", {"id": C[2], "name": "Zdalne C"})      # to samo pole → konflikt
    loc_edit(D, name="Lokalne D"); atrapa("/__test/edit", {"id": D[2], "name": "Zdalne D"})
    w("UPDATE qso SET deleted_at = '2026-11-20T12:00:00.000Z', sync_version = sync_version + 1, sync_state = 'queued' WHERE id = ?", E[0])
    atrapa("/__test/delete", {"ids": [F[2]]})                                         # usunięta w Wavelogu
    loc_edit(G, comment="zmiana G"); atrapa("/__test/delete", {"ids": [G[2]]})       # usunięta tam, zmieniona tu
    loc_edit(H, comment="ponowienie H"); w("UPDATE qso SET sync_state = 'error', sync_error = 'HTTP 500 (próba)' WHERE id = ?", H[0])
    ins = ("INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode, rst_sent, rst_rcvd, "
           "my_grid, sync_state, source, created_at, updated_at) VALUES (?, 'SQ8BWM', 'SQ8BWM', ?, ?, ?, 14.2, '20m', 'SSB', 'USB', '59', '59', "
           f"'{HOME}', ?, ?, '2026-11-20T12:00:00.000Z', '2026-11-20T12:00:00.000Z')")
    w(ins, "u-new-I", "TE5TNI", "2026-11-20T10:00:00.000Z", "2026-11-20T10:01:00.000Z", "local", "manual")   # nowa → POST
    w(ins, "u-new-J", "TE5TNJ", "2026-11-20T10:05:00.000Z", None, "off", "manual")                          # „nie wysyłaj”
    w(ins, "u-new-K", "TE5TNK", "2026-11-20T10:10:00.000Z", None, "local", "qlog")                          # z importu, niewysłana
    rep, tx = sync()
    print("   ", tx)
    st = lambda r: q("SELECT sync_state, coalesce(name,''), coalesce(qth,''), coalesce(comment,''), deleted_at IS NOT NULL FROM qso WHERE id = ?", r[0])[0]
    remote = {x["id"]: x for x in atrapa("/__test/state")["qsos"]}
    ok(st(A)[:2] == ("synced", "Zdalne A") and any(A[3] in x or "Zdalne A" in x for x in rep["remote_edits"]["ex"]), f"A: zmiana z Waveloga przeniesiona {st(A)[:2]}")
    ok(st(B)[:3] == ("synced", "Zdalne B", "Lokalne QTH B") and remote[B[2]]["qth"] == "Lokalne QTH B" and remote[B[2]]["name"] == "Zdalne B"
       and rep["merged"]["n"] == 1, f"B: scalone — imię z Waveloga, QTH stąd wysłane {st(B)[:3]} / WL {remote[B[2]]['name']}, {remote[B[2]]['qth']}")
    ok(st(C)[:2] == ("conflict", "Lokalne C") and remote[C[2]]["name"] == "Zdalne C", f"C: konflikt, nic nie nadpisane {st(C)[:2]}")
    ok(st(D)[0] == "conflict", "D: konflikt")
    ok(E[2] not in remote and st(E)[0] == "synced", f"E: usunięta tutaj → usunięta w Wavelogu ({st(E)[0]})")
    ok(st(F)[4] == 1 and rep["remote_deleted"]["n"] == 1, "F: usunięta w Wavelogu → znacznik usunięcia tutaj")
    ok(st(G)[0] == "conflict", f"G: usunięta tam, zmieniona tu → konflikt ({st(G)[0]})")
    ok(st(H)[0] == "synced" and remote[H[2]]["comment"] == "ponowienie H", "H: nieudana wcześniej zmiana wysłana ponownie")
    newI = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-new-I'")[0]
    ok(newI[0] == "synced" and newI[1] in remote and remote[newI[1]]["call"] == "TE5TNI", f"I: nowa wysłana (Wavelog #{newI[1]})")
    # baza Marka ma własne „nie wysyłaj” (23.11: SQ8AZT i inne) — liczba w raporcie co najmniej 1, nie dokładnie 1
    ok(q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-new-J'")[0] == ("off", None) and rep["not_sent_off"] >= 1,
       f"J: „nie wysyłaj” — nie wysłana (w raporcie {rep['not_sent_off']})")
    ok(q("SELECT sync_state FROM qso WHERE uuid = 'u-new-K'")[0][0] == "hold" and rep["never_sent_imported"]["n"] == 1, "K: z importu — „hold”, do decyzji")
    ok(rep["conflicts"]["n"] == 3 and rep["errors"]["n"] == 0, f"konflikty {rep['conflicts']['n']}, błędy {rep['errors']['n']}")

    print("decyzje:")
    pend = json.loads(run("--pending").stdout)
    kinds = sorted((p["state"], (p["conflict"] or {}).get("kind", "")) for p in pend)
    ok(kinds == sorted([("conflict", "fields")] * 2 + [("conflict", "deleted_remote")] + [("missing", "")] * 3 + [("hold", "")]),
       f"lista do decyzji: {kinds}")
    cC = next(p for p in pend if p["uuid"] == C[1])["conflict"]
    ok(cC["fields"] == [{"field": "name", "base": C[3], "local": "Lokalne C", "remote": "Zdalne C"}], f"C: pola konfliktu {cC['fields']}")
    miss = [p["uuid"] for p in pend if p["state"] == "missing"]
    r = run("--resolve", "keep_mine", f"{C[1]},{miss[0]}", check=False)
    ok(r.returncode != 0 and q("SELECT sync_state FROM qso WHERE id = ?", C[0])[0][0] == "conflict", "decyzja niepasująca do stanu odrzucona, nic nie zmienione")
    for act, ids in [("keep_mine", [C[1]]), ("take_remote", [D[1]]), ("send_again", [G[1]]), ("send", [miss[0], "u-new-K"]), ("off", [miss[1]])]:
        run("--resolve", act, ",".join(ids))
    ok(q("SELECT name, sync_state FROM qso WHERE id = ?", D[0])[0] == ("Zdalne D", "queued"), "D: wersja z Waveloga przyjęta")
    rep, _ = sync()
    remote = {x["id"]: x for x in atrapa("/__test/state")["qsos"]}
    ok(remote[C[2]]["name"] == "Lokalne C" and st(C)[0] == "synced", "C: moja wersja wysłana")
    ok(st(D)[:2] == ("synced", "Zdalne D") and remote[D[2]]["name"] == "Zdalne D", f"D: zgodna z Wavelogiem {st(D)[:2]}")
    g = q("SELECT sync_state, wavelog_id FROM qso WHERE id = ?", G[0])[0]
    ok(g[0] == "synced" and g[1] != G[2] and g[1] in remote, f"G: wysłana jako nowa (#{G[2]} → #{g[1]})")
    ok(q("SELECT sync_state FROM qso WHERE uuid = ?", miss[0])[0][0] == "synced" and q("SELECT sync_state FROM qso WHERE uuid = 'u-new-K'")[0][0] == "synced",
       "„wyślij”: brakująca i ta z importu wysłane")
    ok(q("SELECT sync_state FROM qso WHERE uuid = ?", miss[1])[0][0] == "off", "„nie wysyłaj”: zostaje lokalnie")
    left = json.loads(run("--pending").stdout)
    ok([p["uuid"] for p in left] == [miss[2]], f"do decyzji została tylko trzecia brakująca ({len(left)})")
    ok(rep["errors"]["n"] == 0 and rep["conflicts"]["n"] == 0, "bez błędów i konfliktów")

    print("ostatni przebieg:")
    rep, _ = sync()
    ok(rep["posted"]["n"] == rep["patched"]["n"] == rep["deleted_remote"]["n"] == 0 and rep["remote_edits"]["n"] == rep["inserted"]["n"] == 0,
       f"nic do zrobienia (bez zmian {rep['unchanged']})")
    acc_row = q("SELECT last_sync IS NOT NULL, last_result FROM account WHERE id = ?", acc)[0]
    ok(acc_row[0] and json.loads(acc_row[1])["pending"] == 1, f"stan konta zapisany: {acc_row[1]}")

    print("sama wysyłka (jak po zapisie w oknie, bez pobierania całego logu):")
    def push():
        r = run("--sync", "--push", "--json", "--account", str(acc))
        return json.loads(r.stdout.strip().splitlines()[-1])["report"]
    def atrapa_log_since(n0):
        return [(m, p_) for m, p_, s_ in atrapa("/__test/log?n=100000")["log"][n0:]]
    rows = q("SELECT id, uuid, wavelog_id, coalesce(name,''), coalesce(qth,'') FROM qso WHERE wavelog_account_id = ? AND sync_state = 'synced' "
             "AND deleted_at IS NULL ORDER BY id LIMIT 3 OFFSET 20", acc)
    Q, R, S = rows
    w(ins, "u-push-1", "TE5TPA", "2026-11-20T18:00:00.000Z", None, "local", "manual")
    w(ins, "u-wsjtx-1", "TE5TPW", "2026-11-20T18:01:00.000Z", None, "local", "wsjtx")   # z WSJT-X — też od razu
    loc_edit(Q, qth="Push QTH"); atrapa("/__test/edit", {"id": Q[2], "name": "Push zdalne"})     # różne pola
    loc_edit(R, name="Push lokalne"); atrapa("/__test/edit", {"id": R[2], "name": "Push zdalne R"})  # to samo pole
    loc_edit(S, comment="Push S"); atrapa("/__test/delete", {"ids": [S[2]]})                      # usunięta tam
    n0 = len(atrapa("/__test/log?n=100000")["log"])
    rep = push()
    calls = atrapa_log_since(n0)
    remote = {x["id"]: x for x in atrapa("/__test/state")["qsos"]}
    p1 = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-push-1'")[0]
    ok(rep["mode"] == "push" and p1[0] == "synced" and p1[1] in remote, f"nowa wysłana od razu (#{p1[1]})")
    ok(remote[p1[1]].get("operator") == "SQ8BWM", f"operator dotarł do Waveloga: {remote[p1[1]].get('operator')!r}")
    pw = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-wsjtx-1'")[0]
    ok(pw[0] == "synced" and pw[1] in remote, f"łączność z WSJT-X (źródło wsjtx) wysłana od razu (#{pw[1]})")
    ok(not any(m == "GET" and "per_page" in p_ for m, p_ in calls), f"bez pobierania całego logu: {sorted(set(m for m, _ in calls))}, {len(calls)} zapytań")
    ok(st(Q)[:3] == ("synced", "Push zdalne", "Push QTH") and remote[Q[2]]["qth"] == "Push QTH" and remote[Q[2]]["name"] == "Push zdalne"
       and rep["fields_changed"], f"Q: scalone (imię z Waveloga, QTH stąd) {st(Q)[:3]}")
    ok(st(R)[:2] == ("conflict", "Push lokalne") and remote[R[2]]["name"] == "Push zdalne R", f"R: konflikt, Wavelog nienadpisany {st(R)[:2]}")
    ok(st(S)[0] == "conflict", f"S: usunięta tam, zmieniona tu → konflikt ({st(S)[0]})")
    states = dict(map(tuple, rep["states"]))
    ok(states.get("u-push-1") == "ok" and states.get(R[1]) == "conflict" and not rep["interrupted"], f"stany dla okna: {len(states)} łączności")

    print("bez sieci:")
    dump = atrapa("/__test/state")
    srv.terminate(); srv.wait(5)
    rep = push()
    ok(not rep["interrupted"] and rep["errors"]["n"] == 0, "nic do wysłania i brak sieci — bez błędu")
    w(ins, "u-push-2", "TE5TPB", "2026-11-20T18:05:00.000Z", None, "local", "manual")
    rep = push()
    p2 = q("SELECT sync_state, wavelog_id, sync_error FROM qso WHERE uuid = 'u-push-2'")[0]
    ok(rep["interrupted"] and p2 == ("local", None, None), f"brak połączenia: przerwane, łączność czeka nietknięta {p2}")
    srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "atrapa-wavelog/atrapa.py"), "--port", str(port), "--token", f"{token}=SQ8BWM:1"],
                           stdout=open(os.path.join(T, "atrapa2.log"), "w"), stderr=subprocess.STDOUT)
    for _ in range(50):
        try:
            atrapa("/__test/state"); break
        except OSError:
            time.sleep(0.1)
    atrapa("/__test/seed", {"stations": dump["stations"], "qsos": dump["qsos"]})
    rep = push()
    p2 = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-push-2'")[0]
    ok(not rep["interrupted"] and p2[0] == "synced" and any(x["id"] == p2[1] for x in atrapa("/__test/state")["qsos"]), f"po powrocie sieci wysłana (#{p2[1]})")
    rep, _ = sync()
    ok(rep["inserted"]["n"] == 0 and rep["posted"]["n"] == 0 and rep["errors"]["n"] == 0, "pełny przebieg potem: bez duplikatów i błędów")

    print("polskie litery (do Waveloga wersja z polskimi literami, ASCII w Wavelogu = zgodne):")
    w(ins, "u-pl-1", "TE5TPL", "2026-11-20T19:00:00.000Z", None, "local", "manual")
    w("UPDATE qso SET name = 'Łukasz Żółć', name_ascii = 'Lukasz Zolc', qth = 'Gołąb' , qth_ascii = 'Golab' WHERE uuid = 'u-pl-1'")
    rep = push()
    pl = q("SELECT wavelog_id FROM qso WHERE uuid = 'u-pl-1'")[0][0]
    rq = next(x for x in atrapa("/__test/state")["qsos"] if x["id"] == pl)
    ok(rq["name"] == "Łukasz Żółć" and rq["qth"] == "Gołąb" and rep["stored_differently"]["n"] == 0,
       f"nowa: do Waveloga z polskimi literami ({rq['name']!r}, {rq['qth']!r}), zapis zgodny bajt w bajt")
    al = q("SELECT id, uuid, wavelog_id, name, name_ascii FROM qso WHERE wavelog_account_id = ? AND sync_state = 'synced' AND deleted_at IS NULL "
           "AND name_ascii IS NOT NULL AND name_ascii <> name ORDER BY id LIMIT 2", acc)
    (X, Y) = al
    remote = {x["id"]: x for x in atrapa("/__test/state")["qsos"]}
    ok(remote[X[2]]["name"] == X[4], f"z QLoga: w Wavelogu wersja ASCII ({X[4]!r}), tutaj {X[3]!r} — liczone jako zgodne")
    # wyrównanie jednej łączności: znacznik pól (wavelog_force) + kolejka → PATCH z polskimi literami, znacznik czyszczony
    w("UPDATE qso SET sync_state = 'queued', sync_version = sync_version + 1, wavelog_force = '[\"name\"]' WHERE id = ?", X[0])
    rep = push()
    remote = {x["id"]: x for x in atrapa("/__test/state")["qsos"]}
    ok(remote[X[2]]["name"] == X[3] and rep["patched"]["n"] == 1 and rep["stored_differently"]["n"] == 0 and st(X)[0] == "synced"
       and q("SELECT wavelog_force FROM qso WHERE id = ?", X[0])[0][0] is None,
       f"wyrównanie: PATCH imienia z polskimi literami ({remote[X[2]]['name']!r}), znacznik wyczyszczony")
    atrapa("/__test/edit", {"id": Y[2], "name": "Zmiana w WL"})
    rep, _ = sync()
    yv = q("SELECT name, name_ascii, sync_state FROM qso WHERE id = ?", Y[0])[0]
    ok(yv == ("Zmiana w WL", None, "synced"), f"zmiana w Wavelogu: tutaj nowa wartość, wersja ASCII wyczyszczona {yv}")
    # konflikty R i S z części o wysyłce są celowo nierozstrzygnięte — nowych być nie może (przykłady od 30.11 jako klucz +
    # argumenty — sync.rs: ex; „usunięta w Wavelogu, a zmieniona tutaj” = deleted_remote_changed_here)
    ok(rep["patched"]["n"] == rep["posted"]["n"] == 0 and rep["conflicts"]["n"] == 2 and all(R[1] != x and "Push" in x or "deleted_remote_changed_here" in x for x in rep["conflicts"]["ex"]),
       f"pełny przebieg: nic nie wysłane masowo (bez zmian {rep['unchanged']}, wysłane zmiany {rep['patched']}, nowe {rep['posted']}, konflikty {rep['conflicts']})")

    print("skrypt wyrównania polskich liter (narzedzia/wyrownaj-polskie-litery.py):")
    SKRYPT = os.path.join(ROOT, "narzedzia/wyrownaj-polskie-litery.py")
    def wyrownaj(*extra):
        r = subprocess.run([sys.executable, SKRYPT, "--db", DB, "--account", str(acc), *extra], capture_output=True, text=True,
                           env={**os.environ, "LOGGER": LOGGER})
        if r.returncode != 0:
            raise SystemExit(f"skrypt: {r.returncode}\n{r.stdout}\n{r.stderr}")
        return r.stdout
    import re as _re
    count = lambda out, label: int(_re.search(label + r": (\d+)", out).group(1))
    before = q("SELECT count(*), total(sync_version) FROM qso")
    out = wyrownaj()
    n_all = count(out, "do wyrównania")
    ok(n_all > 1000 and q("SELECT count(*), total(sync_version) FROM qso") == before and "RAPORT" in out,
       f"raport: do wyrównania {n_all}, baza bez zmian")
    nb = count(out, "POMINIĘTE — zepsute znaki, do ręcznej poprawki") if "zepsute znaki" in out else 0
    # zepsute teksty (tyldy z HamQTH) poprawione 24.11 — w nowszej bazie ich nie ma; wtedy nie ma czego sprawdzać
    ok((nb > 0 and "SQ3XBD" in out) or (nb == 0 and "SQ3XBD" not in out), f"zepsute teksty pominięte i wypisane ({nb}{' — w bazie już ich nie ma' if nb == 0 else ''})")
    out = wyrownaj("--apply", "--limit", "1", "--send")
    one = q("SELECT id, wavelog_id, name, qth, comment, notes, wavelog_force, sync_state FROM qso WHERE wavelog_account_id = ? "
            "AND sync_version = (SELECT max(sync_version) FROM qso WHERE wavelog_account_id = ?) ORDER BY updated_at DESC LIMIT 1", acc, acc)
    ok(count(out, "wysłane zmiany") == 1 and count(out, "zapisane inaczej niż wysłane") == 0 and count(out, "nadal oznaczone") == 0,
       "jedna łączność: wysłana, zapis zgodny, znacznik zniknął")
    t0 = time.time()
    out = wyrownaj("--apply", "--send")
    ok(count(out, "wysłane zmiany") == n_all - 1 and count(out, "zapisane inaczej niż wysłane") == 0 and count(out, "błędy") == 0
       and count(out, "nadal oznaczone") == 0, f"wszystkie: wysłane {count(out, 'wysłane zmiany')}, zapis zgodny ({time.time() - t0:.0f} s)")
    remote = {x["id"]: x for x in atrapa("/__test/state")["qsos"]}
    bad = [r_ for r_ in q("SELECT wavelog_id, name, qth, comment, notes, name_ascii, qth_ascii, comment_ascii, notes_ascii FROM qso "
                          "WHERE wavelog_account_id = ? AND sync_state = 'synced' AND deleted_at IS NULL", acc)
           if any(r_[1 + i] and r_[5 + i] and r_[1 + i].strip() != r_[5 + i].strip() and remote[r_[0]][f] not in (r_[1 + i].strip(),)
                  and not ("Ã" in r_[1 + i] or "Å" in r_[1 + i] or "Â" in r_[1 + i])
                  for i, f in enumerate(["name", "qth", "comment", "notes"]))]
    ok(not bad, f"w atrapie polskie litery we wszystkich wyrównanych (niezgodne: {len(bad)}{', np. ' + str(bad[0]) if bad else ''})")
    rep, _ = sync()
    ok(rep["patched"]["n"] == 0 and rep["remote_edits"]["n"] == 0, f"pełny przebieg potem: nic do zrobienia (bez zmian {rep['unchanged']})")
    ok(count(wyrownaj(), "do wyrównania") == 0, "ponowny raport: do wyrównania 0")
finally:
    if acc is not None:
        r = run("--remove-account", str(acc), check=False)
        print("konto testowe:", (r.stdout or r.stderr).strip())
    srv.terminate(); srv.wait(5)
print(f"katalog z bazą i logiem atrapy: {T}")
print(f"NIEUDANE: {fails}" if fails else "wszystko OK")
sys.exit(1 if fails else 0)
