# Log4Wave — first start

**English** · [Polski](pierwsze-uruchomienie.md)

Log4Wave is a desktop logger that works together with Wavelog: you log QSOs on your computer (also without internet),
and the program uploads them to Wavelog and fetches changes from there. This is an early version — feedback and bug
reports are very welcome ([reporting problems](#reporting-problems)).

Installation: [Windows](#installing-on-windows) · [Linux](#installing-on-linux) · [macOS](#installing-on-macos).
The remaining steps are the same everywhere; where systems differ, there are separate paragraphs.

## 1. Installation

Installers are on the [Releases](https://github.com/sq8bwm/log4wave/releases) page (the „Assets” section below the
release notes).

### Installing on Windows

Windows 10 or 11, 64-bit (Windows 7 and 8 are not supported).

1. Download and run `Log4Wave_0.1.3_x64-setup.exe`.
2. Windows may show „Windows protected your PC” (the program is not digitally signed yet): click „More info”, then
   „Run anyway”.
3. The installer asks nothing else; a „Log4Wave” shortcut appears in the Start menu and on the desktop.

### Installing on Linux

WebKitGTK 4.1 is required — it is in Ubuntu 22.04 and later, Mint 21+, Debian 12+, Fedora, Arch.

- **Ubuntu, Mint, Debian:** download `log4wave_0.1.3_amd64.deb` and install it (apt pulls in missing libraries):

  ```sh
  sudo apt install ./log4wave_0.1.3_amd64.deb
  ```

- **Fedora, openSUSE:** `log4wave-0.1.3-1.x86_64.rpm`:

  ```sh
  sudo dnf install ./log4wave-0.1.3-1.x86_64.rpm
  ```

- **Arch Linux:** an AUR package `log4wave-bin` is being prepared; use the AppImage until then.
- **Other distributions — AppImage** (no installation, libraries included): download `log4wave_0.1.3_amd64.AppImage`,
  make it executable and run it. AppImage needs FUSE 2 (Ubuntu 22.04: `sudo apt install libfuse2`, Ubuntu 24.04:
  `libfuse2t64`).

  ```sh
  chmod +x log4wave_0.1.3_amd64.AppImage
  ./log4wave_0.1.3_amd64.AppImage
  ```

After installing the `.deb` or `.rpm`, the program is in the menu (Accessories / Utilities) and in the terminal as
`log4wave` (`log4wave --version` prints the version).

### Installing on macOS

There are two builds: `Log4Wave_0.1.3_aarch64.dmg` for Macs with Apple silicon (M1 and later) and
`Log4Wave_0.1.3_x64.dmg` for Intel Macs. **The macOS build has not been tried on a real Mac yet** — any feedback helps.

1. Open the `.dmg` and drag Log4Wave to Applications.
2. The program is not signed by Apple yet, so macOS stops it on first launch:
   - „cannot be verified” / „Apple could not verify…”: **System Settings → Privacy & Security** → at the bottom
     „Log4Wave was blocked…” → **„Open Anyway”**;
   - „Log4Wave is damaged and can't be opened” (it is not damaged — this is how macOS treats an unsigned program
     downloaded from the internet): in Terminal run

     ```sh
     xattr -dr com.apple.quarantine /Applications/Log4Wave.app
     ```

     and launch it again.
3. When macOS asks about access to the **local network**, allow it (needed when Wavelog, rigctld or WSJT-X run on
   another computer at home).

### New versions

The program name and version are shown at the bottom right of the window. Log4Wave checks at startup and once a day
whether there is a newer release on GitHub — if so, the text turns red; clicking it opens **⚙ → About** with the
download link. The program does not update itself: download the new installer (or package) and install it over the old
version — the database, settings and tokens stay. The check can be turned off on the same tab.

## 2. Where the data is

Database, backups and the `log4wave.log` file:

| System  | Directory                                               |
|---------|---------------------------------------------------------|
| Windows | `%APPDATA%\pl.sq8bwm.log4wave`                          |
| Linux   | `~/.local/share/pl.sq8bwm.log4wave`                     |
| macOS   | `~/Library/Application Support/pl.sq8bwm.log4wave`      |

The easiest way to open it: **⚙ → About → „📂 Show log and data”** (the program version is shown there too).
The database is backed up automatically once a day and before every database structure change in an update
(subdirectory `backups/`; up to version 0.1.1 it was called `kopie/` — renamed by the program at the next start).

## 3. Wavelog account

Sync needs Wavelog 3.2.5 or later (API v2). Without Wavelog the logger works locally.

1. In Wavelog: account menu → **API** → section **„API Tokens (API v2)”** → **„+ Create…”**.
2. Tick the permissions `qso:read`, `qso:write`, `qso:delete`, `station:read` and `station:write`.
3. Copy the token (it starts with `wl2_`) — Wavelog shows it only once.
4. In Log4Wave: **⚙ → Wavelog** → Wavelog server address, token; **leave „Operator” empty** (it is only for a club
   station token) → **„Add”**.
5. On the account card click **„First (trial)”**. The trial saves nothing — it shows a report: how many QSOs are in
   Wavelog, how many will be downloaded, which locations will be created. If it looks right — **„Sync for real”**.

The token is not stored in a file but in the system password store. To replace it: the **🔑 Token** button on the
account card.

- **Windows:** Credential Manager.
- **macOS:** Keychain. On first access macOS may ask for permission — „Always Allow”.
- **Linux:** a Secret Service provider — GNOME Keyring (GNOME, Cinnamon, MATE, usually XFCE too), KWallet in KDE Plasma
  or KeePassXC with Secret Service integration enabled. Without any of them Log4Wave cannot keep the token (message
  starting with „password vault”) — install `gnome-keyring`.

## 4. Radio over USB

Log4Wave starts rigctld from Hamlib itself and stops it on exit. The other option is rigctld or wfweb / wfview started
separately (**Source: „rigctld”**, address `127.0.0.1:4532`).

First Hamlib and access to the port:

- **Windows:** rigctld comes with the installer. You only need the radio's USB driver (Yaesu: Silicon Labs CP210x from
  Yaesu's website). Ports are called `COM5`, `COM6`…
- **Linux:** install Hamlib — Ubuntu / Debian: `sudo apt install libhamlib-utils`, Fedora: `sudo dnf install hamlib`,
  Arch: `sudo pacman -S hamlib`. USB drivers are in the kernel. Your user needs access to serial ports:
  `sudo usermod -aG dialout $USER` (Arch: group `uucp`), then log out and in again. Ports are `/dev/ttyUSB0`,
  `/dev/ttyACM0` or stable names in `/dev/serial/by-id`.
- **macOS:** install Hamlib with [Homebrew](https://brew.sh): `brew install hamlib` (Log4Wave finds it in
  `/opt/homebrew/bin` or `/usr/local/bin`, MacPorts in `/opt/local/bin` too). Yaesu: Silicon Labs CP210x driver.
  Ports are `/dev/cu.…`, e.g. `/dev/cu.SLAB_USBtoUART`.

FTX-1 is in Hamlib since 4.7 (the Windows installer has 4.7.2; Ubuntu 24.04 ships the older 4.5.5).

Then in the program:

1. Connect the radio with a USB cable and switch it on.
2. **⚙ → Radio (CAT)** → Source: **„radio via USB / COM port”**.
3. **Radio:** start typing the name and pick it from the list, e.g. „Yaesu FTDX-10 (1042)”, „Yaesu FTX-1 (1051)”,
   „Yaesu FT-991 (1035)” (also for FT-991A), „Icom IC-7300 (3073)”.
4. **Port:** Yaesu radios with USB have two ports — CAT is on the first: on Windows the one described as
   **„Enhanced COM Port”**, on Linux the `/dev/serial/by-id` name ending with **`-if00-port0`**. The list below the field
   shows ports with names; after connecting the radio click **↻**.
5. **Speed:** as set in the radio menu (CAT RATE), e.g. 38400.
6. **„Apply”**. „Connected: … · frequency · mode” appears below the button.

If the radio does not answer, Log4Wave says what to check (port, speed, radio switched on, port used by another
program). FTX-1 support in Hamlib is marked „Beta” — if something behaves oddly (modes, power, transmit), let me know.

Right-click on the radio bar: **„Reconnect to the radio”** (e.g. after plugging the cable in again or restarting wfweb),
**„Disconnect the radio for a while”** — the port is free for another program (e.g. the radio maker's software) until you
choose „Connect to the radio” or start Log4Wave again; also recent frequencies (with the mode), copying the frequency,
a spot on the radio's frequency and the knob step.

When the radio is off (e.g. wfweb with the IC-7300 switched off), the bar shows „radio off” and Log4Wave does not change
the frequency, mode or power — the changes would not arrive, or the radio would carry them out only after switching on.

## 5. WSJT-X together with Log4Wave

Only one program can open the radio's port, so WSJT-X reaches the radio through Log4Wave:

- WSJT-X → Settings → Radio: **Rig: „Hamlib NET rigctl”**, **Network Server: `127.0.0.1:4532`**
  (start Log4Wave first).
- WSJT-X → Settings → Reporting → **UDP Server: `127.0.0.1`, port `2237`** (WSJT-X's default) — QSOs from WSJT-X land
  in the Log4Wave log by themselves.

If another program (JTAlert, GridTracker) already listens on port `2237`, use a multicast address — details and the
Windows firewall: [README](../README.md#wsjt-x-and-the-windows-firewall). On macOS with the firewall on, the system
asks whether Log4Wave may accept incoming connections — allow it if WSJT-X runs on another computer.

## 6. DX Cluster

**⚙ → DX Cluster** → **„Login callsign”**: your callsign with a different suffix than in other programs (e.g.
`SP8X-3`), otherwise the cluster drops one of the connections.

POTA, WWFF and LLOTA activations often do not reach the cluster — in the same section you can turn on **spots from
the programs' websites** (pota.app, wwff.co, llota.app; read every minute). Quickest: right-click the spot list →
„Spots from POTA / WWFF / LLOTA”. Such a spot has a source letter next to the callsign (P, W, L); clicking it puts the
reference into the form.

The same menu turns off just the DX Cluster connection (spots from the websites stay) or the whole spots window; the
same switches are in **⚙ → DX Cluster** and both places show the same state. Hovering over a spot shows the names of
parks, areas and summits from the catalogs when the reference is in the spot's comment.

## 7. Program references

The references field in the form takes several at once, e.g. `PL-0371 SPFF-0049 LLPL-0137` — POTA, WWFF, SOTA, IOTA
and LLOTA are recognised by the shape of the number; for PGA, WCA and TOTA put the program name before the number
(`PGA UL02`, `WCA SP-01234`). Names of parks, areas, summits, lakes and municipalities appear in a tooltip — in the form
and in the log. A reference missing from the catalog gives a warning (typo? removed from the program?), but you can
still save it.

QTH and locator are filled from the reference, and with several — from the smallest unit (e.g. a nature reserve inside
a landscape park). A locator given in the spot takes precedence, and whatever you type yourself is kept.

The program downloads the catalogs by itself about 20 seconds after the first start (about 70 MB in total, then once
every 30 days); status and the „Refresh catalogs now” button — **⚙ → General**.

## 8. ADIF export and import

**Export** — for sending an activation log (POTA, WWFF, SOTA, LLOTA) or for another program. Select QSOs in the log
(Ctrl+A — all visible ones) or just search, e.g. for a park number — the **„ADIF (n) ↓”** button appears above the log
(also in the right-click menu). Choose **all fields**, **activation** (only the fields an activation log needs) or your
**own set** of fields. By default the file has no national characters, as the ADIF standard requires; with them
(UTF-8) — for programs that support it (e.g. Wavelog). The suggested name has the station callsign, the QSO date, the
number of QSOs and the export time (UTC), e.g. `SQ8BWM@PL-0371_20261119_6-QSO_20261203-1015.adi` for one activation on
one day. When the export has several station callsigns (e.g. your own and a club one), you can save **a separate file
for each callsign** — the program then asks for a folder and never overwrites a file that is already there.

**Import** — QSOs logged in another program, e.g. Ham2K PoLo on a phone: the **„Import ADIF…”** button above the log.
Before anything is saved, the dialog shows how many QSOs are new, how many are already in the log (they are skipped) and
which location each group goes to — an existing one, or a new one made from the file's locator and references. You can
change the station callsign for all QSOs, append something to the comment, set any field (always, only when empty, or
appended) and decide whether the QSOs go to Wavelog. QSOs Wavelog already has (e.g. sent from PoLo) are not duplicated —
the program finds and links them.

## 9. Wrong callsign, location or operator

A QSO saved under the wrong callsign (e.g. yours instead of your partner's), at the wrong location (an activation saved
as home) or with the wrong operator: select it (or several) and choose **„Move”** in the selection bar or the
right-click menu — or change „My call”, „Location” and „Operator” in the edit dialog. On a callsign with a personal
Wavelog account the operator is always its owner.

QSOs not yet in Wavelog change at once. QSOs already in Wavelog move there too — the program shows the plan first:
- to another Wavelog station (another location or another account): first sent to the new one, and only after Wavelog
  accepts it deleted from the old one — nothing is lost when the new account refuses;
- on the same club station, when only the operator changes: deleted and sent again with the new operator's token.

QSOs already uploaded to online logbooks or confirmed (LoTW, eQSL, QRZ.com…) are left untouched, with the reason — their
state in Wavelog must not be lost.

## Reporting problems

Describe what you did and what happened; attach `log4wave.log` (⚙ → About → „📂 Show log and data”; the program's
log — no tokens or passwords) and give the version and your system (⚙ → About, or in the help window, F1).
A screenshot helps too. Reports: [Issues](https://github.com/sq8bwm/log4wave/issues) or directly to SQ8BWM.
