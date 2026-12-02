#!/usr/bin/env bash
# Updates the AUR package log4wave-bin to a GitHub release version: pkgver, pkgrel=1, SHA-256 sums and .SRCINFO.
#   packaging/aur/update.sh 0.2.0
# On Arch it uses makepkg; elsewhere the archlinux:base-devel container (docker). It pushes nothing to AUR —
# for publishing see README.md next to it.
set -euo pipefail
ver=${1:?give the version, e.g. 0.2.0}
dir=$(cd "$(dirname "$0")/log4wave-bin" && pwd)
url=https://github.com/sq8bwm/log4wave
tmp=$(mktemp -d)
curl -fsSL -o "$tmp/deb" "$url/releases/download/v$ver/log4wave_${ver}_amd64.deb"
curl -fsSL -o "$tmp/lic" "https://raw.githubusercontent.com/sq8bwm/log4wave/v$ver/LICENSE"
deb=$(sha256sum "$tmp/deb" | cut -d' ' -f1)
lic=$(sha256sum "$tmp/lic" | cut -d' ' -f1)
python3 - "$dir/PKGBUILD" "$ver" "$deb" "$lic" <<'PY'
import re, sys
p, ver, deb, lic = sys.argv[1:]
t = open(p, encoding="utf-8").read()
t = re.sub(r"(?m)^pkgver=.*$", f"pkgver={ver}", t)
t = re.sub(r"(?m)^pkgrel=.*$", "pkgrel=1", t)
t = re.sub(r"sha256sums_x86_64=\([^)]*\)", f"sha256sums_x86_64=('{deb}'\n                   '{lic}')", t)
open(p, "w", encoding="utf-8").write(t)
PY
if command -v makepkg >/dev/null; then
  (cd "$dir" && makepkg --printsrcinfo > .SRCINFO)
else
  docker run --rm -v "$dir:/pkg:ro" archlinux:base-devel bash -c \
    'useradd -m b >/dev/null && cp /pkg/PKGBUILD /home/b/ && cd /home/b && su b -c "makepkg --printsrcinfo"' > "$dir/.SRCINFO"
fi
echo "PKGBUILD: $ver, deb $deb"
echo "downloaded files for inspection: $tmp"
grep -E "pkgver|sha256sums" "$dir/.SRCINFO"
