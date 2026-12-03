#!/usr/bin/env python3
"""Wavelog sync test against the mock — end to end through the program (`logger --sync --json`, `--resolve`, `--pending`).

Usage: test_sync.py <logger database with a QLog import (read only — the test works on a copy)>

Flow: a copy of the database and the mock with data from seed.py (new directory in /tmp, free port) → dry run (writes
nothing, only reads from the mock) → first sync (results as in expected.json) → second (no changes) → changes on both
sides (merge, conflicts, deletions, retry after an error, new QSOs, "do not send", a QSO from an import) → decisions →
further runs. The test account is removed at the end (also from the secret store), the mock is stopped by PID.
"""
import json, os, secrets, socket, sqlite3, subprocess, sys, tempfile, time, urllib.request

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")   # LOG4WAVE_BIN=…/release/log4wave — to measure timing
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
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
    # always only the mock account (without --account the test once also synced the real Wavelog account from the database copy)
    r = run("--sync", "--json", "--account", str(acc), *extra)
    tx = [l for l in r.stderr.splitlines() if "reconciliation in the transaction" in l]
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


def mock(path, body=None):
    req = urllib.request.Request(URL + path, data=None if body is None else json.dumps(body).encode(), method="GET" if body is None else "POST")
    return json.load(urllib.request.urlopen(req))


src = sqlite3.connect(f"file:{SRC}?mode=ro", uri=True)
HOME = (src.execute("SELECT upper(grid) FROM location WHERE callsign = 'SQ8BWM' AND active = 1").fetchone() or [""])[0]   # home locator from the sample database
dst = sqlite3.connect(DB)
src.backup(dst)
src.close(), dst.close()
# the database copy may have accounts of real servers — removed only from the copy (SQL, not from the secret store: the entry
# is shared with the original database), together with the links; the test works only on the mock account
_c = sqlite3.connect(DB)
_c.executescript("""UPDATE location SET account_id = NULL, wavelog_station_id = NULL;
    UPDATE qso SET wavelog_id = NULL, wavelog_account_id = NULL, wavelog_station_id = NULL, wavelog_snapshot = NULL;
    DELETE FROM account;""")
_c.commit(); _c.close()
run("--stats")   # schema migration (seed.py reads the *_ascii columns, schema 5)
seed = subprocess.run([sys.executable, os.path.join(ROOT, "wavelog-mock/seed.py"), DB, os.path.join(T, "expected.json")],
                      capture_output=True, text=True, check=True).stdout
exp = json.load(open(os.path.join(T, "expected.json")))
token = "wl2_" + secrets.token_hex(20)
srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port), "--token", f"{token}=SQ8BWM:1"],
                       stdout=open(os.path.join(T, "mock.log"), "w"), stderr=subprocess.STDOUT)
