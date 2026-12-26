#!/bin/bash
set -euo pipefail
version="$1";archive="$2";sums="$3";out="$4"
. /etc/os-release
test "$ID" = arch
test "$(uname -m)" = x86_64
pacman -Syu --noconfirm --needed python desktop-file-utils
mkdir -p "$out"
python3 -B /src/packaging/linux/arch/prepare.py --version "$version" --archive "$archive" --checksums "$sums" --out /tmp/menrva-build
useradd -m builder
chown -R builder:builder /tmp/menrva-build
# makepkg must never run as root.
runuser -u builder -- bash -c 'cd /tmp/menrva-build && makepkg --nodeps --noconfirm --clean'
pkgver="$(sed -n 's/^pkgver=//p' /tmp/menrva-build/PKGBUILD)"
if [[ "$version" == *-* ]]; then test "$(vercmp "$pkgver" "${version%%-*}")" = -1; fi
main=;web=
for file in /tmp/menrva-build/*.pkg.tar.*; do
  [[ "$file" != *.sig ]] || continue
  case "$(pacman -Qp "$file" | cut -d' ' -f1)" in
    menrva-bin) test -z "$main"; main="$file";;
    menrva-webview-bin) test -z "$web"; web="$file";;
    *) echo 'unexpected package'; exit 1;;
  esac
done
test -f "$main" && test -f "$web"
pacman -U --noconfirm "$main"
if pacman -Q menrva-webview-bin; then echo 'optional webview installed without request' >&2; exit 1; fi
menrva --verify-release "$version"
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop
test ! -e /usr/bin/procraft
pacman -U --noconfirm "$web"
test -f /usr/lib/menrva/libprocraft_web_view.so
ldd /usr/lib/menrva/libprocraft_web_view.so >"$out/webview-dependencies.txt"
if grep -q 'not found' "$out/webview-dependencies.txt"; then exit 1; fi
menrva --verify-release "$version"
pacman -Qk menrva-bin menrva-webview-bin
pacman -R --noconfirm menrva-webview-bin menrva-bin
test ! -e /usr/bin/menrva
test ! -e /usr/lib/menrva/libprocraft_web_view.so
cp "$main" "$web" "$out/"
(cd "$out" && sha256sum -- *.pkg.tar.* >SHA256SUMS.txt)
echo 'Native x86_64 Arch package install, optional library dependency closure and remove passed. GUI/upgrade not tested.' >"$out/qualification.txt"
