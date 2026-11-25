#!/bin/bash
# Wszystkie testy makiety w Chrome bez okna (puppeteer-core: npm install w tym katalogu; Chrome — zmienna CHROME).
# Zrzuty ekranu idą do nowego katalogu w /tmp. Wynik: ostatnia linia każdego testu.
cd "$(dirname "$0")"
OUT=$(mktemp -d /tmp/makieta-zrzuty.XXXXXX)
for t in test*.mjs; do
  wynik=$(node "$t" "$OUT" 2>&1)
  printf '%-12s %s\n' "${t%.mjs}" "$(printf '%s\n' "$wynik" | tail -1)"
  printf '%s\n' "$wynik" | grep "✗" | sed 's/^/             /'   # nieudane sprawdzenia — od razu widać które
  printf '%s\n' "$wynik" > "$OUT/${t%.mjs}.out"
done
echo "zrzuty: $OUT"
