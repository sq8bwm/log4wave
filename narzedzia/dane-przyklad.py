#!/usr/bin/env python3
"""Dane przykładowe do makiety dla publicznego repozytorium (25.11): z prywatnego makieta/dane.js (wycinek prawdziwego logu)
robi makieta/dane-przyklad.js — te same godziny, pasma, emisje, kraje i referencje parków (publiczne), ale zmyślone znaki
(TE + litery z skrótu), imiona i QTH z listy, lokator ucięty do 4 znaków. Bez nazwisk, adresów i komentarzy korespondentów.
"""
import hashlib, json, os, re, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
src = open(os.path.join(ROOT, "makieta/dane.js"), encoding="utf-8").read()
qsos = json.loads(re.search(r"const QSOS = (\[.*\]);", src, re.S).group(1))
NAMES = ["Jan", "Anna", "Piotr", "Ewa", "Tomasz", "Maria", "John", "Hans", "Pierre", "Luca", "Jorge", "Olga", "Kenji", "Mike", ""]
QTHS = ["Miasto", "Wieś", "Port", "Las", "Góry", "City", "Town", "Village", "", ""]
def h(x, n): return int(hashlib.sha256(x.encode()).hexdigest(), 16) % n
def fake_call(c):
    s = hashlib.sha256(c.encode()).hexdigest()
    letters = "".join(chr(65 + int(s[i:i + 2], 16) % 26) for i in range(0, 8, 2))
    return "TE" + str(int(s[8], 16) % 10) + letters[:3] + ("/P" if c.endswith("/P") else "")
out = []
for q in qsos:
    q = dict(q)
    real = q["callsign"]
    q["callsign"] = fake_call(real)
    q["name"] = NAMES[h(real + "n", len(NAMES))] if q.get("name") else ""
    q["qth"] = QTHS[h(real + "q", len(QTHS))] if q.get("qth") else ""
    q["grid"] = (q.get("grid") or "")[:4]
    q["comment"] = q["comment"] if q.get("comment") in ("MSHV", "WSJT-X", "JTDX") else ""
    out.append(q)
dst = os.path.join(ROOT, "makieta/dane-przyklad.js")
with open(dst, "w", encoding="utf-8") as f:
    f.write("// Dane przykładowe makiety (zmyślone znaki TE…, imiona i QTH; narzedzia/dane-przyklad.py) — do publicznego repozytorium\n")
    f.write("const QSOS = " + json.dumps(out, ensure_ascii=False) + ";\n")
print(f"{dst}: {len(out)} łączności")
