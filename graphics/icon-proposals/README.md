# Log4Wave icon proposals

**DECISION: the program uses `knob-k20s` — a 20 px line, shortened from the outside (5 px) and from the inside (10 px)
(20 px turned out better than the briefly used k24); the knob in the radio bar was redrawn to match the icon.
Full icon set: SVG source → 1024 px PNG → `npx @tauri-apps/cli icon … -o <temporary directory>` (from the `app`
directory), then replace only the files listed in `bundle.icon` + `icon.png`; after replacing run `touch src/main.rs` —
otherwise cargo does not embed the new window icon (it does not track icon files).**

Sketches in the colours of the current icon: background #1e1f22, knob ring #4f9cf0, pointer and waves #f0c674.
SVG files are the sources, 256 px PNGs are for viewing; the comparison sheets also show the 32 px size (taskbar).

- `0-current` — the working icon made from the knob (in the program at that time).
- `knob-k20s` — IN THE PROGRAM: 20 px line, shortened on both ends; sheet `icons-k20s.png`.
- `knob-k16`, `knob-k20`, `knob-k24` — the current knob recreated as SVG (k16 = current, 16 px line at 256) and with
  a thicker 20 / 24 px line (to make the line in the icon slightly bolder); sheet `icons-line.png`.
- `1-knob-L` — idea: the knob pointer bent into an L (looks a bit like a clock at 3:00).
- `2-waves-L`, `2b-waves-L`, `2c-waves-L` — idea: two waves and an L (logger). 2b/2c: thicker waves, in phase
  down–up–down–up, thinner L in the middle; 2b with an outline around the L (cuts angular holes — rejected), 2c without.
- `3-L-with-wave` — an L whose base is a wave (needs work).
- `4-knob-with-wave`, `4b`, `4c` — the knob ring with a wave inside; 4b/4c: the wave from the bottom to the top
  (4b — considered the best, its ends touch the ring; 4c — a smaller wave with a gap).
- `5-log-with-wave` — a log sheet with two lines and a wave.

Sheets: `icon-proposals.png` (all), `icons-4-variants.png`, `icons-2-variants.png`.
The final icon is generated from the chosen SVG: `npx @tauri-apps/cli icon <file>.png` (1024 px) — it writes the full set
to `app/src-tauri/icons/`.