acc = None
try:
    for _ in range(50):
        try:
            mock("/__test/state"); break
        except OSError:
            time.sleep(0.1)
    mock("/__test/seed", json.loads(seed))
    out = run("--add-account", URL, stdin=token + "\n").stdout
    accs = q("SELECT id, base_url FROM account")
    if len(accs) != 1 or accs[0][1] != URL:
        raise SystemExit(f"the database copy has accounts other than the mock: {accs} — aborting")
    acc = accs[0][0]
    print(f"directory {T}, mock {URL} (PID {srv.pid}), account {acc}")

    print("dry run (--dry-run):")
    before = q("SELECT count(*), total(sync_version), group_concat(DISTINCT sync_state) FROM qso")
    n_log = len(mock("/__test/log?n=100000")["log"])
    diffs_path = os.path.join(T, "diffs.jsonl")
    rep, _ = sync("--dry-run", "--diffs", diffs_path)
    dl = [json.loads(x) for x in open(diffs_path)]
    ok(sorted(k for d in dl for k in d["diffs"]) == ["name", "start"] and all(len(v) == 2 for d in dl for v in d["diffs"].values()),
       f"--diffs: {len(dl)} QSOs with differences, fields {[list(d['diffs']) for d in dl]}")
    ok(rep["dry_run"] and rep["linked_now"]["n"] == exp["remote_total"] - exp["inserted"] and rep["inserted"]["n"] == exp["inserted"],
       f"dry-run report: linked {rep['linked_now']['n']}, inserted {rep['inserted']['n']}")
    ok(q("SELECT count(*), total(sync_version), group_concat(DISTINCT sync_state) FROM qso") == before
       and q("SELECT count(*) FROM location WHERE account_id IS NOT NULL")[0][0] == 0, "database unchanged")
    meth = {m for m, p, s in mock("/__test/log?n=100000")["log"][n_log:]}
    ok(meth == {"GET"}, f"only reads to the mock: {sorted(meth)}")

    print("first sync:")
    rep, tx = sync()
    ok(rep["remote_total"] == exp["remote_total"], f"in Wavelog {rep['remote_total']}")
    ok(rep["linked_now"]["n"] == exp["remote_total"] - exp["inserted"], f"linked {rep['linked_now']['n']}")
    ok(rep["inserted"]["n"] == exp["inserted"], f"inserted {rep['inserted']['n']}")
    ok(rep["link_diffs"] == {"name": 1, "start": 1}, f"differences when linking {rep['link_diffs']}")
    missing = rep["sent_but_missing"]["ex"]
    ok(rep["sent_but_missing"]["n"] == 3 and all(any(m.startswith(o) for m in missing) for o in exp["omitted"]),
       "3 \"uploaded according to QLog\" but absent — the ones left out of the mock")
    ok(rep["no_station_total"] == exp["local_without_station"], f"without a station {rep['no_station_total']}")
    ok(rep["conflicts"]["n"] == 0 and rep["errors"]["n"] == 0, "no conflicts and errors")
    ok(q("SELECT count(*) FROM qso WHERE sync_state = 'missing'")[0][0] == 3, "3 QSOs in the \"missing\" state (to decide)")
    print("   ", tx)

    print("second sync:")
    rep, _ = sync()
    ok(rep["unchanged"] == exp["remote_total"] and rep["posted"]["n"] == rep["patched"]["n"] == 0, f"unchanged {rep['unchanged']}, nothing sent")

    print("changes on both sides:")
    rows = q("SELECT id, uuid, wavelog_id, coalesce(name,''), coalesce(qth,'') FROM qso WHERE wavelog_account_id = ? AND sync_state = 'synced' "
             "AND deleted_at IS NULL ORDER BY id LIMIT 8", acc)
    A, B, C, D, E, F, G, H = rows
    loc_edit = lambda r, **kv: w(f"UPDATE qso SET {', '.join(k + ' = ?' for k in kv)}, sync_version = sync_version + 1, "
                                 f"sync_state = 'queued' WHERE id = ?", *kv.values(), r[0])
    mock("/__test/edit", {"id": A[2], "name": "Remote A"})                          # only in Wavelog
    loc_edit(B, qth="Local QTH B"); mock("/__test/edit", {"id": B[2], "name": "Remote B"})   # different fields → merge
    loc_edit(C, name="Local C"); mock("/__test/edit", {"id": C[2], "name": "Remote C"})      # same field → conflict
    loc_edit(D, name="Local D"); mock("/__test/edit", {"id": D[2], "name": "Remote D"})
    w("UPDATE qso SET deleted_at = '2026-11-20T12:00:00.000Z', sync_version = sync_version + 1, sync_state = 'queued' WHERE id = ?", E[0])
    mock("/__test/delete", {"ids": [F[2]]})                                         # deleted in Wavelog
    loc_edit(G, comment="change G"); mock("/__test/delete", {"ids": [G[2]]})       # deleted there, changed here
    loc_edit(H, comment="retry H"); w("UPDATE qso SET sync_state = 'error', sync_error = 'HTTP 500 (test)' WHERE id = ?", H[0])
    ins = ("INSERT INTO qso (uuid, station_callsign, operator, call, start_utc, end_utc, freq_mhz, band, mode, submode, rst_sent, rst_rcvd, "
           "my_grid, sync_state, source, created_at, updated_at) VALUES (?, 'SQ8BWM', 'SQ8BWM', ?, ?, ?, 14.2, '20m', 'SSB', 'USB', '59', '59', "
           f"'{HOME}', ?, ?, '2026-11-20T12:00:00.000Z', '2026-11-20T12:00:00.000Z')")
    w(ins, "u-new-I", "TE5TNI", "2026-11-20T10:00:00.000Z", "2026-11-20T10:01:00.000Z", "local", "manual")   # new → POST
    w(ins, "u-new-J", "TE5TNJ", "2026-11-20T10:05:00.000Z", None, "off", "manual")                          # "do not send"
    w(ins, "u-new-K", "TE5TNK", "2026-11-20T10:10:00.000Z", None, "local", "qlog")                          # from an import, not sent
    rep, tx = sync()
    print("   ", tx)
    st = lambda r: q("SELECT sync_state, coalesce(name,''), coalesce(qth,''), coalesce(comment,''), deleted_at IS NOT NULL FROM qso WHERE id = ?", r[0])[0]
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    ok(st(A)[:2] == ("synced", "Remote A") and any(A[3] in x or "Remote A" in x for x in rep["remote_edits"]["ex"]), f"A: change from Wavelog applied {st(A)[:2]}")
    ok(st(B)[:3] == ("synced", "Remote B", "Local QTH B") and remote[B[2]]["qth"] == "Local QTH B" and remote[B[2]]["name"] == "Remote B"
       and rep["merged"]["n"] == 1, f"B: merged — name from Wavelog, QTH from here sent {st(B)[:3]} / WL {remote[B[2]]['name']}, {remote[B[2]]['qth']}")
    ok(st(C)[:2] == ("conflict", "Local C") and remote[C[2]]["name"] == "Remote C", f"C: conflict, nothing overwritten {st(C)[:2]}")
    ok(st(D)[0] == "conflict", "D: conflict")
    ok(E[2] not in remote and st(E)[0] == "synced", f"E: deleted here → deleted in Wavelog ({st(E)[0]})")
    ok(st(F)[4] == 1 and rep["remote_deleted"]["n"] == 1, "F: deleted in Wavelog → deletion marker here")
    ok(st(G)[0] == "conflict", f"G: deleted there, changed here → conflict ({st(G)[0]})")
    ok(st(H)[0] == "synced" and remote[H[2]]["comment"] == "retry H", "H: a previously failed change sent again")
    newI = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-new-I'")[0]
    ok(newI[0] == "synced" and newI[1] in remote and remote[newI[1]]["call"] == "TE5TNI", f"I: new one sent (Wavelog #{newI[1]})")
    # the real database has its own "do not send" QSOs — the count in the report is at least 1, not exactly 1
    ok(q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-new-J'")[0] == ("off", None) and rep["not_sent_off"] >= 1,
       f"J: \"do not send\" — not sent (in the report {rep['not_sent_off']})")
    ok(q("SELECT sync_state FROM qso WHERE uuid = 'u-new-K'")[0][0] == "hold" and rep["never_sent_imported"]["n"] == 1, "K: from an import — \"hold\", to decide")
    ok(rep["conflicts"]["n"] == 3 and rep["errors"]["n"] == 0, f"conflicts {rep['conflicts']['n']}, errors {rep['errors']['n']}")

    print("decisions:")
    pend = json.loads(run("--pending").stdout)
    kinds = sorted((p["state"], (p["conflict"] or {}).get("kind", "")) for p in pend)
    ok(kinds == sorted([("conflict", "fields")] * 2 + [("conflict", "deleted_remote")] + [("missing", "")] * 3 + [("hold", "")]),
       f"list to decide: {kinds}")
    cC = next(p for p in pend if p["uuid"] == C[1])["conflict"]
    ok(cC["fields"] == [{"field": "name", "base": C[3], "local": "Local C", "remote": "Remote C"}], f"C: conflict fields {cC['fields']}")
    miss = [p["uuid"] for p in pend if p["state"] == "missing"]
    r = run("--resolve", "keep_mine", f"{C[1]},{miss[0]}", check=False)
    ok(r.returncode != 0 and q("SELECT sync_state FROM qso WHERE id = ?", C[0])[0][0] == "conflict", "a decision not matching the state is rejected, nothing changed")
    for act, ids in [("keep_mine", [C[1]]), ("take_remote", [D[1]]), ("send_again", [G[1]]), ("send", [miss[0], "u-new-K"]), ("off", [miss[1]])]:
        run("--resolve", act, ",".join(ids))
    ok(q("SELECT name, sync_state FROM qso WHERE id = ?", D[0])[0] == ("Remote D", "queued"), "D: the Wavelog version accepted")
    rep, _ = sync()
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    ok(remote[C[2]]["name"] == "Local C" and st(C)[0] == "synced", "C: my version sent")
    ok(st(D)[:2] == ("synced", "Remote D") and remote[D[2]]["name"] == "Remote D", f"D: matches Wavelog {st(D)[:2]}")
    g = q("SELECT sync_state, wavelog_id FROM qso WHERE id = ?", G[0])[0]
    ok(g[0] == "synced" and g[1] != G[2] and g[1] in remote, f"G: sent as new (#{G[2]} → #{g[1]})")
    ok(q("SELECT sync_state FROM qso WHERE uuid = ?", miss[0])[0][0] == "synced" and q("SELECT sync_state FROM qso WHERE uuid = 'u-new-K'")[0][0] == "synced",
       "\"send\": the missing one and the imported one sent")
    ok(q("SELECT sync_state FROM qso WHERE uuid = ?", miss[1])[0][0] == "off", "\"do not send\": stays local")
    left = json.loads(run("--pending").stdout)
    ok([p["uuid"] for p in left] == [miss[2]], f"only the third missing one is left to decide ({len(left)})")
    ok(rep["errors"]["n"] == 0 and rep["conflicts"]["n"] == 0, "no errors and conflicts")

    print("last run:")
    rep, _ = sync()
    ok(rep["posted"]["n"] == rep["patched"]["n"] == rep["deleted_remote"]["n"] == 0 and rep["remote_edits"]["n"] == rep["inserted"]["n"] == 0,
       f"nothing to do (unchanged {rep['unchanged']})")
    acc_row = q("SELECT last_sync IS NOT NULL, last_result FROM account WHERE id = ?", acc)[0]
    ok(acc_row[0] and json.loads(acc_row[1])["pending"] == 1, f"account state saved: {acc_row[1]}")

    print("upload only (like after saving in the window, without fetching the whole log):")
    def push():
        r = run("--sync", "--push", "--json", "--account", str(acc))
        return json.loads(r.stdout.strip().splitlines()[-1])["report"]
    def mock_log_since(n0):
        return [(m, p_) for m, p_, s_ in mock("/__test/log?n=100000")["log"][n0:]]
    rows = q("SELECT id, uuid, wavelog_id, coalesce(name,''), coalesce(qth,'') FROM qso WHERE wavelog_account_id = ? AND sync_state = 'synced' "
             "AND deleted_at IS NULL ORDER BY id LIMIT 3 OFFSET 20", acc)
    Q, R, S = rows
    w(ins, "u-push-1", "TE5TPA", "2026-11-20T18:00:00.000Z", None, "local", "manual")
    w(ins, "u-wsjtx-1", "TE5TPW", "2026-11-20T18:01:00.000Z", None, "local", "wsjtx")   # from WSJT-X — also at once
    loc_edit(Q, qth="Push QTH"); mock("/__test/edit", {"id": Q[2], "name": "Push remote"})     # different fields
    loc_edit(R, name="Push local"); mock("/__test/edit", {"id": R[2], "name": "Push remote R"})  # same field
    loc_edit(S, comment="Push S"); mock("/__test/delete", {"ids": [S[2]]})                      # deleted there
    n0 = len(mock("/__test/log?n=100000")["log"])
    rep = push()
    calls = mock_log_since(n0)
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    p1 = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-push-1'")[0]
    ok(rep["mode"] == "push" and p1[0] == "synced" and p1[1] in remote, f"new one sent at once (#{p1[1]})")
    ok(remote[p1[1]].get("operator") == "SQ8BWM", f"operator reached Wavelog: {remote[p1[1]].get('operator')!r}")
    pw = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-wsjtx-1'")[0]
    ok(pw[0] == "synced" and pw[1] in remote, f"QSO from WSJT-X (source wsjtx) sent at once (#{pw[1]})")
    ok(not any(m == "GET" and "per_page" in p_ for m, p_ in calls), f"without fetching the whole log: {sorted(set(m for m, _ in calls))}, {len(calls)} requests")
    ok(st(Q)[:3] == ("synced", "Push remote", "Push QTH") and remote[Q[2]]["qth"] == "Push QTH" and remote[Q[2]]["name"] == "Push remote"
       and rep["fields_changed"], f"Q: merged (name from Wavelog, QTH from here) {st(Q)[:3]}")
    ok(st(R)[:2] == ("conflict", "Push local") and remote[R[2]]["name"] == "Push remote R", f"R: conflict, Wavelog not overwritten {st(R)[:2]}")
    ok(st(S)[0] == "conflict", f"S: deleted there, changed here → conflict ({st(S)[0]})")
    states = dict(map(tuple, rep["states"]))
    ok(states.get("u-push-1") == "ok" and states.get(R[1]) == "conflict" and not rep["interrupted"], f"states for the window: {len(states)} QSOs")

    print("ADIF import (e.g. from PoLo) and the upload:")
    def adi(name, *recs):
        f = os.path.join(T, name)
        tag = lambda k, v: f"<{k}:{len(v)}>{v} "
        with open(f, "w") as fh:
            fh.write("test\n<ADIF_VER:5>3.1.5 <PROGRAMID:4>test <EOH>\n" + "".join(
                "".join(tag(k, v) for k, v in r.items()) + "<EOR>\n" for r in recs))
        return f
    rec = lambda call, t: {"CALL": call, "QSO_DATE": "20261121", "TIME_ON": t, "BAND": "20m", "FREQ": "14.2", "MODE": "SSB",
                           "RST_SENT": "59", "RST_RCVD": "59", "STATION_CALLSIGN": "SQ8BWM", "MY_GRIDSQUARE": HOME}
    run("--adif-import", adi("polo.adi", rec("TE5TIA", "100000"), rec("TE5TIB", "100500")))
    run("--adif-import", adi("polo-off.adi", rec("TE5TIC", "101000")), "--no-wavelog")
    imp = dict(q("SELECT call, sync_state FROM qso WHERE call IN ('TE5TIA', 'TE5TIB', 'TE5TIC') AND deleted_at IS NULL"))
    ok(imp == {"TE5TIA": "send", "TE5TIB": "send", "TE5TIC": "off"}, f"imported: with Wavelog \"send\", without — \"off\" {imp}")
    rep = push()
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    imp = q("SELECT call, sync_state, wavelog_id FROM qso WHERE call IN ('TE5TIA', 'TE5TIB', 'TE5TIC') AND deleted_at IS NULL ORDER BY call")
    ok([(c_, s_) for c_, s_, _ in imp] == [("TE5TIA", "synced"), ("TE5TIB", "synced"), ("TE5TIC", "off")]
       and all(i_ in remote for c_, s_, i_ in imp if c_ != "TE5TIC") and imp[2][2] is None, f"upload: the two sent at once, the third stays local {imp}")
    run("--adif-import", adi("polo-again.adi", rec("TE5TIA", "100000")))
    ok(q("SELECT count(*) FROM qso WHERE call = 'TE5TIA' AND deleted_at IS NULL")[0][0] == 1, "the same file again — a duplicate, nothing added")

    print("no network:")
    dump = mock("/__test/state")
    srv.terminate(); srv.wait(5)
    rep = push()
    ok(not rep["interrupted"] and rep["errors"]["n"] == 0, "nothing to send and no network — no error")
    w(ins, "u-push-2", "TE5TPB", "2026-11-20T18:05:00.000Z", None, "local", "manual")
    rep = push()
    p2 = q("SELECT sync_state, wavelog_id, sync_error FROM qso WHERE uuid = 'u-push-2'")[0]
    ok(rep["interrupted"] and p2 == ("local", None, None), f"no connection: interrupted, the QSO waits untouched {p2}")
    srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port), "--token", f"{token}=SQ8BWM:1"],
                           stdout=open(os.path.join(T, "mock2.log"), "w"), stderr=subprocess.STDOUT)
    for _ in range(50):
        try:
            mock("/__test/state"); break
        except OSError:
            time.sleep(0.1)
    mock("/__test/seed", {"stations": dump["stations"], "qsos": dump["qsos"]})
    rep = push()
    p2 = q("SELECT sync_state, wavelog_id FROM qso WHERE uuid = 'u-push-2'")[0]
    ok(not rep["interrupted"] and p2[0] == "synced" and any(x["id"] == p2[1] for x in mock("/__test/state")["qsos"]), f"sent once the network is back (#{p2[1]})")
    rep, _ = sync()
    ok(rep["inserted"]["n"] == 0 and rep["posted"]["n"] == 0 and rep["errors"]["n"] == 0, "full run afterwards: no duplicates and errors")

    print("Polish letters (the version with Polish letters goes to Wavelog, ASCII in Wavelog = consistent):")
    w(ins, "u-pl-1", "TE5TPL", "2026-11-20T19:00:00.000Z", None, "local", "manual")
    w("UPDATE qso SET name = 'Łukasz Żółć', name_ascii = 'Lukasz Zolc', qth = 'Gołąb' , qth_ascii = 'Golab' WHERE uuid = 'u-pl-1'")
    rep = push()
    pl = q("SELECT wavelog_id FROM qso WHERE uuid = 'u-pl-1'")[0][0]
    rq = next(x for x in mock("/__test/state")["qsos"] if x["id"] == pl)
    ok(rq["name"] == "Łukasz Żółć" and rq["qth"] == "Gołąb" and rep["stored_differently"]["n"] == 0,
       f"new: to Wavelog with Polish letters ({rq['name']!r}, {rq['qth']!r}), stored byte for byte")
    al = q("SELECT id, uuid, wavelog_id, name, name_ascii FROM qso WHERE wavelog_account_id = ? AND sync_state = 'synced' AND deleted_at IS NULL "
           "AND name_ascii IS NOT NULL AND name_ascii <> name ORDER BY id LIMIT 2", acc)
    (X, Y) = al
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    ok(remote[X[2]]["name"] == X[4], f"from QLog: ASCII version in Wavelog ({X[4]!r}), here {X[3]!r} — counted as consistent")
    # aligning one QSO: field marker (wavelog_force) + queue → PATCH with Polish letters, marker cleared
    w("UPDATE qso SET sync_state = 'queued', sync_version = sync_version + 1, wavelog_force = '[\"name\"]' WHERE id = ?", X[0])
    rep = push()
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    ok(remote[X[2]]["name"] == X[3] and rep["patched"]["n"] == 1 and rep["stored_differently"]["n"] == 0 and st(X)[0] == "synced"
       and q("SELECT wavelog_force FROM qso WHERE id = ?", X[0])[0][0] is None,
       f"alignment: PATCH of the name with Polish letters ({remote[X[2]]['name']!r}), marker cleared")
    mock("/__test/edit", {"id": Y[2], "name": "Changed in WL"})
    rep, _ = sync()
    yv = q("SELECT name, name_ascii, sync_state FROM qso WHERE id = ?", Y[0])[0]
    ok(yv == ("Changed in WL", None, "synced"), f"change in Wavelog: the new value here, ASCII version cleared {yv}")
    # conflicts R and S from the upload part are deliberately unresolved — there must be no new ones (examples are a key +
    # arguments — sync.rs: ex; "deleted in Wavelog but changed here" = deleted_remote_changed_here)
    ok(rep["patched"]["n"] == rep["posted"]["n"] == 0 and rep["conflicts"]["n"] == 2 and all(R[1] != x and "Push" in x or "deleted_remote_changed_here" in x for x in rep["conflicts"]["ex"]),
       f"full run: nothing sent in bulk (unchanged {rep['unchanged']}, changes sent {rep['patched']}, new {rep['posted']}, conflicts {rep['conflicts']})")

    print("Polish letters alignment script (tools/fix-polish-letters.py):")
    SCRIPT = os.path.join(ROOT, "tools/fix-polish-letters.py")
    def align(*extra):
        r = subprocess.run([sys.executable, SCRIPT, "--db", DB, "--account", str(acc), *extra], capture_output=True, text=True,
                           env={**os.environ, "LOG4WAVE_BIN": LOGGER})
        if r.returncode != 0:
            raise SystemExit(f"script: {r.returncode}\n{r.stdout}\n{r.stderr}")
        return r.stdout
    import re as _re
    count = lambda out, label: int(_re.search(label + r": (\d+)", out).group(1))
    before = q("SELECT count(*), total(sync_version) FROM qso")
    out = align()
    n_all = count(out, "to align")
    ok(n_all > 1000 and q("SELECT count(*), total(sync_version) FROM qso") == before and "REPORT" in out,
       f"report: to align {n_all}, database unchanged")
    nb = count(out, "SKIPPED — broken characters, for manual correction") if "broken characters" in out else 0
    # broken texts (tildes from HamQTH) have been fixed — a newer database has none; then there is nothing to check
    ok((nb > 0 and "SQ3XBD" in out) or (nb == 0 and "SQ3XBD" not in out), f"broken texts skipped and listed ({nb}{' — none left in the database' if nb == 0 else ''})")
    out = align("--apply", "--limit", "1", "--send")
    one = q("SELECT id, wavelog_id, name, qth, comment, notes, wavelog_force, sync_state FROM qso WHERE wavelog_account_id = ? "
            "AND sync_version = (SELECT max(sync_version) FROM qso WHERE wavelog_account_id = ?) ORDER BY updated_at DESC LIMIT 1", acc, acc)
    ok(count(out, "changes sent") == 1 and count(out, "stored differently than sent") == 0 and count(out, "still marked") == 0,
       "one QSO: sent, stored as sent, marker gone")
    t0 = time.time()
    out = align("--apply", "--send")
    ok(count(out, "changes sent") == n_all - 1 and count(out, "stored differently than sent") == 0 and count(out, "errors") == 0
       and count(out, "still marked") == 0, f"all: sent {count(out, 'changes sent')}, stored as sent ({time.time() - t0:.0f} s)")
    remote = {x["id"]: x for x in mock("/__test/state")["qsos"]}
    bad = [r_ for r_ in q("SELECT wavelog_id, name, qth, comment, notes, name_ascii, qth_ascii, comment_ascii, notes_ascii FROM qso "
                          "WHERE wavelog_account_id = ? AND sync_state = 'synced' AND deleted_at IS NULL", acc)
           if any(r_[1 + i] and r_[5 + i] and r_[1 + i].strip() != r_[5 + i].strip() and remote[r_[0]][f] not in (r_[1 + i].strip(),)
                  and not ("Ã" in r_[1 + i] or "Å" in r_[1 + i] or "Â" in r_[1 + i])
                  for i, f in enumerate(["name", "qth", "comment", "notes"]))]
    ok(not bad, f"Polish letters in the mock in all aligned QSOs (mismatched: {len(bad)}{', e.g. ' + str(bad[0]) if bad else ''})")
    rep, _ = sync()
    ok(rep["patched"]["n"] == 0 and rep["remote_edits"]["n"] == 0, f"full run afterwards: nothing to do (unchanged {rep['unchanged']})")
    ok(count(align(), "to align") == 0, "report again: to align 0")
finally:
    if acc is not None:
        r = run("--remove-account", str(acc), check=False)
        print("test account:", (r.stdout or r.stderr).strip())
    srv.terminate(); srv.wait(5)
print(f"directory with the database and the mock log: {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
