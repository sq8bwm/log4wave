# Propozycje ikony Log4Wave

**DECYZJA 29.11.2026 (Marek: „tak zostawiamy”): w programie `gałka-k20s` — kreska 20 px, krótsza od zewnątrz (5 px) i od środka (10 px) (Marek: „miałaś rację, że 20 będzie lepsze”;
wcześniej przez chwilę k24); gałka w pasku radia
przerobiona na wzór ikony. Komplet ikon: źródło SVG → PNG 1024 px → `npx @tauri-apps/cli icon … -o <katalog tymczasowy>` (z katalogu
`aplikacja`), potem podmienić tylko pliki z listy `bundle.icon` + `icon.png`; po podmianie `touch src/main.rs` — inaczej cargo nie
wbuduje nowej ikony okna (nie śledzi plików ikon).**

Szkice z 29.11.2026, kolory obecnej ikony: tło #1e1f22, pierścień gałki #4f9cf0, wskaźnik i fale #f0c674.
Pliki SVG to źródła, PNG 256 px do obejrzenia; arkusze porównawcze pokazują też rozmiar 32 px (pasek zadań).

- `0-obecna` — robocza ikona z gałki (dziś w programie).
- `gałka-k20s` — W PROGRAMIE od 29.11: kreska 20 px, krótsza z obu stron; arkusz `ikony-k20s.png`.
- `gałka-k16`, `gałka-k20`, `gałka-k24` — obecna gałka odtworzona jako SVG (k16 = obecna, kreska 16 px na 256) i z grubszą
  kreską 20 / 24 px (29.11, Marek: „może w ikonie kreskę minimalnie pogrubić”); arkusz `ikony-kreska.png`.
- `1-gałka-L` — pomysł Marka: wskaźnik gałki zagięty w L (wygląda trochę jak zegar na 3:00).
- `2-fale-L`, `2b-fale-L`, `2c-fale-L` — pomysł Marka: dwie fale i L (logger). 2b/2c: fale grubsze, w fazie dół–góra–dół–góra,
  L cieńsze, na środku; 2b z obwódką wokół L (wycina kanciaste dziury — odrzucona), 2c bez obwódki.
- `3-L-z-falą` — L, którego podstawa jest falą (do dopracowania).
- `4-gałka-z-falą`, `4b`, `4c` — pierścień gałki z falą w środku; 4b/4c: fala od dołu do szczytu (4b — Marek: „chyba najlepsza”,
  końce dotykają pierścienia; 4c — mniejsza fala z odstępem).
- `5-log-z-falą` — kartka logu z dwiema liniami i falą.

Arkusze: `ikony-propozycje.png` (wszystkie), `ikony-4-warianty.png`, `ikony-2-warianty.png`.
Gotową ikonę generuje się z wybranego SVG: `npx @tauri-apps/cli icon <plik>.png` (1024 px) — zapisuje komplet do
`aplikacja/src-tauri/icons/`.
