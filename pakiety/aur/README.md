# Pakiet AUR log4wave-bin

Log4Wave dla Arch Linuksa z gotowej paczki `.deb` z wydania na GitHubie (to samo, co instaluje Debian i Ubuntu).
Pakiet nie buduje programu — tylko rozpakowuje `.deb` i dokłada licencję.

## Nowa wersja

1. Wersja w `aplikacja/src-tauri/tauri.conf.json` i `aplikacja/src-tauri/Cargo.toml`, commit.
2. Znacznik: `git tag v0.2.0 && git push origin v0.2.0` — workflow „Wydanie” buduje wszystkie systemy i zakłada
   **szkic** wydania z instalatorami. Przejrzeć i opublikować (Releases → Edit → Publish).
3. `pakiety/aur/aktualizuj.sh 0.2.0` — pkgver, sumy SHA-256 i `.SRCINFO` (na Archu przez makepkg, gdzie indziej
   w kontenerze `archlinux:base-devel`).
4. Commit zmian w `pakiety/aur/log4wave-bin/`.
5. Wysyłka do AUR (konto AUR z kluczem ssh; pierwsze wysłanie zakłada pakiet):

   ```
   git clone ssh://aur@aur.archlinux.org/log4wave-bin.git aur-log4wave-bin
   cp pakiety/aur/log4wave-bin/{PKGBUILD,.SRCINFO} aur-log4wave-bin/
   cd aur-log4wave-bin && git add PKGBUILD .SRCINFO && git commit -m "0.2.0" && git push
   ```

## Sprawdzenie przed wysyłką

W czystym Archu (kontener):

```
docker run --rm -it -v "$PWD/pakiety/aur/log4wave-bin:/pkg:ro" archlinux:base-devel bash
pacman -Syu --noconfirm && useradd -m b && echo 'b ALL=(ALL) NOPASSWD: ALL' >> /etc/sudoers
cp /pkg/PKGBUILD /home/b/ && cd /home/b && su b -c 'makepkg -si --noconfirm'
namcap PKGBUILD *.pkg.tar.zst     # pacman -S namcap
log4wave --version
```

## Zależności

Program potrzebuje WebKitGTK 4.1, GTK 3, libsoup 3 i D-Bus. Opcjonalnie: `hamlib` (radio przez USB — Log4Wave sam
uruchamia `rigctld` z PATH) i dostawca Secret Service do tokenów Waveloga (`gnome-keyring`, KeePassXC, KWallet
z obsługą Secret Service).
