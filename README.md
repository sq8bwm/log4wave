# Log4Wave

Logger krótkofalarski na komputer: szybkie wpisywanie łączności, radio przez CAT, praca bez sieci i synchronizacja
z [Wavelogiem](https://github.com/wavelog/wavelog) — Log4Wave to jego rozszerzenie na komputer, nie zamiennik (wysyłki do
serwisów, potwierdzenia i dyplomy zostają w Wavelogu). Niezależny projekt, niezwiązany z Wavelogiem ani z Log4OM.
Polski i angielski interfejs.

> Wczesna wersja, rozwijana na potrzeby autora (SQ8BWM). Działa na co dzień na Linuksie; Windows i macOS budują się
> w GitHub Actions, ale są mniej sprawdzone.

## Co umie

- **Log**: szybki formularz (Tab, skróty), edycja, zmiana masowa, filtrowanie, kolumny do ułożenia, menu pod prawym
  przyciskiem, kilka znaków naraz (dodatkowe znaki do jednej łączności).
- **Wavelog (API v2)**: dwustronna synchronizacja z rozwiązywaniem konfliktów, wysyłka zaraz po zapisie (bez sieci —
  później), konta osobiste i klubowe, lokalizacje (stacje) zakładane i zmieniane z loggera, przenoszenie łączności
  między lokalizacjami.
- **Radio (CAT)** przez rigctld (Hamlib NET; także wfweb / wfview) albo radio przez USB / port COM — Log4Wave sam uruchamia
  rigctld z Hamliba (Windows: w instalatorze): częstotliwość, emisja, moc, strojenie kółkiem
  i pokrętłem, nadawanie (PTT), zegar radia, zasilanie.
- **WSJT-X** (UDP): łączności z WSJT-X / JTDX / MSHV do logu; wysyłka łączności przez UDP (ADIF i „Logged ADIF”).
- **DX Cluster**: lista spotów z kolorami (nowy kraj / nowe pasmo), strojenie kliknięciem, wysyłanie spotów.
- **Mapa** (OpenStreetMap): moje QTH, korespondent i droga po kole wielkim, spoty, wcześniejsze łączności,
  szara strefa; tryb ciemny.
- **Dane o korespondencie** z Waveloga (callbook: HamQTH, QRZ.com), kraj DXCC z tabeli cty.csv.
- **Bezpieczeństwo danych**: baza SQLite, kopie dzienne i przed każdą zmianą schematu, tokeny w systemowym sejfie haseł.
- Pokrętło USB do strojenia (na razie tylko Linux).

## Wymagania

- Linux z WebKitGTK 4.1 (Ubuntu 22.04+, Mint 21+, Debian 12+), Windows 10/11 (WebView2) albo macOS.
- Wavelog z API v2 (gałąź `dev`) — do synchronizacji; bez niego logger działa lokalnie.
- Opcjonalnie: rigctld / wfweb (CAT), WSJT-X, internet (Wavelog, cluster, mapa).

## Pierwsze uruchomienie na Windows

Instalacja, konto Waveloga, radio przez USB (Log4Wave sam uruchamia rigctld z Hamliba — w instalatorze), WSJT-X razem
z Log4Wave: [docs/pierwsze-uruchomienie-windows.md](docs/pierwsze-uruchomienie-windows.md).

## WSJT-X i zapora Windows

Log4Wave odbiera łączności z WSJT-X / JTDX / MSHV przez UDP. Domyślnie nasłuchuje na `127.0.0.1:2237` — to adres i port,
które WSJT-X ma ustawione po instalacji, więc działa bez zmian po obu stronach. Adresy nasłuchu: Ustawienia → UDP.

- **Port zajęty** (pasek stanu: „port zajęty przez inny program?”): na `2237` słucha już np. JTAlert albo GridTracker, a zwykły
  port może mieć tylko jeden program. Wtedy w WSJT-X (Settings → Reporting → UDP Server) ustawić adres multicast, np.
  `224.0.0.222`, port `2239`, i ten sam adres wpisać w Log4Wave oraz w pozostałych programach — multicast słyszą wszystkie naraz.
- **Zapora Windows** pyta o dostęp do sieci, gdy nasłuch obejmuje karty sieciowe (multicast albo adres inny niż `127.0.0.1`).
  Wystarczy zezwolić w **sieciach prywatnych**. Po odmowie logger działa normalnie (Wavelog, CAT, DX Cluster i mapa to
  połączenia wychodzące), tylko łączności z WSJT-X na innym komputerze nie dojdą. Decyzję można zmienić w ustawieniach zapory
  („Zezwalaj aplikacji na dostęp przez Zaporę Windows”).

## Budowanie

```sh
# Linux: biblioteki
sudo apt install libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf
# program do uruchomienia
cargo build --release            # wynik: aplikacja/src-tauri/target/release/log4wave
# instalatory (deb, rpm, AppImage / msi, exe / dmg)
cd aplikacja && npx @tauri-apps/cli@2 build
```

Instalatory dla wszystkich systemów buduje też GitHub Actions (`.github/workflows/wydanie.yml`).

## Struktura

- `aplikacja/src-tauri/` — część systemowa (Rust, Tauri 2): baza, synchronizacja, CAT, UDP, cluster, mapa.
- `aplikacja/ui/` — okno (HTML/JS); źródło w `makieta/` (działa też w przeglądarce, na danych przykładowych).
- `makieta/testy/` — testy okna (Chrome bez okna, `npm install` w tym katalogu, potem `uruchom.sh`).
- `atrapa-wavelog/`, `narzedzia/` — atrapy Waveloga i rigctld oraz testy całości.

## Licencja

GPL-3.0 — zob. [LICENSE](LICENSE).

---

**English:** Log4Wave is an amateur radio logger for the desktop — an offline companion for Wavelog: fast QSO entry,
CAT via rigctld, two-way sync with Wavelog (API v2), WSJT-X UDP, DX Cluster, OpenStreetMap map. Polish and English UI.
Not affiliated with Wavelog or Log4OM. Early version; daily use on Linux, Windows/macOS builds via GitHub Actions.
WSJT-X: listens on 127.0.0.1:2237 by default (WSJT-X's own default); for several programs at once use multicast (e.g. 224.0.0.222:2239) —
on Windows the firewall then asks for network access: allow it for private networks.
Licensed under GPL-3.0.
