#!/bin/bash
set -euo pipefail
version="$1";archive="$2";sums="$3";out="$4"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source=/src/packaging/linux/arch
build=/tmp/menrva-build
. /etc/os-release
test "$ID" = arch
test "$(uname -m)" = x86_64
pacman -Syu --noconfirm --needed python desktop-file-utils
mkdir -p "$out"
python3 -B "$source/prepare.py" --version "$version" --archive "$archive" --checksums "$sums" --out "$build"
# The selected tag owns the recipe; capture the exact version before makepkg.
expected="$(python3 -B "$HERE/verify-output.py" expected --version "$version" --source "$source" --recipe "$build/PKGBUILD" --archive "$archive" --checksums "$sums")"
recipe_receipt="$(sha256sum -- "$build/PKGBUILD" "$build/$(basename -- "$archive")")"
pkgver="${expected%-*}"
if [[ "$version" == *-* ]]; then test "$(vercmp "$pkgver" "${version%%-*}")" = -1; fi
useradd -m builder
chown -R builder:builder "$build"
# makepkg must never run as root.
runuser -u builder -- bash -c 'cd "$1" && makepkg --nodeps --noconfirm --clean' bash "$build"
# Confirm the same admitted recipe/archive bytes after the builder exits.
test "$(sha256sum -- "$build/PKGBUILD" "$build/$(basename -- "$archive")")" = "$recipe_receipt"
# Query and admit both exact headers and filenames before the first install.
packages="$(python3 -B "$HERE/verify-output.py" verify --version "$expected" --directory "$build" --with-receipts)"
mapfile -t pair <<<"$packages"
test "${#pair[@]}" -eq 2
IFS=$'\t' read -r main_owner main <<<"${pair[0]}"
IFS=$'\t' read -r web_owner web <<<"${pair[1]}"
test -n "$main_owner" && test -n "$web_owner" && test -f "$main" && test -f "$web"
pair_owner="$(printf '%s\n' "$main_owner" "$web_owner")"
review_pair() {
  local observed
  observed="$(python3 -B "$HERE/verify-output.py" receipt "$main" "$web")" || return 1
  test "$observed" = "$pair_owner"
}
review_pair
pacman -U --noconfirm "$main"
installed="$(pacman -Qq)"
# A successful empty/corrupt inventory is not proof of package absence.
grep -Fxq pacman <<<"$installed"
grep -Fxq menrva-bin <<<"$installed"
if grep -Fxq menrva-webview-bin <<<"$installed"; then echo 'optional webview installed without request' >&2; exit 1; fi
menrva --verify-release "$version"
python3 -B "$HERE/../installed-assets.py" --version "$version" --arch x86_64 --archive "$archive" --checksums "$sums" --selected-source /src --format arch-main --verify-installed-root / >/dev/null
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop
[[ ! -e /usr/bin/procraft && ! -L /usr/bin/procraft ]]
review_pair
pacman -U --noconfirm "$web"
test -f /usr/lib/menrva/libprocraft_web_view.so
ldd /usr/lib/menrva/libprocraft_web_view.so >"$out/webview-dependencies.txt"
if grep -q 'not found' "$out/webview-dependencies.txt"; then exit 1; fi
menrva --verify-release "$version"
python3 -B "$HERE/../installed-assets.py" --version "$version" --arch x86_64 --archive "$archive" --checksums "$sums" --selected-source /src --format arch-webview --verify-installed-root / >/dev/null
python3 -B "$HERE/../installed-assets.py" --version "$version" --arch x86_64 --archive "$archive" --checksums "$sums" --selected-source /src --format arch-main --verify-installed-root / >/dev/null
pacman -Qk menrva-bin menrva-webview-bin
# Capture actual installed ownership while both exact packages are present.
# Common directories may survive removal; every owned non-directory pathname
# must disappear, including dangling symbolic links. No unrelated path is removed.
owned_paths="$(pacman -Qlq menrva-bin menrva-webview-bin)"
grep -Fxq /usr/bin/menrva <<<"$owned_paths"
grep -Fxq /usr/lib/menrva/libprocraft_web_view.so <<<"$owned_paths"
owned_files=()
while IFS= read -r path; do
  [[ "$path" == /* ]] || { echo 'invalid ownership path' >&2; exit 1; }
  if [[ "$path" == / ]]; then continue; fi
  path="${path%/}"
  [[ -n "$path" && ( -e "$path" || -L "$path" ) ]] || { echo "missing installed ownership path: $path" >&2; exit 1; }
  if [[ -d "$path" && ! -L "$path" ]]; then continue; fi
  owned_files+=("$path")
done <<<"$owned_paths"
pacman -R --noconfirm menrva-webview-bin menrva-bin
installed="$(pacman -Qq)"
grep -Fxq pacman <<<"$installed"
if grep -Fxq -e menrva-bin -e menrva-webview-bin <<<"$installed"; then
  echo 'package database still lists an owned package' >&2; exit 1
fi
for path in "${owned_files[@]}"; do
  [[ ! -e "$path" && ! -L "$path" ]] || { echo "owned path remains after removal: $path" >&2; exit 1; }
done
review_pair
for name in "$(basename -- "$main")" "$(basename -- "$web")" SHA256SUMS.txt qualification.txt; do
  [[ ! -e "$out/$name" && ! -L "$out/$name" ]] || { echo "occupied Arch output: $name" >&2; exit 1; }
done
python3 -B "$HERE/verify-output.py" copy --directory "$out" "$main" "$web"
review_pair
# Publish only if copied regular-file bytes equal the exact pre-install pair.
main_copy="$out/$(basename -- "$main")"
web_copy="$out/$(basename -- "$web")"
copy_owner="$(python3 -B "$HERE/verify-output.py" receipt "$main_copy" "$web_copy")"
mapfile -t copied <<<"$copy_owner"
test "${#copied[@]}" -eq 2
test "${copied[0]%%:*}" = "${main_owner%%:*}"
test "${copied[1]%%:*}" = "${web_owner%%:*}"
(cd "$out" && printf '%s  %s\n' "${main_owner%%:*}" "$(basename -- "$main")" "${web_owner%%:*}" "$(basename -- "$web")" >SHA256SUMS.txt && sha256sum -c SHA256SUMS.txt)
{
  printf 'Exact Arch package pair: %s (%s).\n' "$expected" x86_64
  echo 'Native x86_64 Arch package install, optional library dependency closure and remove passed. GUI/upgrade not tested.'
} >"$out/qualification.txt"
