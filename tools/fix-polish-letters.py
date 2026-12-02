#!/usr/bin/env python3
"""One-off alignment of Polish letters in Wavelog.

QLog sent Wavelog the ASCII versions of name, QTH, comment and notes ("Lukasz"), while the logger keeps the version with
Polish letters ("Łukasz") and the ASCII one next to it (*_ascii columns, schema 5). The script marks QSOs where Wavelog
has EXACTLY the ASCII version (last seen state, `wavelog_snapshot`) with `wavelog_force` + `sync_state = 'queued'` —
sync then sends those fields with Polish letters (PATCH of those fields only; the write is verified: "Wavelog stored
something different than sent"). The marker is cleared after a successful send.

Skips: QSOs that are not "synced" (conflicts, queue, errors), fields where Wavelog has something other than the ASCII
version (changed there — not overwritten), and texts with broken characters (double-encoded UTF-8, e.g. "PaweÅ\\x82") —
those are listed for manual correction.

Usage:
  fix-polish-letters.py --db <log.sqlite> --account <id>                  # report, no changes
  fix-polish-letters.py --db … --account … --apply --limit 1 [--call SQ8V] [--send]   # one (to inspect)
  fix-polish-letters.py --db … --account … --apply [--send]               # all
  --send: after marking, a full sync of this account (`logger --sync --account <id> --json`) and a summary.
  The app may be open, but better close it for --send (otherwise it starts sending on its own too).
"""
import argparse, json, os, sqlite3, subprocess, sys

FIELDS = ["name", "qth", "comment", "notes"]
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOG4WAVE_BIN") or os.path.join(ROOT, "app/src-tauri/target/debug/log4wave")


