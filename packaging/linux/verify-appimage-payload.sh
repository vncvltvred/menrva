#!/bin/bash
# Verify final, locally built same-architecture Type 2 AppImage without FUSE.
set -euo pipefail
test "$#" -eq 4
image="$(realpath -e -- "$1")"
receipt="$(realpath -e -- "$2")"
version="$3"
work="$(realpath -e -- "$4")"
test -f "$image" && test -x "$image" && test ! -L "$1" || exit 1
test -f "$receipt" && test ! -L "$2" || exit 1
here="$(cd "$(dirname "$0")" && pwd)"
scratch="$(mktemp -d "$work/appimage-verify.XXXXXXXX")"
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"
# Never register the portable launcher during verification, and never allow
# inherited runtime overrides to substitute a different AppImage.
unset APPIMAGE APPDIR ARGV0 TARGET_APPIMAGE APPIMAGE_EXTRACT_AND_RUN
"$image" --appimage-extract >extract.log
test -d squashfs-root && test ! -L squashfs-root || exit 1
cd squashfs-root
for path in usr usr/bin usr/lib usr/lib/procraft; do test -d "$path" && test ! -L "$path" || exit 1; done
for path in AppRun usr/bin/menrva usr/bin/procraft; do
  test -f "$path" && test ! -L "$path" && test -x "$path" || exit 1
done
for path in procraft.desktop menrva.png; do
  test -f "$path" && test ! -L "$path" && test "$(stat -c '%a' -- "$path")" = 644 || exit 1
done
test -L .DirIcon && test "$(readlink -- .DirIcon)" = menrva.png || exit 1
adapter=usr/lib/procraft/libprocraft_web_view.so
test -f "$adapter" && test ! -L "$adapter" && test -s "$adapter" || exit 1
sha256sum AppRun usr/bin/menrva usr/bin/procraft procraft.desktop menrva.png usr/lib/procraft/libprocraft_web_view.so >"$scratch/extracted.sha256"
cmp "$receipt" "$scratch/extracted.sha256"
. "$here/verify-installed-release.sh"
verify_installed_release "$PWD/AppRun" "$version"
verify_installed_release "$PWD/usr/bin/procraft" "$version"
echo 'Verified final extracted AppImage launchers, executable and adapter bytes, desktop resources and release identity.'
