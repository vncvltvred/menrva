#!/bin/bash
# Manual native test ONLY in a new disposable Debian/Ubuntu container.
# No binding of the host's /usr, /etc, /home or package database.
set -euo pipefail
if [ "$#" -ne 6 ] || [ "$1" != --disposable-container ]; then
  echo 'usage: deb-native-test.sh --disposable-container VERSION ARCH PACKAGE SHA256SUMS FRESH_OUTPUT_DIR' >&2
  exit 2
fi
shift
if [ "$(id -u)" != 0 ] || { [ ! -f /.dockerenv ] && [ ! -f /run/.containerenv ]; }; then
  echo 'native DEB installation/removal is restricted to a disposable rootful container' >&2
  exit 2
fi
. /etc/os-release
case "$ID" in
  debian|ubuntu) ;;
  *) echo "unqualified distribution: $ID" >&2; exit 2 ;;
esac
version="$1"; arch="$2"; package="$3"; sums="$4"; out="$5"
case "$arch" in
  x86_64) deb_arch=amd64 ;;
  aarch64) deb_arch=arm64 ;;
  *) echo "unsupported architecture: $arch" >&2; exit 2 ;;
esac
test "$(uname -m)" = "$arch"
test "$(dpkg --print-architecture)" = "$deb_arch"
test -f "$package" && test ! -L "$package" || exit 2
test -f "$sums" && test ! -L "$sums" || exit 2
package="$(realpath -e -- "$package")"
sums="$(realpath -e -- "$sums")"
here="$(cd "$(dirname "$0")" && pwd)"
# The already published release is the input, not a new native build.
receipt="$(python3 -B - "$here" "$version" "$arch" "$package" "$sums" <<'PY'
import runpy
import sys
from pathlib import Path

here, version, arch, package, sums = sys.argv[1:]
linux = Path(here)
package, sums = Path(package), Path(sums)
if package.name != f"menrva-{version}-linux-{arch}.deb":
    raise ValueError("Debian artifact identity mismatch")
digest = runpy.run_path(str(linux / "release_input.py"))["checksum"](sums, package)
deb = runpy.run_path(str(linux / "deb-package.py"))
deb["header"](package, version, arch)
print(deb["debian_version"](version) + "\t" + digest)
PY
)"
IFS=$'\t' read -r deb_version digest <<<"$receipt"
test -n "$deb_version" && test -n "$digest" || exit 2
# dpkg-query -W exits 1 for an unknown package; a database/query failure
# (or missing executable) is not proof of absence.
package_absent() {
  local code
  if dpkg-query -W "$1" >/dev/null 2>&1; then
    return 1
  else
    code=$?
  fi
  if (( code != 1 )); then
    echo "could not verify absence of $1 (dpkg-query exit $code)" >&2
    return 2
  fi
  return 0
}
# Refuse to remove an earlier installation even inside a reused container.
if ! package_absent procraft || ! package_absent menrva; then
  echo 'native qualification needs a fresh container without either package identity' >&2
  exit 2
fi
if command -v menrva >/dev/null || command -v procraft >/dev/null; then
  echo 'unexpected pre-existing Menrva or ProCraft executable' >&2
  exit 2
fi
owned=(
  /usr/bin/menrva /usr/bin/procraft
  /usr/lib/procraft/libprocraft_web_view.so
  /usr/share/applications/procraft.desktop /usr/share/mime/packages/procraft.xml
  /usr/share/icons/hicolor/32x32/apps/menrva.png
  /usr/share/icons/hicolor/32x32/apps/procraft.png
)
foreign=(
  /home/menrva-qualification/.config/menrva/keep
  /home/menrva-qualification/.local/share/menrva/keep.procraft
  /usr/lib/procraft/menrva-qualification.keep
  /usr/share/doc/procraft/menrva-qualification.keep
  /usr/share/applications/menrva-qualification-foreign.desktop
  /usr/share/mime/packages/menrva-qualification-foreign.xml
  /usr/share/icons/hicolor/32x32/apps/menrva-qualification.keep
)
# Derive all payload leaves from the exact already-verified archive before
# installing. The fixed list below remains a minimum identity assertion.
all_paths="$(python3 -B "$here/deb-removal-inventory.py" archive "$package")"
mapfile -t all_owned <<<"$all_paths"
for path in "${owned[@]}"; do
  printf '%s\n' "${all_owned[@]}" | grep -Fx -- "$path" >/dev/null
