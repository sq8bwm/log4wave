#!/usr/bin/env python3
"""Lista gmin PGA (kod → gmina, powiat, województwo, aktywna) → plik dla interfejsu.

Użycie: pga-gminy.py <lista_pga2.html>
  (pełna lista z http://www.spga.pl/lista_pga2.php — pobrać i podać ścieżkę; spga.pl tylko przez HTTP, certyfikat HTTPS
  serwera jest wystawiony na inną domenę)
Zapisuje:
  makieta/adif/pga-gminy.js   window.PGA_GMINY = {"date": "...", "source": "...", "g": {"AB01": ["Boguszów-Gorce (miasto)",
                              "Wałbrzych", "Dolnośląskie", 1], ...}}   (makieta i aplikacja, ładowane przed app.js)

Po co (1.12.2026, Marek: „lista gmin PGA z nazwami”): przy referencji PGA w formularzu i w spocie — nazwa gminy w dymku,
kod spoza listy z ostrzeżeniem (literówka, gmina zawieszona). PGA — program dyplomowy SPGA.PL (gminy Polski), kod gminy:
2 litery (powiat) + 2 cyfry; 2482 gminy (1.12.2026), w tym 3 zawieszone.
"""
import datetime, html, json, re, sys
from pathlib import Path

src = sys.argv[1]
raw = Path(src).read_bytes()
t = raw.decode("utf-8", errors="replace")
cell = r"\s*<td[^>]*>\s*<a class=text3[^>]*>([^<]*)</td>"
rows = re.findall(r"<tr><td[^>]*>\s*<a class=text3[^>]*>([A-Z]{2}\d{2})</td>" + cell * 4, t)
g = {}
for code, gmina, powiat, woj, aktywna in rows:
    clean = lambda s: re.sub(r"\s+", " ", html.unescape(s)).strip()
    g[code] = [clean(gmina), clean(powiat), clean(woj), 1 if clean(aktywna).lower() == "tak" else 0]
assert len(g) > 2000, f"lista gmin PGA wygląda na niepełną ({len(g)})"
out = {"date": datetime.date.today().isoformat(), "source": "http://www.spga.pl/lista_pga2.php", "g": g}
root = Path(__file__).resolve().parent.parent
dst = root / "makieta/adif/pga-gminy.js"
dst.write_text("// Gminy PGA (kod → gmina, powiat, województwo, aktywna) — WYGENEROWANE przez narzedzia/pga-gminy.py, nie edytować ręcznie.\n"
               f"window.PGA_GMINY = {json.dumps(out, ensure_ascii=False, separators=(',', ':'))};\n", encoding="utf-8")
print(f"{dst}: {len(g)} gmin, nieaktywnych {sum(1 for v in g.values() if not v[3])}")
