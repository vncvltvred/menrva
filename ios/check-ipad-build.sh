#!/usr/bin/env bash
# Compile the iPad device app (and optionally its widget) without archiving,
# signing or creating a distributable package. Run app first, then widget,
# in the same CI checkout with its isolated derived-data directory.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[[ $# == 1 ]] || { echo 'usage: check-ipad-build.sh app|widget' >&2; exit 2; }
MODE="$1"
DERIVED="${IPAD_CI_DERIVED:-$ROOT/build/ipad-device}"
[[ "$DERIVED" == /* ]] || { echo 'choose an absolute derived-data directory' >&2; exit 2; }
APP="$DERIVED/Build/Products/Release-iphoneos/Menrva.app"
WIDGET="$APP/PlugIns/RecentWidget.appex"
case "$MODE" in
    app)
        [[ ! -e "$DERIVED" && ! -L "$DERIVED" ]] || { echo 'choose fresh iPad CI derived data' >&2; exit 1; }
        export PROCRAFT_WIDGET=NO
        ;;
    widget)
        [[ -s "$APP/Menrva" && ! -e "$WIDGET" && ! -L "$WIDGET" ]] || {
            echo 'compile the plain iPad app first, with no stale widget' >&2; exit 1;
        }
        export PROCRAFT_WIDGET=YES
        ;;
    *) echo 'usage: check-ipad-build.sh app|widget' >&2; exit 2 ;;
esac

# Keep device compilation on the same tracked full version as the native core.
source "$ROOT/ios/release-edition.sh"
select_edition --edition ipad
SHORT="${VERSION%%-*}"
case "$VERSION" in *-*) NIGHTLY="$VERSION" ;; *) NIGHTLY="" ;; esac
cd "$ROOT"
bash ios/build-rust.sh iphoneos
(cd ios && xcodegen generate --spec project.yml)
xcodebuild -project ios/Menrva.xcodeproj -scheme Menrva -configuration Release \
    -sdk iphoneos -destination 'generic/platform=iOS' -derivedDataPath "$DERIVED" build \
    ARCHS=arm64 CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" \
    MARKETING_VERSION="$SHORT" CURRENT_PROJECT_VERSION="$BUILD" PROCRAFT_NIGHTLY="$NIGHTLY"

test -s "$APP/Menrva"
if [[ "$MODE" == app ]]; then
    [[ ! -e "$WIDGET" && ! -L "$WIDGET" ]]
else
    test -s "$WIDGET/RecentWidget"
fi
echo "iPad device $MODE compile passed; no distributable package created."
