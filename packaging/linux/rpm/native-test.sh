#!/bin/bash
# Only run in a disposable distribution container. No publishing/signing.
set -euo pipefail
version="$1"; arch="$2"; archive="$3"; sums="$4"; out="$5"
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
install_native "$main"
rpm -q menrva
if rpm -q menrva-webview; then echo 'optional webview installed without request' >&2; exit 1; fi
menrva --verify-release "$version"
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop
test -f /usr/share/mime/packages/hex.vncvltvred.menrva.xml
test ! -e /usr/bin/procraft
install_native "$web"
rpm -q menrva-webview
library="$(rpm -ql menrva-webview | grep -E '/lib(64)?/menrva/libprocraft_web_view[.]so$')"
test -f "$library"
ldd "$library" >"$out/webview-dependencies.txt"
if grep -q 'not found' "$out/webview-dependencies.txt"; then exit 1; fi
menrva --verify-release "$version"
rpm -V menrva menrva-webview
rpm -e menrva-webview menrva
test ! -e "$library"
test ! -e /usr/bin/menrva
test ! -e /usr/share/applications/hex.vncvltvred.menrva.desktop
printf 'Native RPM install, optional dependency closure, release-version and remove checks passed. GUI and hardware not tested.\n' > "$out/qualification.txt"
