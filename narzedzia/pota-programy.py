#!/usr/bin/env python3
"""Lista programów POTA (prefiksy referencji) → plik dla interfejsu.

Użycie: pota-programy.py <programs.json>
  (lista z publicznego API: https://api.pota.app/programs — pobrać i podać ścieżkę)
Zapisuje:
  makieta/adif/pota-programy.js   window.POTA_PROGRAMS = {"prefixes": [...], "date": "...", "source": "..."}
                                  (makieta i aplikacja, ładowane przed app.js)

Po co (28.11.2026, Marek: „DME-46179” ze spota rozpoznane jako POTA — hiszpański dyplom gmin): od 2025 r. wszystkie programy
POTA mają prefiks dwuliterowy (kod kraju ISO: PL, ES, US, CA…), a reguła kształtu „1–4 znaki, myślnik, 4–5 cyfr” łapie też
inne programy. Referencje ze spota — tylko znane prefiksy; pole wpisywane ręcznie — prefiks spoza listy z ostrzeżeniem (stare
referencje z logu, np. K-1234 sprzed zmiany, nie mogą blokować zapisu).
"""
import datetime, json, sys
from pathlib import Path

src = sys.argv[1]
programs = json.loads(Path(src).read_text(encoding="utf-8"))
prefixes = sorted({p["programPrefix"].strip().upper() for p in programs if p.get("programPrefix")})
assert len(prefixes) > 100 and all(p.isalnum() for p in prefixes), "lista programów POTA wygląda na niepełną"
out = {"prefixes": prefixes, "date": datetime.date.today().isoformat(), "source": "https://api.pota.app/programs"}
root = Path(__file__).resolve().parent.parent
dst = root / "makieta/adif/pota-programy.js"
dst.write_text("// Programy POTA (prefiksy referencji) — WYGENEROWANE przez narzedzia/pota-programy.py, nie edytować ręcznie.\n"
               f"window.POTA_PROGRAMS = {json.dumps(out, ensure_ascii=False)};\n", encoding="utf-8")
print(f"{dst}: {len(prefixes)} prefiksów")
