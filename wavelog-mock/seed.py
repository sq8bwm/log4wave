#!/usr/bin/env python3
"""Dane dla atrapy: łączności SQ8BWM oznaczone w QLogu jako wysłane (z kopii bazy loggera), z celowymi różnicami.

Wynik (JSON na stdout) idzie do POST /__test/seed. Oczekiwane skutki pierwszej synchronizacji zapisuje do pliku
podanego jako drugi argument — test porównuje z nimi raport.

Stacje użytkownika 1 (SQ8BWM): #5 „Dom” (domowa lokalizacja z bazy próbnej — HOME), #6 „POTA PL-0371” KO01XH z POTA i WWFF,
#7 „Nowe QTH” KO11AA (nowa lokalizacja). Stacja #9 należy do innego użytkownika (nie może być widoczna).
"""
import json, sqlite3, sys

db, expect_path = sys.argv[1], sys.argv[2]
c = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
# domowy lokator z bazy próbnej (aktywna lokalizacja SQ8BWM) — bez wpisywania prawdziwego QTH w kod
HOME = (c.execute("SELECT upper(grid) FROM location WHERE callsign = 'SQ8BWM' AND active = 1").fetchone() or [""])[0]
rows = c.execute("""
    SELECT id, call, start_utc, band, mode, submode, freq_mhz, rst_sent, rst_rcvd, grid, name, qth, comment, notes,
           sota_ref, pota_ref, wwff_ref, iota, sig, sig_info, upper(coalesce(my_grid,'')), upper(coalesce(my_pota_ref,'')),
           name_ascii, qth_ascii, comment_ascii, notes_ascii
    FROM qso WHERE deleted_at IS NULL AND station_callsign = 'SQ8BWM' AND sync_state = 'synced'
    ORDER BY start_utc""").fetchall()

stations = [
    {"id": 5, "user_id": 1, "uuid": "s5", "name": "Dom", "callsign": "SQ8BWM", "gridsquare": HOME[:6], "city": "",
     "dxcc": 269, "cq": 15, "itu": 28, "pota": "", "wwff": "", "sota": "", "sig": "", "sig_info": "", "power": 100, "active": 1},
    {"id": 6, "user_id": 1, "uuid": "s6", "name": "POTA PL-0371", "callsign": "SQ8BWM", "gridsquare": "KO01XH", "city": "",
     "dxcc": 269, "cq": 15, "itu": 28, "pota": "PL-0371", "wwff": "SPFF-0049", "sota": "", "sig": "", "sig_info": "", "power": 50, "active": 0},
    {"id": 7, "user_id": 1, "uuid": "s7", "name": "Nowe QTH", "callsign": "SQ8BWM", "gridsquare": "KO11AA", "city": "",
     "dxcc": 269, "cq": 15, "itu": 28, "pota": "", "wwff": "", "sota": "", "sig": "", "sig_info": "", "power": 100, "active": 0},
    {"id": 9, "user_id": 2, "uuid": "s9", "name": "obca", "callsign": "SP1XX", "gridsquare": "JO00AA", "dxcc": 269, "cq": 15, "itu": 28},
]

# Jak prawdziwy Wavelog po wysyłce z QLoga (próba na serwerze klubowym 20.11): QLog wysyła wersje ASCII pól tekstowych
# (kolumny *_ascii, schemat 5 — baza musi być już otwarta przez logger), Wavelog obcina spacje na końcu, brak częstotliwości zastępuje domyślną dla pasma,
# podrodzaj zapisany przez QLog jako MODE (FT2) trzyma jako parę ADIF (MFSK/FT2), a łączności z lokatorem „KO11”
# (WSJT-X) są przy stacji „Dom” (HOME).
BAND_DEFAULT = {"160m": 1900000, "80m": 3700000, "40m": 7100000, "30m": 10120000, "20m": 14100000, "17m": 18100000,
                "15m": 21100000, "12m": 24930000, "10m": 28100000, "6m": 50100000, "2m": 145500000, "70cm": 432088000}
MFSK_SUBS = {"FT4", "FT2", "JS8", "Q65", "FST4"}
wl_text = lambda intl, ascii_: (ascii_ if isinstance(ascii_, str) else intl or "").strip() or None
qsos, skipped_loc = [], 0
omit, renamed, shifted = [], None, None
for i, r in enumerate(rows):
    (_id, call, start, band, mode, sub, f, rs, rr, grid, name, qth, com, notes, sota, pota, wwff, iota, sig, info, mg, mp,
     a_name, a_qth, a_com, a_notes) = r
    name, qth, com, notes = wl_text(name, a_name), wl_text(qth, a_qth), wl_text(com, a_com), wl_text(notes, a_notes)
    if (mode or "").upper() in MFSK_SUBS and not sub:
        mode, sub = "MFSK", mode.upper()
    if (mg.startswith(HOME[:6]) or mg == HOME[:4]) and not mp:
        sid = 5
    elif mg.startswith("KO01XH") and mp == "PL-0371":
        sid = 6
    else:
        skipped_loc += 1     # lokalizacje bez stacji (KO11, LLOTA) — w raporcie jako „bez stacji”
        continue
    d = start.replace("T", " ")[:19]
    rec = {"station_id": sid, "call": call, "qso_date": d, "band": (band or "").lower(), "mode": mode, "submode": sub or "",
           "freq": int(round(f * 1e6)) if f else BAND_DEFAULT.get((band or "").lower(), 0), "rst_sent": rs, "rst_rcvd": rr, "gridsquare": grid, "name": name, "qth": qth,
           "comment": com, "notes": notes, "sota_ref": sota, "pota_ref": pota, "wwff_ref": wwff, "iota": iota, "sig": sig, "sig_info": info}
    n = len(qsos)
    if i in (100, 2000, 15000):
        omit.append(f"{d} {call}")
        continue
    if n == 500 and renamed is None and name:
        rec["name"] = name + " (WL)"
        renamed = f"{d} {call}"
    if shifted is None and n > 3000 and d[17:19] >= "40":        # +30 s → następna minuta (dopasowanie ±1 min)
        sec = int(d[17:19]) + 30 - 60
        mm = int(d[14:16]) + 1
        if mm < 60:
            rec["qso_date"] = f"{d[:14]}{mm:02d}:{sec:02d}"
            shifted = f"{d} {call} → {rec['qso_date']}"
    qsos.append(rec)

for k, call in enumerate(["TE5TAA", "TE5TAB"]):
    qsos.append({"station_id": 5, "call": call, "qso_date": f"2026-11-18 20:0{k}:00", "band": "40m", "mode": "SSB", "submode": "LSB",
                 "freq": 7150000 + k * 1000, "rst_sent": "59", "rst_rcvd": "57", "gridsquare": "KO22", "name": "Test", "qth": "",
                 "comment": "tylko w Wavelogu", "notes": None, "sota_ref": None, "pota_ref": None, "wwff_ref": None, "iota": None,
                 "sig": None, "sig_info": None})

json.dump({"stations": stations, "qsos": qsos}, sys.stdout)
json.dump({"remote_total": len(qsos), "omitted": omit, "renamed": renamed, "shifted": shifted, "inserted": 2,
           "local_without_station": skipped_loc}, open(expect_path, "w"), ensure_ascii=False, indent=1)
