#!/bin/bash
# All UI tests in headless Chrome (puppeteer-core: npm install in this directory; Chrome — the CHROME variable).
# Screenshots go to a new directory in /tmp. Output: the last line of each test.
cd "$(dirname "$0")"
OUT=$(mktemp -d /tmp/log4wave-screenshots.XXXXXX)
for t in test*.mjs; do
  result=$(node "$t" "$OUT" 2>&1)
  printf '%-12s %s\n' "${t%.mjs}" "$(printf '%s\n' "$result" | tail -1)"
  printf '%s\n' "$result" | grep "✗" | sed 's/^/             /'   # failed checks — shown right away
  printf '%s\n' "$result" > "$OUT/${t%.mjs}.out"
done
echo "screenshots: $OUT"
