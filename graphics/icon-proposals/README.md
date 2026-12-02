# Propozycje icons Log4Wave

**DECYZJA 29.11.2026 (Marek: „tak zostawiamy”): w programie `knob-k20s` — line 20 px, krótsza od zewnątrz (5 px) i od środka (10 px) (Marek: „miałaś rację, że 20 będzie lepsze”;
wcześniej przez chwilę k24); knob w pasku radia
przerobiona na wzór icons. Komplet ikon: źródło SVG → PNG 1024 px → `npx @tauri-apps/cli icon … -o <katalog tymczasowy>` (z katalogu
`aplikacja`), potem podmienić tylko pliki z listy `bundle.icon` + `icon.png`; po podmianie `touch src/main.rs` — inaczej cargo nie
wbuduje nowej icons okna (nie śledzi plików ikon).**

Szkice z 29.11.2026, kolory obecnej icons: tło #1e1f22, pierścień gałki #4f9cf0, wskaźnik i waves #f0c674.
Pliki SVG to źródła, PNG 256 px do obejrzenia; arkusze porównawcze pokazują też rozmiar 32 px (pasek zadań).

- `0-current` — robocza ikona z gałki (dziś w programie).
- `knob-k20s` — W PROGRAMIE od 29.11: line 20 px, krótsza z obu stron; arkusz `icons-k20s.png`.
- `knob-k16`, `knob-k20`, `knob-k24` — current knob odtworzona jako SVG (k16 = current, line 16 px na 256) i z grubszą
  kreską 20 / 24 px (29.11, Marek: „może w ikonie kreskę minimalnie pogrubić”); arkusz `icons-line.png`.
- `1-knob-L` — pomysł Marka: wskaźnik gałki zagięty w L (wygląda trochę jak zegar na 3:00).
- `2-waves-L`, `2b-waves-L`, `2c-waves-L` — pomysł Marka: dwie waves i L (logger). 2b/2c: waves grubsze, w fazie dół–góra–dół–góra,
  L cieńsze, na środku; 2b z obwódką wokół L (wycina kanciaste dziury — odrzucona), 2c bez obwódki.
- `3-L-with-wave` — L, którego podstawa jest falą (do dopracowania).
- `4-knob-with-wave`, `4b`, `4c` — pierścień gałki z falą w środku; 4b/4c: fala od dołu do szczytu (4b — Marek: „chyba najlepsza”,
  końce dotykają pierścienia; 4c — mniejsza fala z odstępem).
- `5-log-with-wave` — kartka logu z dwiema liniami i falą.

Arkusze: `icon-proposals.png` (wszystkie), `icons-4-variants.png`, `icons-2-variants.png`.
Gotową ikonę generuje się z wybranego SVG: `npx @tauri-apps/cli icon <plik>.png` (1024 px) — zapisuje komplet do
`app/src-tauri/icons/`.
