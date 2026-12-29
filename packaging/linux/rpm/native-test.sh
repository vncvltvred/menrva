#!/bin/bash
# Only run in a disposable distribution container. No publishing/signing.
set -euo pipefail
test "$#" -eq 5
if [ "$(id -u)" != 0 ] || { [ ! -f /.dockerenv ] && [ ! -f /run/.containerenv ]; }; then
  echo 'native RPM installation/removal is restricted to a disposable rootful container' >&2
  exit 2
fi
version="$1"; arch="$2"; archive="$3"; sums="$4"; out="$5"
here="$(cd "$(dirname "$0")" && pwd)"
inventory(){ python3 -B "$here/removal-inventory.py" "$@"; }
. "$here/identity.sh"
. /etc/os-release
case "$ID" in
  fedora)
    dnf -y install rpm-build python3 tar gzip desktop-file-utils
    install_native(){ dnf -y --setopt=install_weak_deps=False install "$@"; }
    ;;
  opensuse-leap|opensuse-tumbleweed)
    zypper -n install rpm-build python3 tar gzip desktop-file-utils
    install_native(){ zypper -n install --no-recommends "$@"; }
    ;;
  *) echo "unqualified distribution: $ID" >&2; exit 2 ;;
esac
test "$(uname -m)" = "$arch"
python3 -B /src/packaging/linux/rpm/build.py --version "$version" --arch "$arch" --archive "$archive" --checksums "$sums" --out "$out"
main=; web=
for file in "$out"/*.rpm; do
  case "$(rpm -qp --qf '%{NAME}' "$file")" in
    menrva) main="$file";;
    menrva-webview) web="$file";;
    *) echo 'unexpected RPM'; exit 1;;
  esac
done
test -f "$main" && test -f "$web"
identity='%{NAME} %{EPOCHNUM} %{VERSION} %{RELEASE} %{ARCH}\n'
main_id="$(rpm -qp --qf "$identity" "$main")"
web_id="$(rpm -qp --qf "$identity" "$web")"
inventory database-absent menrva
inventory database-absent menrva-webview
inventory archive "$main" > "$out/main-owned.tsv"
inventory archive "$web" > "$out/webview-owned.tsv"
inventory disjoint "$out/main-owned.tsv" "$out/webview-owned.tsv"
inventory absent "$out/main-owned.tsv"
inventory absent "$out/webview-owned.tsv"
install_native "$main"
inventory installed "$out/main-owned.tsv" menrva
rpm_identity_matches menrva "$main_id" "$identity"
inventory database-absent menrva-webview
inventory absent "$out/webview-owned.tsv"
. "$(dirname "$0")/../verify-installed-release.sh"
verify_installed_release /usr/bin/menrva "$version"
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop
license_dir="$(rpm --eval '%{_licensedir}')"
python3 -B "$here/../installed-assets.py" --format rpm --version "$version" --arch "$arch" --archive "$archive" --checksums "$sums" --selected-source /src --license-dir "$license_dir" --verify-installed-root / > "$out/installed-assets.sha256"
test -f /usr/share/mime/packages/hex.vncvltvred.menrva.xml
test ! -e /usr/bin/procraft
test ! -L /usr/bin/procraft
install_native "$web"
inventory installed "$out/webview-owned.tsv" menrva-webview
inventory installed "$out/main-owned.tsv" menrva
rpm_identity_matches menrva-webview "$web_id" "$identity"
library="$(rpm -ql menrva-webview | grep -E '/lib(64)?/menrva/libprocraft_web_view[.]so$')"
test -f "$library"
ldd "$library" >"$out/webview-dependencies.txt"
if grep -q 'not found' "$out/webview-dependencies.txt"; then exit 1; fi
/usr/bin/menrva --verify-release "$version"
rpm -V menrva menrva-webview
# The optional package has a hard same-version dependency on the main app.
# Test the actual erase request, not dependent-first pair removal.
if LC_ALL=C rpm -e menrva >"$out/main-erase-while-webview.txt" 2>&1; then
  echo 'main package erased while its required webview dependency was installed' >&2
  exit 1
fi
grep -F 'Failed dependencies:' "$out/main-erase-while-webview.txt"
grep -F 'menrva-webview' "$out/main-erase-while-webview.txt"
rpm_identity_matches menrva "$main_id" "$identity"
rpm_identity_matches menrva-webview "$web_id" "$identity"
test -f "$library"
rpm -V menrva menrva-webview
/usr/bin/menrva --verify-release "$version"

rpm -e menrva-webview
inventory database-absent menrva-webview
inventory absent "$out/webview-owned.tsv"
inventory installed "$out/main-owned.tsv" menrva
test ! -e "$library"
test ! -L "$library"
rpm_identity_matches menrva "$main_id" "$identity"
rpm -V menrva
/usr/bin/menrva --verify-release "$version"
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop

rpm -e menrva
inventory database-absent menrva
inventory database-absent menrva-webview
inventory absent "$out/main-owned.tsv"
inventory absent "$out/webview-owned.tsv"
test ! -e /usr/bin/menrva
test ! -L /usr/bin/menrva
test ! -e /usr/bin/procraft
test ! -L /usr/bin/procraft
test ! -e /usr/share/applications/hex.vncvltvred.menrva.desktop
test ! -L /usr/share/applications/hex.vncvltvred.menrva.desktop
test ! -e /usr/share/mime/packages/hex.vncvltvred.menrva.xml
test ! -L /usr/share/mime/packages/hex.vncvltvred.menrva.xml
printf 'Native RPM install, exact identity, optional dependency closure/erase refusal, optional-only then main removal and release-version checks passed. GUI and hardware not tested.\n' > "$out/qualification.txt"
