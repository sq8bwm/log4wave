#!/usr/bin/env python3
"""Tabela emisji ADIF (Mode Enumeration) ze specyfikacji → plik dla interfejsu i dla części w Rust.

Użycie: adif-emisje.py <ADIF_3xx.htm> <wersja, np. 3.1.8>
  (specyfikacja: https://adif.org/318/ADIF_318.htm — pobrać i podać ścieżkę)
Zapisuje:
  makieta/adif/emisje.js                 window.ADIF_MODES = {…}  (makieta i aplikacja, ładowane przed app.js)
  aplikacja/src-tauri/src/adif_modes.json  ten sam JSON (include_str! w sync.rs)

Struktura: modes = [[MODE, [SUBMODE…]], …] w kolejności specyfikacji; import_only = {stara nazwa: [MODE, SUBMODE]}
(np. PSK31 → PSK/PSK31, C4FM → DIGITALVOICE/C4FM); class = {MODE: PHONE|CW|DIGITAL} (podział DXCC).
Sprawdza: krótkie nazwy (emisja albo podrodzaj) są jednoznaczne, każda nazwa „import-only” ma swoją parę.
"""
import html, json, re, sys
from pathlib import Path

src, version = sys.argv[1], sys.argv[2]
s = Path(src).read_text(encoding="utf-8", errors="replace")
i = s.index('id="Enumeration_Mode"')
table = s[i:s.index("</table>", i)]
# twarde spacje z HTML („VARA&nbsp;HF”) → zwykłe: w pliku ADIF nazwa ma zwykłą spację
cell = lambda c: html.unescape(re.sub(r"<[^>]+>", "", c)).replace("\xa0", " ").strip()
modes, import_only_names = [], []
for row in re.findall(r"<tr[^>]*>(.*?)</tr>", table, re.S)[1:]:
    cells = [cell(c) for c in re.findall(r"<t[hd][^>]*>(.*?)</t[hd]>", row, re.S)]
    name = cells[0]
    if "(import-only)" in name:
        import_only_names.append(name.replace("(import-only)", "").strip())
        continue
    # przecinki, a także nowe linie: w 3.1.8 między „MFSK128” a „MFSK128L” brakuje przecinka (nazwy mają spacje, nie mają \n)
    subs = [x.strip() for x in re.split(r"[,\n]", cells[1]) if x.strip()]
    modes.append([name, subs])

short = {}
for m, subs in modes:
    for n, pair in [(m, [m, ""])] + [(x, [m, x]) for x in subs]:
        if n in short and short[n] != pair:
            sys.exit(f"niejednoznaczna nazwa {n}: {short[n]} i {pair}")
        short[n] = pair
import_only = {}
for n in import_only_names:
    pair = short.get(n)
    if not pair or not pair[1]:
        sys.exit(f"stara nazwa {n} nie jest podrodzajem żadnej emisji")
    import_only[n] = pair
PHONE, CW = {"AM", "FM", "SSB", "DIGITALVOICE"}, {"CW"}
cls = {m: "PHONE" if m in PHONE else "CW" if m in CW else "DIGITAL" for m, _ in modes}
data = {"version": version, "source": f"https://adif.org/{version.replace('.', '')}/ADIF_{version.replace('.', '')}.htm",
        "modes": modes, "import_only": import_only, "class": cls}
root = Path(__file__).resolve().parent.parent
js = root / "makieta" / "adif" / "emisje.js"
js.parent.mkdir(exist_ok=True)
js.write_text("// Emisje ADIF " + version + " (Mode Enumeration) — WYGENEROWANE przez narzedzia/adif-emisje.py, nie edytować ręcznie.\n"
              "window.ADIF_MODES = " + json.dumps(data, ensure_ascii=False) + ";\n", encoding="utf-8")
rs = root / "aplikacja" / "src-tauri" / "src" / "adif_modes.json"
rs.write_text(json.dumps(data, ensure_ascii=False, indent=0) + "\n", encoding="utf-8")
print(f"ADIF {version}: {len(modes)} emisji, {sum(len(x) for _, x in modes)} podrodzajów, {len(import_only)} starych nazw → {js}, {rs}")