done
for path in "${foreign[@]}"; do
  if printf '%s\n' "${all_owned[@]}" | grep -Fx -- "$path" >/dev/null; then
    echo "archive claims a foreign witness path: $path" >&2
    exit 2
  fi
done
for path in "${all_owned[@]}" "${foreign[@]}"; do
  test ! -e "$path" && test ! -L "$path" || { echo "unexpected pre-existing path: $path" >&2; exit 2; }
done
mkdir -- "$out"  # no ambiguous stale qualification receipt
printf '%s  %s\n' "$digest" "$(basename "$package")" >"$out/input-sha256.txt"
printf '%s\n' "${all_owned[@]}" >"$out/owned-leaves.txt"
# Locally created files include ordinary user data and unowned files inside
# directories shared with the package. None is a package-owned path.
for path in "${foreign[@]}"; do
  mkdir -p -- "$(dirname "$path")"
  printf 'native removal witness: %s\n' "$path" >"$path"
done
chown 1000:1000 "${foreign[0]}" "${foreign[1]}"
printf '[Desktop Entry]\nType=Application\nName=Foreign qualification witness\nExec=/bin/true\n' >"${foreign[4]}"
printf '<?xml version="1.0"?>\n<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info"><mime-type type="application/x-menrva-qualification-foreign"><glob pattern="*.menrvaqualification"/></mime-type></mime-info>\n' >"${foreign[5]}"
snapshot_foreign() {
  sha256sum -- "${foreign[@]}"
  stat -c '%i %a %u %g %s %Y %n' -- "${foreign[@]}"
}
snapshot_foreign >"$out/foreign-before.txt"
check_foreign() {
  snapshot_foreign >"$out/foreign-$1.txt"
  cmp "$out/foreign-before.txt" "$out/foreign-$1.txt"
}
check_removed() {
  python3 -B "$here/deb-removal-inventory.py" absent "$out/owned-leaves.txt"
}
package_status() {
  local status result
  if status="$(dpkg-query -W -f='${db:Status-Status}' procraft 2>/dev/null)"; then
    printf '%s' "$status"
  else
    result=$?
    # No matching package is ordinary after purge. Other query failures
    # are not a successful removal receipt.
    test "$result" -eq 1 || return "$result"
  fi
}

export DEBIAN_FRONTEND=noninteractive
apt-get update
# Install actual dependencies and genuine menu/MIME cache helpers, but do not
# start a desktop or pull every optional feature into this disposable test.
apt-get install -y --no-install-recommends desktop-file-utils shared-mime-info "$package"
identity="$(dpkg-query -W -f='${Package}\t${Version}\t${Architecture}\t${Status}\n' procraft)"
expected="$(printf 'procraft\t%s\t%s\tinstall ok installed' "$deb_version" "$deb_arch")"
test "$identity" = "$expected"
printf '%s\n' "$identity" >"$out/installed-identity.txt"
if ! package_absent menrva; then
  echo 'unexpected new installed package identity; upgrade identity must remain procraft' >&2
  exit 1
fi
dpkg-query -L procraft >"$out/owned-paths.txt"
python3 -B "$here/deb-removal-inventory.py" installed "$out/owned-paths.txt" "$out/owned-leaves.txt"
for path in "${owned[@]}"; do
  test -f "$path"
  grep -Fx "$path" "$out/owned-paths.txt" >/dev/null
done
desktop-file-validate /usr/share/applications/procraft.desktop
verification="$(dpkg --verify procraft)"
test -z "$verification"
. "$here/verify-installed-release.sh"
verify_installed_release /usr/bin/menrva "$version"
verify_installed_release /usr/bin/procraft "$version"
check_foreign installed

dpkg --remove procraft
status="$(package_status)"
case "$status" in
  ''|config-files|not-installed) ;;
  *) echo "unexpected package status after removal: $status" >&2; exit 1 ;;
esac
check_removed
check_foreign removed
dpkg --purge procraft
status="$(package_status)"
case "$status" in
  ''|not-installed) ;;
  *) echo "unexpected package status after purge: $status" >&2; exit 1 ;;
esac
check_removed
check_foreign purged
printf 'Native DEB exact release/package identity, compatibility launcher, remove, purge, and foreign file bytes/identity passed. GUI, hardware and upgrade not tested.\n' >"$out/qualification.txt"
