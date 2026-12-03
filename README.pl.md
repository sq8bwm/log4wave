# Log4Wave

[English](README.md) · **Polski**

Logger krótkofalarski na komputer: szybkie wpisywanie łączności, radio przez CAT, praca bez sieci i synchronizacja
z [Wavelogiem](https://github.com/wavelog/wavelog) — Log4Wave to jego rozszerzenie na komputer, nie zamiennik (wysyłki do
serwisów, potwierdzenia i dyplomy zostają w Wavelogu). Niezależny projekt, niezwiązany z Wavelogiem ani z Log4OM.
Polski i angielski interfejs.

![Log4Wave: formularz wypełniony ze spota POTA, dane korespondenta z mapą, log i lista spotów](docs/screenshot-pl.png)

*Dane przykładowe; wszystkie znaki zmyślone.*

> Wczesna wersja, rozwijana na potrzeby autora (SQ8BWM). Działa na co dzień na Linuksie; Windows i macOS budują się
> w GitHub Actions, ale są mniej sprawdzone.

## Co umie

- **Log**: szybki formularz (Tab, skróty), edycja, zmiana masowa, filtrowanie, kolumny do ułożenia, menu pod prawym
  przyciskiem, kilka znaków naraz (dodatkowe znaki do jednej łączności).
- **Wavelog (API v2)**: dwustronna synchronizacja z rozwiązywaniem konfliktów, wysyłka zaraz po zapisie (bez sieci —
  później), konta osobiste i klubowe, lokalizacje (stacje) zakładane i zmieniane z loggera, przenoszenie łączności
  między lokalizacjami.
- **Radio (CAT)** przez rigctld (Hamlib NET; także wfweb / wfview) albo radio przez USB / port COM — Log4Wave sam uruchamia
  rigctld z Hamliba (Windows: w instalatorze): częstotliwość, emisja, moc, strojenie kółkiem i pokrętłem USB,
  nadawanie (PTT), zegar radia, zasilanie.
- **WSJT-X** (UDP): łączności z WSJT-X / JTDX / MSHV do logu; wysyłka łączności przez UDP (ADIF i „Logged ADIF”).
- **Programy aktywacji**: POTA, WWFF, SOTA, IOTA, LLOTA, PGA, WCA, TOTA — referencje w jednym polu, rozpoznawane też
  w komentarzach spotów. Katalogi referencji (POTA, WWFF, SOTA, IOTA, LLOTA, PGA) program pobiera sam: logger pokazuje
  nazwy referencji, a QTH i lokator wypełnia z referencji (przy kilku — z najmniejszej jednostki, np. rezerwat wewnątrz
  parku krajobrazowego).
- **Spoty**: DX Cluster z kolorami (nowy kraj / nowe pasmo / robiony), strojenie kliknięciem, wysyłanie spotów; także
  spoty z pota.app, wwff.co i llota.app.
- **Mapa** (OpenStreetMap): moje QTH, korespondent i droga po kole wielkim, spoty, wcześniejsze łączności,
  szara strefa; tryb ciemny.
- **Dane o korespondencie** z Waveloga (callbook: HamQTH, QRZ.com), kraj DXCC z tabeli cty.csv.
- **ADIF**: eksport (zaznaczone albo wyszukane łączności; wszystkie pola, pola aktywacji albo własny zestaw) i import
  z innych programów (np. Ham2K PoLo) z podglądem, wykrywaniem duplikatów i wyborem lokalizacji.
- **Bezpieczeństwo danych**: baza SQLite, kopie dzienne i przed każdą zmianą schematu, tokeny w systemowym sejfie haseł.
- Pokrętło USB do strojenia (na razie tylko Linux).

## Wymagania

- Linux z WebKitGTK 4.1 (Ubuntu 22.04+, Mint 21+, Debian 12+, Arch), Windows 10/11 (WebView2) albo macOS.
  Windows 7 i 8 nie są obsługiwane.
- Wavelog 3.2.5 lub nowszy (API v2) — do synchronizacji; bez niego logger działa lokalnie.
- Opcjonalnie: rigctld / wfweb (CAT), WSJT-X, internet (Wavelog, cluster, mapa, katalogi).

## Instalacja

Instalatory buduje GitHub Actions przy każdym wydaniu — [Releases](https://github.com/sq8bwm/log4wave/releases):
`.deb`, `.rpm` i AppImage dla Linuksa, `.msi` / `.exe` dla Windows, `.dmg` dla macOS. Pakiet dla Arch Linuksa
(`log4wave-bin`, AUR) jest w przygotowaniu: [packaging/aur/](packaging/aur/).

Krok po kroku — instalacja na Windows, Linuksie i macOS, konto Waveloga, radio przez USB, WSJT-X razem z Log4Wave,
DX Cluster, referencje: [docs/pierwsze-uruchomienie.md](docs/pierwsze-uruchomienie.md).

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
cargo build --release            # wynik: app/src-tauri/target/release/log4wave
# instalatory (deb, rpm, AppImage / msi, exe / dmg)
cd app && npx @tauri-apps/cli@2 build
```

Instalatory dla wszystkich systemów buduje też GitHub Actions (`.github/workflows/release.yml`, przy znaczniku `v*`).

## Struktura

Kod, komentarze i opisy zmian są po angielsku (starsze opisy zmian — po polsku).

- `app/src-tauri/` — część systemowa (Rust, Tauri 2): baza, synchronizacja, CAT, UDP, cluster, mapa, katalogi.
- `app/ui/` — okno (HTML/JS); źródło w `frontend/` (działa też w przeglądarce, na danych przykładowych).
- `frontend/tests/` — testy okna (Chrome bez okna, `npm install` w tym katalogu, potem `run.sh`); zrzut do README:
  `node screenshot-readme.mjs ../../docs/screenshot-pl.png pl`.
- `wavelog-mock/`, `tools/` — atrapy Waveloga i rigctld oraz testy całości.
- `packaging/aur/` — pakiet dla Arch Linuksa.

## Licencja

GPL-3.0 — zob. [LICENSE](LICENSE).
