# Log4Wave

**English** · [Polski](README.pl.md)

A desktop amateur radio logger: fast QSO entry, radio control over CAT, offline work and two-way sync with
[Wavelog](https://github.com/wavelog/wavelog). Log4Wave is a desktop companion for Wavelog, not a replacement — uploads to
online services, confirmations and awards stay in Wavelog. Independent project, not affiliated with Wavelog or Log4OM.
English and Polish user interface.

![Log4Wave: QSO form filled from a POTA spot, station info with map, log and spot list](docs/screenshot-en.png)

*Example data; all callsigns are made up.*

> Early version, developed for the author's own use (SQ8BWM). Used daily on Linux; Windows and macOS are built in GitHub
> Actions and see less testing.

## Features

- **Log**: fast entry form (Tab, keyboard shortcuts), editing, bulk changes, filtering, configurable columns,
  context menus, several callsigns at once (one QSO logged for a second callsign too).
- **Wavelog (API v2)**: two-way sync with conflict resolution, upload right after saving (later when offline),
  personal and club accounts, stations (locations) created and changed from the logger, moving QSOs between locations.
- **Radio (CAT)** via rigctld (Hamlib NET; also wfweb / wfview) or a radio on USB / COM port — Log4Wave starts rigctld from
  Hamlib itself (bundled with the Windows installer): frequency, mode, power, tuning with the mouse wheel and a USB knob,
  transmit (PTT), radio clock, power on/off.
- **WSJT-X** (UDP): QSOs from WSJT-X / JTDX / MSHV go straight to the log; QSOs can also be forwarded over UDP (ADIF and
  „Logged ADIF”).
- **Activity programs**: POTA, WWFF, SOTA, IOTA, LLOTA, PGA, WCA, TOTA — references in one field, recognised also
  from spot comments. Reference catalogs (POTA, WWFF, SOTA, IOTA, LLOTA, PGA) are downloaded by the program: reference
  names are shown in the logger, and QTH and locator are filled from the reference (the smallest unit when there are several, e.g.
  a reserve inside a landscape park).
- **Spots**: DX Cluster with colours (new country / new band / worked), tuning by click, sending spots; also spots
  from pota.app, wwff.co and llota.app.
- **Map** (OpenStreetMap): my QTH, the other station and the great-circle path, spots, earlier QSOs, grey line;
  dark mode.
- **Station info** from Wavelog (callbook: HamQTH, QRZ.com), DXCC country from cty.csv.
- **ADIF**: export (selected or searched QSOs; all fields, activation fields or an own set) and import from other
  programs (e.g. Ham2K PoLo) with a preview, duplicate detection and a choice of location.
- **Data safety**: SQLite database, daily backups and a backup before every schema change, tokens in the system
  password store.
- USB tuning knob (Linux only for now).

## Requirements

- Linux with WebKitGTK 4.1 (Ubuntu 22.04+, Mint 21+, Debian 12+, Arch), Windows 10/11 (WebView2) or macOS.
  Windows 7 and 8 are not supported.
- Wavelog 3.2.5 or later (API v2) for sync; without it the logger works locally.
- Optional: rigctld / wfweb (CAT), WSJT-X, internet (Wavelog, cluster, map, catalogs).

## Installation

Installers are built by GitHub Actions for every release — see [Releases](https://github.com/sq8bwm/log4wave/releases):
`.deb`, `.rpm` and AppImage for Linux, `.msi` / `.exe` for Windows, `.dmg` for macOS. An Arch Linux package
(`log4wave-bin`, AUR) is being prepared in [packaging/aur/](packaging/aur/).

Step by step — installation on Windows, Linux and macOS, Wavelog account, radio over USB, WSJT-X together with Log4Wave,
DX Cluster, references: [docs/first-start.md](docs/first-start.md).

## WSJT-X and the Windows firewall

Log4Wave receives QSOs from WSJT-X / JTDX / MSHV over UDP. By default it listens on `127.0.0.1:2237` — the address and port
WSJT-X uses after installation, so nothing needs changing on either side. Listening addresses: Settings → UDP.

- **Port in use** (status bar: „port in use by another program?”): something else, e.g. JTAlert or GridTracker, already
  listens on `2237`, and an ordinary port can belong to one program only. Set a multicast address in WSJT-X (Settings →
  Reporting → UDP Server), e.g. `224.0.0.222`, port `2239`, and enter the same address in Log4Wave and the other programs —
  all of them hear multicast at once.
- **Windows firewall** asks for network access when listening covers network adapters (multicast or an address other than
  `127.0.0.1`). Allowing it for **private networks** is enough. If refused, the logger works normally (Wavelog, CAT,
  DX Cluster and the map are outgoing connections); only QSOs from WSJT-X on another computer will not arrive.

## Building

```sh
# Linux: libraries
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
# the program
cargo build --release            # result: app/src-tauri/target/release/log4wave
# installers (deb, rpm, AppImage / msi, exe / dmg)
cd app && npx @tauri-apps/cli@2 build
```

GitHub Actions builds installers for all systems too (`.github/workflows/release.yml`, on a `v*` tag).

## Layout

The code, comments and commit messages are in English (older commit messages are in Polish).

- `app/src-tauri/` — the backend (Rust, Tauri 2): database, sync, CAT, UDP, cluster, map, catalogs.
- `app/ui/` — the window (HTML/JS); the source is `frontend/` (it also runs in a browser on example data).
- `frontend/tests/` — UI tests (headless Chrome; `npm install` in that directory, then `run.sh`).
- `wavelog-mock/`, `tools/` — Wavelog and rigctld mocks, end-to-end tests.
- `packaging/aur/` — Arch Linux package.

## License

GPL-3.0 — see [LICENSE](LICENSE).

The Windows installer includes unmodified rigctld and libraries from the official Hamlib release (GPL / LGPL); versions,
licenses and links to their source code are in `hamlib/THIRD-PARTY.txt` next to the program
([packaging/windows/hamlib-THIRD-PARTY.txt](packaging/windows/hamlib-THIRD-PARTY.txt)).
