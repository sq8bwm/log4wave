# Log4Wave na Windows — pierwsze uruchomienie

Log4Wave to logger na komputer, który pracuje razem z Wavelogiem: łączności zapisujesz u siebie (także bez internetu),
a program sam je wysyła do Waveloga i pobiera stamtąd zmiany. To wczesna wersja — uwagi i błędy bardzo się przydadzą.

## 1. Instalacja

1. Uruchom plik `Log4Wave_0.1.0_x64-setup.exe`.
2. Windows może pokazać okno „System Windows chronił ten komputer” (program nie ma jeszcze podpisu cyfrowego):
   kliknij „Więcej informacji”, potem „Uruchom mimo to”.
3. Instalator nie pyta o nic więcej; skrót „Log4Wave” pojawi się w menu Start i na pulpicie.

Dane programu (baza, kopie, dziennik `log4wave.log`) są w katalogu `%APPDATA%\pl.sq8bwm.log4wave` — najprościej
otworzyć go przyciskiem **⚙ → Ogólne → „📂 Pokaż dziennik i dane”** (tam też numer wersji programu). Kopia bazy robi się
sama raz dziennie.

## 2. Konto Waveloga

1. W Wavelogu: menu konta → **API** → sekcja **„API Tokens (API v2)”** → **„+ Create…”**.
2. Zaznacz uprawnienia: `qso:read`, `qso:write`, `qso:delete`, `station:read` i `station:write`.
3. Skopiuj token (zaczyna się od `wl2_`) — Wavelog pokazuje go tylko raz.
4. W Log4Wave: **⚙ → Wavelog** → adres serwera Waveloga, token; pole **„Operator” zostaw puste** (wypełnia się tylko
   przy tokenie stacji klubowej) → **„Dodaj”**.
5. Na karcie konta kliknij **„Pierwsza (próba)”**. Próba niczego nie zapisuje — pokazuje raport: ile łączności jest
   w Wavelogu, ile zostanie pobranych, jakie lokalizacje powstaną. Jeśli wygląda dobrze — **„Synchronizuj naprawdę”**.

Token trzymany jest w menedżerze poświadczeń Windows, nie w pliku. Wymiana tokenu: przycisk **🔑 Token** na karcie konta.

## 3. Radio przez USB

Log4Wave sam uruchamia rigctld z Hamliba (jest w instalatorze) — nic więcej nie trzeba instalować poza sterownikiem
USB radia (Yaesu: sterownik Silicon Labs CP210x ze strony Yaesu).

1. Podłącz radio kablem USB i włącz je.
2. **⚙ → Radio (CAT)** → Źródło: **„radio przez USB / port COM”**.
3. **Radio:** zacznij pisać nazwę i wybierz z listy, np. „Yaesu FTDX-10 (1042)”, „Yaesu FTX-1 (1051)”,
   „Yaesu FT-991 (1035)” (także dla FT-991A).
4. **Port:** radia Yaesu z USB mają dwa porty COM — wybierz ten z opisem **„Enhanced COM Port”**. Lista pod polem
   pokazuje porty z nazwami; po podłączeniu radia kliknij **↻**.
5. **Prędkość:** taka jak w menu radia (CAT RATE), np. 38400.
6. **„Zastosuj”**. Pod przyciskiem pojawi się „Połączono: … · częstotliwość · emisja”.

Gdy radio nie odpowiada, Log4Wave napisze, co sprawdzić (port, prędkość, czy radio włączone, czy port nie jest zajęty).
FTX-1 ma w Hamlibie obsługę oznaczoną jako „Beta” — jeśli coś działa dziwnie (emisje, moc, nadawanie), daj znać.

## 4. WSJT-X razem z Log4Wave

Port COM może mieć otwarty tylko jeden program, więc WSJT-X łączy się z radiem przez Log4Wave:

- WSJT-X → Settings → Radio: **Rig: „Hamlib NET rigctl”**, **Network Server: `127.0.0.1:4532`**
  (Log4Wave uruchom pierwszy).
- WSJT-X → Settings → Reporting → **UDP Server: `127.0.0.1`, port `2237`** (tak jest po instalacji WSJT-X) —
  łączności z WSJT-X trafiają do logu Log4Wave same.

## 5. DX Cluster

**⚙ → DX Cluster** → **„Znak do logowania”**: Twój znak z inną końcówką niż w innych programach (np. `SP8X-3`),
inaczej cluster rozłącza jedno z połączeń.

Aktywacje POTA, WWFF i LLOTA często nie trafiają na cluster — w tej samej sekcji można włączyć **spoty z serwisów
programów** (pota.app, wwff.co, llota.app; odczyt co minutę). Najszybciej: prawy przycisk myszy na liście spotów →
„Spoty z POTA / WWFF / LLOTA”. Taki spot ma przy znaku literkę źródła (P, W, L); kliknięcie wpisuje referencję
do formularza.

## 6. Referencje programów

Pole referencji w formularzu przyjmuje kilka naraz, np. `PL-0371 SPFF-0049 LLPL-0137` — POTA, WWFF, SOTA, IOTA
i LLOTA program rozpoznaje po kształcie numeru; przy PGA, WCA i TOTA wystarczy nazwa programu przed numerem
(`PGA UL02`, `WCA SP-01234`). Nazwy parków, obszarów, szczytów, jezior i gmin pokazują się w dymku — w formularzu i w logu.
Referencja spoza katalogu daje ostrzeżenie (literówka? usunięta z programu?), ale zapisać i tak można.

Katalogi program pobiera sam ok. 20 sekund po pierwszym uruchomieniu (razem ok. 70 MB, potem raz na 30 dni);
stan i przycisk „Odśwież katalogi teraz” — **⚙ → Ogólne**.

## Zgłaszanie uwag

Opisz, co robiłeś i co się stało; dołącz plik `log4wave.log` (⚙ → Ogólne → „📂 Pokaż dziennik i dane”; dziennik
programu — bez tokenów i haseł) i podaj numer wersji (⚙ → Ogólne → Program, albo w oknie pomocy F1). Zrzut ekranu też pomaga.
