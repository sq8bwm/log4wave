# Log4Wave — pierwsze uruchomienie

[English](first-start.md) · **Polski**

Log4Wave to logger na komputer, który pracuje razem z Wavelogiem: łączności zapisujesz u siebie (także bez internetu),
a program sam je wysyła do Waveloga i pobiera stamtąd zmiany. To wczesna wersja — uwagi i błędy bardzo się przydadzą
([zgłaszanie uwag](#zgłaszanie-uwag)).

Instalacja: [Windows](#instalacja-na-windows) · [Linux](#instalacja-na-linuksie) · [macOS](#instalacja-na-macos).
Dalsze kroki są wspólne; tam, gdzie systemy się różnią, są osobne akapity.

## 1. Instalacja

Pliki instalacyjne są na stronie [Releases](https://github.com/sq8bwm/log4wave/releases) (sekcja „Assets” pod opisem
wersji).

### Instalacja na Windows

Windows 10 albo 11, 64-bitowy (Windows 7 i 8 nie są obsługiwane).

1. Pobierz i uruchom `Log4Wave_0.1.3_x64-setup.exe`.
2. Windows może pokazać okno „System Windows chronił ten komputer” (program nie ma jeszcze podpisu cyfrowego):
   kliknij „Więcej informacji”, potem „Uruchom mimo to”.
3. Instalator nie pyta o nic więcej; skrót „Log4Wave” pojawi się w menu Start i na pulpicie.

### Instalacja na Linuksie

Potrzebny WebKitGTK 4.1 — jest w Ubuntu 22.04 i nowszych, Mint 21+, Debianie 12+, Fedorze, Archu.

- **Ubuntu, Mint, Debian:** pobierz `log4wave_0.1.3_amd64.deb` i zainstaluj (brakujące biblioteki doinstaluje apt):

  ```sh
  sudo apt install ./log4wave_0.1.3_amd64.deb
  ```

- **Fedora, openSUSE:** `log4wave-0.1.3-1.x86_64.rpm`:

  ```sh
  sudo dnf install ./log4wave-0.1.3-1.x86_64.rpm
  ```

- **Arch Linux:** pakiet `log4wave-bin` w AUR jest w przygotowaniu; do tego czasu AppImage.
- **Inne dystrybucje — AppImage** (bez instalacji, biblioteki w środku): pobierz `log4wave_0.1.3_amd64.AppImage`, nadaj
  prawo uruchamiania i uruchom. AppImage potrzebuje FUSE 2 (Ubuntu 22.04: `sudo apt install libfuse2`, Ubuntu 24.04:
  `libfuse2t64`).

  ```sh
  chmod +x log4wave_0.1.3_amd64.AppImage
  ./log4wave_0.1.3_amd64.AppImage
  ```

Po instalacji z `.deb` lub `.rpm` program jest w menu (Akcesoria / Narzędzia) i w terminalu jako `log4wave`
(`log4wave --version` podaje wersję).

### Instalacja na macOS

Są dwie wersje: `Log4Wave_0.1.3_aarch64.dmg` dla Maków z procesorem Apple (M1 i nowsze)
i `Log4Wave_0.1.3_x64.dmg` dla Maków z procesorem Intel. **Wersja na macOS nie była jeszcze sprawdzona na prawdziwym
Macu** — każda uwaga się przyda.

1. Otwórz plik `.dmg` i przeciągnij Log4Wave do katalogu Programy (Applications).
2. Program nie ma jeszcze podpisu Apple, więc przy pierwszym uruchomieniu macOS go zatrzyma:
   - komunikat „nie można zweryfikować” / „Apple could not verify…”: **Ustawienia systemowe → Prywatność
     i ochrona** → na dole „Log4Wave został zablokowany…” → **„Otwórz mimo to”**;
   - komunikat „Log4Wave jest uszkodzony i nie można go otworzyć” (program nie jest uszkodzony — tak macOS reaguje na
     niepodpisany program pobrany z internetu): w Terminalu

     ```sh
     xattr -dr com.apple.quarantine /Applications/Log4Wave.app
     ```

     i uruchom jeszcze raz.
3. Gdy macOS zapyta o dostęp do **sieci lokalnej** — zezwól (potrzebny, gdy Wavelog, rigctld albo WSJT-X są na innym
   komputerze w domu).

### Nowe wersje

Na dole okna, po prawej, jest nazwa i wersja programu. Log4Wave sprawdza przy starcie i raz na dobę, czy na GitHubie
jest nowsze wydanie — jeśli tak, napis robi się czerwony; kliknięcie otwiera **⚙ → O programie** z linkiem do pobrania.
Program nie aktualizuje się sam: pobierz nowy instalator (albo paczkę) i zainstaluj na starą wersję — baza, ustawienia
i tokeny zostają. Sprawdzanie można wyłączyć w tej samej karcie.

## 2. Gdzie są dane

Baza, kopie i dziennik `log4wave.log`:

| System  | Katalog                                                 |
|---------|---------------------------------------------------------|
| Windows | `%APPDATA%\pl.sq8bwm.log4wave`                          |
| Linux   | `~/.local/share/pl.sq8bwm.log4wave`                     |
| macOS   | `~/Library/Application Support/pl.sq8bwm.log4wave`      |

Najprościej otworzyć go przyciskiem **⚙ → O programie → „📂 Pokaż dziennik i dane”** (tam też numer wersji programu).
Kopia bazy robi się sama raz dziennie i przed każdą zmianą budowy bazy przy aktualizacji (podkatalog `backups/`;
do wersji 0.1.1 nazywał się `kopie/` — program zmienia nazwę sam przy następnym uruchomieniu).

## 3. Konto Waveloga

Synchronizacja wymaga Waveloga 3.2.5 lub nowszego (API v2). Bez Waveloga logger działa lokalnie.

1. W Wavelogu: menu konta → **API** → sekcja **„API Tokens (API v2)”** → **„+ Create…”**.
2. Zaznacz uprawnienia: `qso:read`, `qso:write`, `qso:delete`, `station:read` i `station:write`.
3. Skopiuj token (zaczyna się od `wl2_`) — Wavelog pokazuje go tylko raz.
4. W Log4Wave: **⚙ → Wavelog** → adres serwera Waveloga, token; pole **„Operator” zostaw puste** (wypełnia się tylko
   przy tokenie stacji klubowej) → **„Dodaj”**.
5. Na karcie konta kliknij **„Pierwsza (próba)”**. Próba niczego nie zapisuje — pokazuje raport: ile łączności jest
   w Wavelogu, ile zostanie pobranych, jakie lokalizacje powstaną. Jeśli wygląda dobrze — **„Synchronizuj naprawdę”**.

Token nie leży w pliku, tylko w systemowym sejfie haseł. Wymiana tokenu: przycisk **🔑 Token** na karcie konta.

- **Windows:** Menedżer poświadczeń.
- **macOS:** pęk kluczy (Keychain). Przy pierwszym odczycie macOS może zapytać o zgodę — „Zawsze pozwalaj”.
- **Linux:** usługa Secret Service — GNOME Keyring (GNOME, Cinnamon, MATE, zwykle też XFCE), KWallet w KDE Plasma
  albo KeePassXC z włączoną integracją Secret Service. Bez żadnej z nich Log4Wave nie zapamięta tokenu (komunikat
  „sejf haseł: …”) — wtedy doinstaluj `gnome-keyring`.

## 4. Radio przez USB

Log4Wave sam uruchamia rigctld z Hamliba i zamyka go przy wyjściu. Inne źródło to rigctld lub wfweb / wfview
uruchomione osobno (**Źródło: „rigctld”**, adres `127.0.0.1:4532`).

Najpierw Hamlib i dostęp do portu:

- **Windows:** rigctld jest w instalatorze. Potrzebny tylko sterownik USB radia (Yaesu: Silicon Labs CP210x ze strony
  Yaesu). Porty nazywają się `COM5`, `COM6`…
- **Linux:** zainstaluj Hamlib — Ubuntu / Debian: `sudo apt install libhamlib-utils`, Fedora: `sudo dnf install hamlib`,
  Arch: `sudo pacman -S hamlib`. Sterowniki USB są w jądrze. Twój użytkownik musi mieć dostęp do portów szeregowych:
  `sudo usermod -aG dialout $USER` (Arch: grupa `uucp`), potem wyloguj się i zaloguj. Porty to `/dev/ttyUSB0`,
  `/dev/ttyACM0` albo stałe nazwy z `/dev/serial/by-id`.
- **macOS:** zainstaluj Hamlib przez [Homebrew](https://brew.sh): `brew install hamlib` (Log4Wave znajdzie go
  w `/opt/homebrew/bin` lub `/usr/local/bin`, także MacPorts w `/opt/local/bin`). Yaesu: sterownik Silicon Labs CP210x.
  Porty to `/dev/cu.…`, np. `/dev/cu.SLAB_USBtoUART`.

FTX-1 jest w Hamlibie od wersji 4.7 (instalator Windows ma 4.7.2; w Ubuntu 24.04 jest starsza 4.5.5).

Potem w programie:

1. Podłącz radio kablem USB i włącz je.
2. **⚙ → Radio (CAT)** → Źródło: **„radio przez USB / port COM”**.
3. **Radio:** zacznij pisać nazwę i wybierz z listy, np. „Yaesu FTDX-10 (1042)”, „Yaesu FTX-1 (1051)”,
   „Yaesu FT-991 (1035)” (także dla FT-991A), „Icom IC-7300 (3073)”.
4. **Port:** radia Yaesu z USB mają dwa porty — CAT jest na pierwszym: na Windows z opisem **„Enhanced COM Port”**, na
   Linuksie w `/dev/serial/by-id` nazwa kończy się na **`-if00-port0`**. Lista pod polem pokazuje porty z nazwami; po
   podłączeniu radia kliknij **↻**.
5. **Prędkość:** taka jak w menu radia (CAT RATE), np. 38400.
6. **„Zastosuj”**. Pod przyciskiem pojawi się „Połączono: … · częstotliwość · emisja”.

Gdy radio nie odpowiada, Log4Wave napisze, co sprawdzić (port, prędkość, czy radio włączone, czy port nie jest zajęty).
FTX-1 ma w Hamlibie obsługę oznaczoną jako „Beta” — jeśli coś działa dziwnie (emisje, moc, nadawanie), daj znać.

Prawy przycisk myszy na pasku radia: **„Połącz ponownie z radiem”** (np. po ponownym podłączeniu kabla albo restarcie
wfweb), **„Rozłącz radio na chwilę”** — port wolny dla innego programu (np. programu producenta radia), aż wybierzesz
„Połącz z radiem” albo uruchomisz Log4Wave od nowa; do tego ostatnie częstotliwości (z emisją), kopiowanie
częstotliwości, spot na częstotliwości radia i krok pokrętła.

Gdy radio jest wyłączone (np. wfweb przy wyłączonym IC-7300), pasek pokazuje „radio wyłączone”, a Log4Wave nie zmienia
częstotliwości, emisji ani mocy — zmiany i tak by nie doszły albo radio wykonałoby je dopiero po włączeniu.

## 5. WSJT-X razem z Log4Wave

Port radia może mieć otwarty tylko jeden program, więc WSJT-X łączy się z radiem przez Log4Wave:

- WSJT-X → Settings → Radio: **Rig: „Hamlib NET rigctl”**, **Network Server: `127.0.0.1:4532`**
  (Log4Wave uruchom pierwszy).
- WSJT-X → Settings → Reporting → **UDP Server: `127.0.0.1`, port `2237`** (tak jest po instalacji WSJT-X) —
  łączności z WSJT-X trafiają do logu Log4Wave same.

Gdy na porcie `2237` słucha już inny program (JTAlert, GridTracker), użyj adresu multicast — opis i uwagi o zaporze
Windows: [README](../README.pl.md#wsjt-x-i-zapora-windows). Na macOS z włączoną zaporą system zapyta, czy Log4Wave może
przyjmować połączenia — zezwól, jeśli WSJT-X działa na innym komputerze.

## 6. DX Cluster

**⚙ → DX Cluster** → **„Znak do logowania”**: Twój znak z inną końcówką niż w innych programach (np. `SP8X-3`),
inaczej cluster rozłącza jedno z połączeń.

Aktywacje POTA, WWFF i LLOTA często nie trafiają na cluster — w tej samej sekcji można włączyć **spoty z serwisów
programów** (pota.app, wwff.co, llota.app; odczyt co minutę). Najszybciej: prawy przycisk myszy na liście spotów →
„Spoty z POTA / WWFF / LLOTA”. Taki spot ma przy znaku literkę źródła (P, W, L); kliknięcie wpisuje referencję
do formularza.

W tym samym menu da się wyłączyć samo połączenie z DX Clusterem (zostają spoty z serwisów) albo całe okno spotów;
te same przełączniki są w **⚙ → DX Cluster** i oba miejsca pokazują ten sam stan. Najechanie na spot pokazuje nazwy
parków, obszarów i szczytów z katalogów, jeśli referencja jest w komentarzu spotu.

## 7. Referencje programów

Pole referencji w formularzu przyjmuje kilka naraz, np. `PL-0371 SPFF-0049 LLPL-0137` — POTA, WWFF, SOTA, IOTA
i LLOTA program rozpoznaje po kształcie numeru; przy PGA, WCA i TOTA wystarczy nazwa programu przed numerem
(`PGA UL02`, `WCA SP-01234`). Nazwy parków, obszarów, szczytów, jezior i gmin pokazują się w dymku — w formularzu i w logu.
Referencja spoza katalogu daje ostrzeżenie (literówka? usunięta z programu?), ale zapisać i tak można.

QTH i lokator program wypełnia z referencji, a przy kilku — z najmniejszej jednostki (np. rezerwat wewnątrz parku
krajobrazowego). Lokator podany w spocie ma pierwszeństwo, a to, co wpiszesz sam, zostaje.

Katalogi program pobiera sam ok. 20 sekund po pierwszym uruchomieniu (razem ok. 70 MB, potem raz na 30 dni);
stan i przycisk „Odśwież katalogi teraz” — **⚙ → Ogólne**.

## 8. Eksport i import ADIF

**Eksport** — do wysyłki logu aktywacji (POTA, WWFF, SOTA, LLOTA) albo do innego programu. Zaznacz łączności w logu
(Ctrl+A — wszystkie widoczne) albo tylko wyszukaj, np. numer parku — nad logiem pojawi się przycisk **„ADIF (n) ↓”**
(to samo w menu pod prawym przyciskiem). Do wyboru: **wszystkie pola**, **aktywacja** (tylko pola potrzebne w logu
aktywacji) albo **własny zestaw** pól. Domyślnie plik jest bez polskich liter, jak wymaga standard ADIF; z polskimi
literami (UTF-8) — dla programów, które to obsługują (np. Wavelog). Program proponuje nazwę ze znakiem stacji, datą
łączności, ich liczbą i czasem eksportu (UTC), np. `SQ8BWM@PL-0371_20261119_6-QSO_20261203-1015.adi` dla jednej
aktywacji jednego dnia. Gdy w eksporcie jest kilka znaków stacji (np. własny i klubowy), można zapisać **osobny plik dla
każdego znaku** — wtedy program pyta o katalog, a pliku, który już istnieje, nie nadpisuje.

**Import** — łączności zalogowane w innym programie, np. w Ham2K PoLo na telefonie: przycisk **„Import ADIF…”** nad
logiem. Zanim cokolwiek się zapisze, okno pokazuje, ile łączności jest nowych, ile już jest w logu (te zostaną
pominięte) i do jakiej lokalizacji trafi każda grupa — istniejącej albo nowej, założonej z lokatora i referencji
z pliku. Można zmienić znak stacji dla wszystkich łączności, dopisać coś do komentarza, ustawić dowolne pole (zawsze,
tylko gdy puste albo dopisać na końcu) i zdecydować, czy łączności mają pójść do Waveloga. Łączności, które Wavelog już
ma (np. wysłane z PoLo), nie zdublują się — program je odnajdzie i powiąże.

## 9. Zły znak, lokalizacja albo operator

Łączność zapisana pod złym znakiem (np. własnym zamiast znaku partnerki), w złej lokalizacji (aktywacja zapisana jako
dom) albo ze złym operatorem: zaznacz ją (albo kilka) i wybierz **„Przenieś”** na pasku zaznaczenia albo w menu pod
prawym przyciskiem — albo zmień „Mój znak”, „Lokalizację” i „Operatora” w oknie edycji. Przy znaku z osobistym kontem
Waveloga operatorem jest zawsze jego właściciel.

Łączności, których jeszcze nie ma w Wavelogu, zmieniają się od razu. Te, które już są w Wavelogu, przenoszą się także
tam — program najpierw pokazuje plan:
- na inną stację Waveloga (inna lokalizacja albo inne konto): najpierw wysyłka na nową, a dopiero gdy Wavelog ją
  przyjmie — usunięcie ze starej; nic nie ginie, gdy nowe konto odmówi;
- na tej samej stacji klubowej, gdy zmienia się tylko operator: usunięcie i ponowna wysyłka tokenem nowego operatora.

Łączności już wysłane do serwisów albo potwierdzone (LoTW, eQSL, QRZ.com…) zostają bez zmian, z podanym powodem — ich
stanu w Wavelogu nie wolno zgubić.

## Zgłaszanie uwag

Opisz, co robiłeś i co się stało; dołącz plik `log4wave.log` (⚙ → O programie → „📂 Pokaż dziennik i dane”; dziennik
programu — bez tokenów i haseł) i podaj numer wersji oraz system (⚙ → O programie, albo w oknie pomocy F1).
Zrzut ekranu też pomaga. Zgłoszenia: [Issues](https://github.com/sq8bwm/log4wave/issues) albo bezpośrednio do SQ8BWM.
