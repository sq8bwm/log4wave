#!/usr/bin/env python3
"""Jednorazowe wyrównanie polskich liter w Wavelogu (21.11.2026, Marek: „zróbmy skrypt wyrównania”).

QLog wysyłał do Waveloga wersje ASCII imienia, QTH, komentarza i notatek („Lukasz”), a logger trzyma wersję z polskimi
literami („Łukasz”) i obok ASCII (kolumny *_ascii, schemat 5). Skrypt oznacza łączności, w których Wavelog ma DOKŁADNIE
wersję ASCII (ostatnio widziany stan, `wavelog_snapshot`), znacznikiem `wavelog_force` + `sync_state = 'queued'` —
synchronizacja wyśle wtedy te pola z polskimi literami (PATCH tylko tych pól; zapis sprawdzany: „Wavelog zapisał
inaczej, niż wysłano”). Znacznik znika po udanej wysyłce.

Pomija: łączności nie „synced” (konflikty, kolejka, błędy), pola, w których Wavelog ma coś innego niż wersja ASCII
(zmienione tam — nie nadpisuję), oraz teksty z zepsutymi znakami (podwójnie zakodowane UTF-8, np. „PaweÅ\\x82”) —
te wypisuje do ręcznej poprawki.

Użycie:
  wyrownaj-polskie-litery.py --db <log.sqlite> --account <id>                  # raport, bez zmian
  wyrownaj-polskie-litery.py --db … --account … --apply --limit 1 [--call SQ8V] [--send]   # jedna (do obejrzenia)
  wyrownaj-polskie-litery.py --db … --account … --apply [--send]               # wszystkie
  --send: po oznaczeniu pełna synchronizacja tego konta (`logger --sync --account <id> --json`) i podsumowanie.
  Aplikacja może być otwarta, ale na czas --send lepiej ją zamknąć (inaczej sama też zacznie wysyłać).
"""
import argparse, json, os, sqlite3, subprocess, sys

FIELDS = ["name", "qth", "comment", "notes"]
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LOGGER = os.environ.get("LOGGER") or os.path.join(ROOT, "aplikacja/src-tauri/target/debug/log4wave")


def broken(s):
    """Podwójnie zakodowane UTF-8 („PaweÅ\\x82” = „Paweł”) albo znak zastępczy — tekst do ręcznej poprawki."""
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
    ap.add_argument("--apply", action="store_true", help="oznacz łączności (bez tego tylko raport)")
    ap.add_argument("--limit", type=int, default=0, help="najwyżej tyle łączności (np. 1 — do obejrzenia w Wavelogu)")
    ap.add_argument("--send", action="store_true", help="po oznaczeniu pełna synchronizacja konta")
    ap.add_argument("--call", help="tylko łączności z tym znakiem (np. do obejrzenia jednej konkretnej)")
    ap.add_argument("--examples", type=int, default=8)
    a = ap.parse_args()
    if a.send and not a.apply:
        sys.exit("--send tylko razem z --apply")

    c = sqlite3.connect(a.db)
    ver = c.execute("PRAGMA user_version").fetchone()[0]
    if ver < 5:
        sys.exit(f"baza ma schemat {ver} — najpierw otwórz ją nowym loggerem (np. `logger --stats --db …`), potrzebny schemat 5")
    acc = c.execute("SELECT id, name, base_url, last_sync FROM account WHERE id = ?", (a.account,)).fetchone()
    if not acc:
        sys.exit(f"nie ma konta {a.account}")
    if not acc[3]:
        sys.exit(f"konto „{acc[1]}” nie miało jeszcze pełnej synchronizacji — najpierw ⟳ (powiązanie łączności z Wavelogiem)")
    print(f"konto {acc[0]} „{acc[1]}” {acc[2]}, ostatnia synchronizacja {acc[3]}")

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
                continue                                   # brak polskich liter / brak wersji ASCII
            if (snap.get(f) or "") == v:
                aligned += 1                               # Wavelog ma już wersję z polskimi literami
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

    print(f"łączności konta powiązanych z Wavelogiem: {len(rows)}")
    print(f"pola już wyrównane (Wavelog ma polskie litery): {aligned}")
    print(f"do wyrównania: {len(todo)} łączności (pola: " + ", ".join(f"{f} {n}" for f, n in per_field.items()) + ")")
    for title, lst in [("pominięte — stan inny niż „synced” (konflikt, kolejka, błąd)", skip_state),
                       ("pominięte — w Wavelogu coś innego niż wersja ASCII (zmienione tam, nie nadpisuję)", skip_changed),
                       ("POMINIĘTE — zepsute znaki, do ręcznej poprawki", skip_broken)]:
        if lst:
            print(f"{title}: {len(lst)}")
            for x in lst[: a.examples if "zepsute" not in title else len(lst)]:
                print("    " + x)
    for x in todo[: a.examples]:
        print("  np. " + x[3])
    if not a.apply:
        print("RAPORT — nic nie zmieniono (oznaczenie: --apply)")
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
    print(f"oznaczone: {n} z {len(chosen)}" + (" (reszta zmieniła się w międzyczasie — pominięta)" if n != len(chosen) else ""))
    for x in chosen[:3]:
        print("    " + x[3])
    if not a.send:
        print("wyśle je najbliższa synchronizacja (⟳ w programie albo `logger --sync --account …`)")
        return
    print("pełna synchronizacja konta …", flush=True)
    r = subprocess.run([LOGGER, "--sync", "--account", str(a.account), "--json", "--db", a.db], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit(f"synchronizacja nie powiodła się:\n{r.stderr[-2000:]}")
    rep = json.loads(r.stdout.strip().splitlines()[-1])["report"]
    left = c.execute("SELECT count(*) FROM qso WHERE wavelog_account_id = ? AND wavelog_force IS NOT NULL", (a.account,)).fetchone()[0]
    print(f"wysłane zmiany: {rep['patched']['n']}, zapisane inaczej niż wysłane: {rep['stored_differently']['n']}, "
          f"konflikty: {rep['conflicts']['n']}, błędy: {rep['errors']['n']}, nadal oznaczone: {left}")
    for k in ["stored_differently", "conflicts", "errors"]:
        for x in rep[k]["ex"]:
            print(f"    {k}: {x}")


if __name__ == "__main__":
    main()