def broken(s):
    """Double-encoded UTF-8 ("PaweÅ\\x82" = "Paweł") or a replacement character — text for manual correction."""
    if "�" in s:
        return True
    try:
        fixed = s.encode("latin-1").decode("utf-8")
    except (UnicodeEncodeError, UnicodeDecodeError):
        return False
    return fixed != s


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--db", required=True)
    ap.add_argument("--account", type=int, required=True)
    ap.add_argument("--apply", action="store_true", help="mark the QSOs (without it only a report)")
    ap.add_argument("--limit", type=int, default=0, help="at most this many QSOs (e.g. 1 — to inspect in Wavelog)")
    ap.add_argument("--send", action="store_true", help="after marking, a full sync of the account")
    ap.add_argument("--call", help="only QSOs with this callsign (e.g. to inspect one specific QSO)")
    ap.add_argument("--examples", type=int, default=8)
    a = ap.parse_args()
    if a.send and not a.apply:
        sys.exit("--send only together with --apply")

    c = sqlite3.connect(a.db)
    ver = c.execute("PRAGMA user_version").fetchone()[0]
    if ver < 5:
        sys.exit(f"the database has schema {ver} — open it with a new logger first (e.g. `logger --stats --db …`), schema 5 is needed")
    acc = c.execute("SELECT id, name, base_url, last_sync FROM account WHERE id = ?", (a.account,)).fetchone()
    if not acc:
        sys.exit(f"no account {a.account}")
    if not acc[3]:
        sys.exit(f"account \"{acc[1]}\" has not had a full sync yet — run ⟳ first (links QSOs with Wavelog)")
    print(f"account {acc[0]} \"{acc[1]}\" {acc[2]}, last sync {acc[3]}")

    rows = c.execute(
        """SELECT id, uuid, call, start_utc, sync_state, sync_version, wavelog_snapshot,
                  name, qth, comment, notes, name_ascii, qth_ascii, comment_ascii, notes_ascii, wavelog_force
           FROM qso WHERE wavelog_account_id = ? AND wavelog_id IS NOT NULL AND deleted_at IS NULL ORDER BY start_utc""",
        (a.account,)).fetchall()
    todo, per_field = [], {f: 0 for f in FIELDS}
    skip_state, skip_changed, skip_broken = [], [], []
    aligned = 0
    for r in rows:
        (qid, uuid, call, start, state, ver_, snap) = r[:7]
        vals, asc = dict(zip(FIELDS, r[7:11])), dict(zip(FIELDS, r[11:15]))
        snap = json.loads(snap or "{}")
        want = []
        for f in FIELDS:
            v, s = (vals[f] or "").strip(), asc[f]
            if not v or s is None or v == s.strip():
                continue                                   # no Polish letters / no ASCII version
            if (snap.get(f) or "") == v:
                aligned += 1                               # Wavelog already has the version with Polish letters
                continue
            if broken(v):
                skip_broken.append(f"{start[:16]} {call} {f}: {v!r}")
                continue
            if (snap.get(f) or "") != s.strip():
                skip_changed.append(f"{start[:16]} {call} {f}: Wavelog {snap.get(f)!r}, ASCII {s!r}")
                continue
            want.append(f)
        if not want or (a.call and call.upper() != a.call.upper()):
            continue
        if state != "synced":
            skip_state.append(f"{start[:16]} {call} ({state})")
            continue
        todo.append((qid, ver_, want, f"{start[:16]} {call}: " + ", ".join(f"{f} {vals[f]!r}" for f in want)))
        for f in want:
            per_field[f] += 1

    print(f"account QSOs linked with Wavelog: {len(rows)}")
    print(f"fields already aligned (Wavelog has Polish letters): {aligned}")
    print(f"to align: {len(todo)} QSOs (fields: " + ", ".join(f"{f} {n}" for f, n in per_field.items()) + ")")
    for title, lst in [("skipped — state other than \"synced\" (conflict, queue, error)", skip_state),
                       ("skipped — Wavelog has something other than the ASCII version (changed there, not overwritten)", skip_changed),
                       ("SKIPPED — broken characters, for manual correction", skip_broken)]:
        if lst:
            print(f"{title}: {len(lst)}")
            for x in lst[: a.examples if lst is not skip_broken else len(lst)]:
                print("    " + x)
    for x in todo[: a.examples]:
        print("  e.g. " + x[3])
    if not a.apply:
        print("REPORT — nothing changed (to mark: --apply)")
        return
    chosen = todo[: a.limit] if a.limit else todo
    n = 0
    with c:
        for qid, ver_, want, _ in chosen:
            n += c.execute(
                """UPDATE qso SET wavelog_force = ?, sync_state = 'queued', sync_version = sync_version + 1,
                          updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                   WHERE id = ? AND sync_state = 'synced' AND sync_version = ?""",
                (json.dumps(want), qid, ver_)).rowcount
    print(f"marked: {n} of {len(chosen)}" + (" (the rest changed in the meantime — skipped)" if n != len(chosen) else ""))
    for x in chosen[:3]:
        print("    " + x[3])
    if not a.send:
        print("the next sync will send them (⟳ in the app or `logger --sync --account …`)")
        return
    print("full sync of the account …", flush=True)
    r = subprocess.run([LOGGER, "--sync", "--account", str(a.account), "--json", "--db", a.db], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"sync failed:\n{r.stderr[-2000:]}")
    rep = json.loads(r.stdout.strip().splitlines()[-1])["report"]
    left = c.execute("SELECT count(*) FROM qso WHERE wavelog_account_id = ? AND wavelog_force IS NOT NULL", (a.account,)).fetchone()[0]
    print(f"changes sent: {rep['patched']['n']}, stored differently than sent: {rep['stored_differently']['n']}, "
          f"conflicts: {rep['conflicts']['n']}, errors: {rep['errors']['n']}, still marked: {left}")
    for k in ["stored_differently", "conflicts", "errors"]:
        for x in rep[k]["ex"]:
            print(f"    {k}: {x}")


if __name__ == "__main__":
    main()
