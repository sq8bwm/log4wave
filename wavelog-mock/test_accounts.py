#!/usr/bin/env python3
"""Test of adding accounts (logger --add-account) against the Wavelog mock and an empty database in a new directory.

Bug: the personal SQ8BWA token pasted as the "SN0LPU club token" silently renamed the SQ8BWA account and gave it operator
SQ8BWM. Checks: a new account with an operator, a token of an already known account with an operator → error and the
database unchanged, without an operator → only the token is replaced (name and operator stay), owner = operator → error.
"""
import os, socket, sqlite3, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")
# backend messages in Polish: the checks below match the Polish texts (otherwise the system locale decides)
os.environ["LOG4WAVE_LANG"] = "pl"
# temporary program data directory — the test never touches the real ~/.local/share (a test without --db once moved
# the real data directory during the rename to Log4Wave)
os.environ["XDG_DATA_HOME"] = tempfile.mkdtemp(prefix="logger-test-data.")
T = tempfile.mkdtemp(prefix="logger-test-accounts.")
DB = os.path.join(T, "log.sqlite")
fails = 0


def ok(c, m):
    global fails
    print(("  ✓ " if c else "  ✗ ") + m, flush=True)
    fails += 0 if c else 1

def clear_test_tokens(url):
    """All secret-store entries with the test address (127.0.0.1) — including keys with an operator (schema 12:
    "wavelog:20/SQ8BWM@…"), which the old cleanup by user_id missed (8 such entries were left in a real secret store)."""
    if not url.startswith("http://127.0.0.1:"):
        return
    r = subprocess.run(["secret-tool", "search", "--all", "service", "pl.sq8bwm.log4wave"], capture_output=True, text=True)
    for line in (r.stdout + r.stderr).splitlines():
        if line.startswith("attribute.username = ") and line.endswith("@" + url):
            subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", line.split(" = ", 1)[1]], capture_output=True)



s = socket.socket(); s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]; s.close()
URL = f"http://127.0.0.1:{port}"
BWA1, BWA2, CLUB, BWM = ("wl2_" + c * 40 for c in "abcd")
srv = subprocess.Popen([sys.executable, os.path.join(ROOT, "wavelog-mock/mock.py"), "--port", str(port),
                        "--token", f"{BWA1}=SQ8BWA:8", "--token", f"{BWA2}=SQ8BWA:8", "--token", f"{CLUB}=SN0LPU:20",
                        "--token", f"{BWM}=SQ8BWM:2"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
# secret store: there is no separate collection in the test — tokens go into the real secret store under the mock's address
# (key wavelog:<user_id>@http://127.0.0.1:<port>), so they are removed at the end
try:
    time.sleep(0.8)
    subprocess.run([LOGGER, "--stats", "--db", DB], capture_output=True, check=True)

    def add(token, *extra):
        r = subprocess.run([LOGGER, "--add-account", URL, *extra, "--db", DB], input=token + "\n", capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def accounts():
        return sqlite3.connect(DB).execute("SELECT name, owner, user_id, operator FROM account ORDER BY id").fetchall()

    rc, out = add(BWA1)
    ok(rc == 0 and accounts() == [("SQ8BWA", "SQ8BWA", 8, None)], f"personal account SQ8BWA: {accounts()}")
    rc, out = add(BWA2, "--name", "SN0LPU op SQ8BWM", "--operator", "SQ8BWM")
    ok(rc != 0 and "token osobisty" in out and "SQ8BWA" in out, f"token of a known account with an operator → error: {out.strip()[:160]}")
    ok(accounts() == [("SQ8BWA", "SQ8BWA", 8, None)], "account SQ8BWA unchanged (name, operator)")
    rc, out = add(BWA2)
    ok(rc == 0 and "only the token was replaced" in out and accounts() == [("SQ8BWA", "SQ8BWA", 8, None)], f"without an operator → token replaced: {out.strip()[:120]}")
    rc, out = add(BWM, "--operator", "sq8bwm")
    ok(rc != 0 and "token osobisty" in out and len(accounts()) == 1, f"owner = operator → error: {out.strip()[:120]}")
    # the owner's first token with an operator — without confirmation (--club) nothing is saved (Wavelog does not say whether an account is a club one)
    rc, out = add(CLUB, "--name", "SN0LPU op SQ8BWM", "--operator", " sq8bwm ")
    ok(rc != 0 and "the token belongs to SN0LPU" in out and "--club" in out and len(accounts()) == 1, f"without --club → a question, nothing saved: {out.strip()[:140]}")
    rc, out = add(CLUB, "--name", "SN0LPU op SQ8BWM", "--operator", " sq8bwm ", "--club")
    ok(rc == 0 and accounts()[-1] == ("SN0LPU op SQ8BWM", "SN0LPU", 20, "SQ8BWM"), f"club token: {accounts()[-1]}")
    rc, out = add(CLUB)
    ok(rc == 0 and accounts()[-1] == ("SN0LPU op SQ8BWM", "SN0LPU", 20, "SQ8BWM"), "club token again without an operator → operator and name stay")
    # removing and adding again (a "shortcut" token replacement) — QSO and location links stay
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
    ok(r.returncode == 0 and "SQ8BWA" not in lst and link() == (777, aid, 5) and loc() == (aid, 5), f"removed: gone from the list, links stay {link()} {loc()}")
    rc, out = add(BWA2)
    ok(rc == 0 and "only the token was replaced" in out and c.execute("SELECT id, removed_at FROM account WHERE user_id = 8").fetchone() == (aid, None)
       and link() == (777, aid, 5) and loc() == (aid, 5), f"added again: the same account ({aid}), links untouched")
    # replacing the token from the account tab: same user — new token in the secret store, the rest unchanged; another user's — refused
    def secret(uid):
        return subprocess.run(["secret-tool", "lookup", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True, text=True).stdout.strip()
    before = c.execute("SELECT name, operator, removed_at FROM account WHERE id = ?", [aid]).fetchone()
    r = subprocess.run([LOGGER, "--replace-token", str(aid), "--db", DB], input=BWA1 + "\n", capture_output=True, text=True)
    ok(r.returncode == 0 and "token replaced" in r.stdout and secret(8) == BWA1 and c.execute("SELECT name, operator, removed_at FROM account WHERE id = ?", [aid]).fetchone() == before
       and link() == (777, aid, 5) and loc() == (aid, 5), f"token replaced: new one in the secret store, name and links unchanged ({r.stdout.strip()[:100]})")
    r = subprocess.run([LOGGER, "--replace-token", str(aid), "--db", DB], input=BWM + "\n", capture_output=True, text=True)
    ok(r.returncode != 0 and "acc.err.token_other|SQ8BWM|SQ8BWA" in r.stderr and secret(8) == BWA1, f"another user's token — refused, secret store unchanged ({r.stderr.strip()[:100]})")
    r = subprocess.run([LOGGER, "--replace-token", str(aid), "--db", DB], input="wl0123\n", capture_output=True, text=True)
    ok(r.returncode != 0 and "starego API" in r.stderr, "v1 key — refused without asking Wavelog")
finally:
    srv.terminate()
    for uid in (8, 20, 2):
        subprocess.run(["secret-tool", "clear", "service", "pl.sq8bwm.log4wave", "username", f"wavelog:{uid}@{URL}"], capture_output=True)
    clear_test_tokens(URL)
print(f"directory {T}")
print(f"FAILED: {fails}" if fails else "all OK")
sys.exit(1 if fails else 0)
