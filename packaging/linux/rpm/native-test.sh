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
identity='%{NAME} %{EPOCHNUM} %{VERSION} %{RELEASE} %{ARCH}\n'
main_id="$(rpm -qp --qf "$identity" "$main")"
web_id="$(rpm -qp --qf "$identity" "$web")"
install_native "$main"
test "$(rpm -q --qf "$identity" menrva)" = "$main_id"
if rpm -q menrva-webview; then echo 'optional webview installed without request' >&2; exit 1; fi
menrva --verify-release "$version"
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop
test -f /usr/share/mime/packages/hex.vncvltvred.menrva.xml
test ! -e /usr/bin/procraft
install_native "$web"
test "$(rpm -q --qf "$identity" menrva-webview)" = "$web_id"
library="$(rpm -ql menrva-webview | grep -E '/lib(64)?/menrva/libprocraft_web_view[.]so$')"
test -f "$library"
ldd "$library" >"$out/webview-dependencies.txt"
if grep -q 'not found' "$out/webview-dependencies.txt"; then exit 1; fi
menrva --verify-release "$version"
rpm -V menrva menrva-webview
# The optional package has a hard same-version dependency on the main app.
# Test the actual erase request, not dependent-first pair removal.
if LC_ALL=C rpm -e menrva >"$out/main-erase-while-webview.txt" 2>&1; then
  echo 'main package erased while its required webview dependency was installed' >&2
  exit 1
fi
grep -F 'Failed dependencies:' "$out/main-erase-while-webview.txt"
grep -F 'menrva-webview' "$out/main-erase-while-webview.txt"
test "$(rpm -q --qf "$identity" menrva)" = "$main_id"
test "$(rpm -q --qf "$identity" menrva-webview)" = "$web_id"
test -f "$library"
rpm -V menrva menrva-webview
menrva --verify-release "$version"

rpm -e menrva-webview
if rpm -q menrva-webview; then echo 'optional webview still installed' >&2; exit 1; fi
test ! -e "$library"
test "$(rpm -q --qf "$identity" menrva)" = "$main_id"
rpm -V menrva
menrva --verify-release "$version"
desktop-file-validate /usr/share/applications/hex.vncvltvred.menrva.desktop

rpm -e menrva
if rpm -q menrva; then echo 'main package still installed' >&2; exit 1; fi
test ! -e /usr/bin/menrva
test ! -e /usr/share/applications/hex.vncvltvred.menrva.desktop
test ! -e /usr/share/mime/packages/hex.vncvltvred.menrva.xml
printf 'Native RPM install, exact identity, optional dependency closure/erase refusal, optional-only then main removal and release-version checks passed. GUI and hardware not tested.\n' > "$out/qualification.txt"
