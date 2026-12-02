# AUR package log4wave-bin

Log4Wave for Arch Linux from the prebuilt `.deb` of a GitHub release (the same one Debian and Ubuntu install).
The package does not build the program — it only unpacks the `.deb` and adds the license.

## New version

1. Version in `app/src-tauri/tauri.conf.json` and `app/src-tauri/Cargo.toml`, commit.
2. Tag: `git tag v0.2.0 && git push origin v0.2.0` — the "Release" workflow builds all systems and creates
   a **draft** release with the installers. Review it and publish (Releases → Edit → Publish).
3. `packaging/aur/update.sh 0.2.0` — pkgver, SHA-256 sums and `.SRCINFO` (on Arch with makepkg, elsewhere
   in an `archlinux:base-devel` container).
4. Commit the changes in `packaging/aur/log4wave-bin/`.
5. Push to AUR (an AUR account with an ssh key; the first push creates the package):

   ```
   git clone ssh://aur@aur.archlinux.org/log4wave-bin.git aur-log4wave-bin
   cp packaging/aur/log4wave-bin/{PKGBUILD,.SRCINFO} aur-log4wave-bin/
   cd aur-log4wave-bin && git add PKGBUILD .SRCINFO && git commit -m "0.2.0" && git push
   ```

## Check before pushing

In a clean Arch (container):

```
docker run --rm -it -v "$PWD/packaging/aur/log4wave-bin:/pkg:ro" archlinux:base-devel bash
pacman -Syu --noconfirm && useradd -m b && echo 'b ALL=(ALL) NOPASSWD: ALL' >> /etc/sudoers
cp /pkg/PKGBUILD /home/b/ && cd /home/b && su b -c 'makepkg -si --noconfirm'
namcap PKGBUILD *.pkg.tar.zst     # pacman -S namcap
log4wave --version
```

## Dependencies

The program needs WebKitGTK 4.1, GTK 3, libsoup 3 and D-Bus. Optional: `hamlib` (radio over USB — Log4Wave starts
`rigctld` from PATH itself) and a Secret Service provider for the Wavelog tokens (`gnome-keyring`, KeePassXC, KWallet
with Secret Service support).
