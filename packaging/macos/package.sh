#!/usr/bin/env bash
# Packages the desktop app for macOS into $DIST (default dist/):
#
#   menrva-<version>-macos-universal.dmg   Menrva.app for Apple silicon and Intel Macs (macOS 11+),
#                                            beside a link to Applications to drag it onto
#
# Usage: packaging/macos/package.sh [--skip-build]
#
# VERSION is the release's (default: procraft.version in android/gradle.properties); the app's own
# version is its numbers alone (a beta's suffix left out, as the MSI's), its build number
# procraft.versionCode. Runs on a Mac with Xcode's command line tools (lipo, codesign, hdiutil),
# Rust with the aarch64-apple-darwin and x86_64-apple-darwin targets, and python3 (the icon).
#
# Signing: ad hoc by default, which a Mac runs once the user allows it (System Settings > Privacy &
# Security > Open Anyway). APPLE_SIGN_IDENTITY names a "Developer ID Application" identity in the
# keychain to sign with instead; with APPLE_API_KEY_PATH (an App Store Connect API key, .p8),
# APPLE_API_KEY_ID and APPLE_API_ISSUER_ID as well, the DMG is notarized and its ticket stapled.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$ROOT/packaging/macos"
SKIP_BUILD=0
while [ $# -gt 0 ]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,17p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
PROPERTIES="$ROOT/android/gradle.properties"
VERSION="${VERSION:-$(sed -n 's/^procraft\.version=//p' "$PROPERTIES" | tr -d '\r')}"
BUILD="${BUILD:-$(sed -n 's/^procraft\.versionCode=//p' "$PROPERTIES" | tr -d '\r')}"
[ -n "$VERSION" ] && [ -n "$BUILD" ] || { echo "no version: set VERSION and BUILD or see $PROPERTIES" >&2; exit 2; }
export PROCRAFT_APP_VERSION="$VERSION"
# the bundle's own version is numbers only
SHORT="${VERSION%%-*}"
DIST="$(mkdir -p "${DIST:-$ROOT/dist}" && cd "${DIST:-$ROOT/dist}" && pwd)"
# Cargo and the packager must resolve the same target directory, even when the
# caller uses a relative path or invokes this script outside the checkout.
TARGET_DIR="$(cd "$ROOT" && mkdir -p "${CARGO_TARGET_DIR:-$ROOT/target}" && cd "${CARGO_TARGET_DIR:-$ROOT/target}" && pwd)"
export CARGO_TARGET_DIR="$TARGET_DIR"
TARGETS="aarch64-apple-darwin x86_64-apple-darwin"
DMG="$DIST/menrva-$VERSION-macos-universal.dmg"
echo "==> Menrva $VERSION ($SHORT, build $BUILD) for macOS, universal"

# the oldest macOS the app runs on, as Info.plist says
export MACOSX_DEPLOYMENT_TARGET=11.0
if [ "$SKIP_BUILD" = 0 ]; then
  for target in $TARGETS; do
    start=$SECONDS
    (cd "$ROOT" && cargo build --release --locked -p menrva-desktop --target "$target")
    echo "==> $target Cargo build: $((SECONDS-start))s"
  done
fi

# ---- Menrva.app --------------------------------------------------------------------------------
WORK="$TARGET_DIR/macos-package"
APP="$WORK/Menrva.app"
rm -rf "$WORK"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
slices=()
for target in $TARGETS; do slices+=("$TARGET_DIR/$target/release/menrva"); done
# one binary for both kinds of Mac
lipo -create -output "$APP/Contents/MacOS/menrva" "${slices[@]}"
strip -x "$APP/Contents/MacOS/menrva"
lipo -info "$APP/Contents/MacOS/menrva"
lipo "$APP/Contents/MacOS/menrva" -verify_arch arm64 x86_64
# Internal historical launch name only, contained in the signed bundle.
ln -s menrva "$APP/Contents/MacOS/procraft"
sed -e "s|@VERSION@|$SHORT|g" -e "s|@BUILD@|$BUILD|g" "$HERE/Info.plist" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"
python3 "$HERE/icns.py" "$ROOT/assets/app-icon/menrva-1024.png" "$APP/Contents/Resources/menrva.icns" "$ROOT/assets/app-icon/hicolor/48x48/apps/menrva.png"
for f in LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md; do
  cp "$ROOT/$f" "$APP/Contents/Resources/$f"
done

# ---- signing -------------------------------------------------------------------------------------
# Report the actual completed package, not the requested signing mode.
# The ad hoc signature belongs to the app; its containing DMG is unsigned.
signing_mode=app-ad-hoc
if [ -n "${APPLE_SIGN_IDENTITY:-}" ]; then
  # the hardened runtime and a timestamp, as notarization wants; its one entitlement lets plugins'
  # code be compiled as it runs (without it they run on the interpreter)
  codesign --force --options runtime --timestamp --entitlements "$ROOT/packaging/macos/procraft.entitlements"     --sign "$APPLE_SIGN_IDENTITY" "$APP"
else
  # ad hoc: an Apple silicon Mac runs nothing unsigned
  codesign --force --sign - "$APP"
fi
codesign --verify --strict --verbose=2 "$APP"
# Native host slice of the signed universal app (lipo above verifies both
# slices). This is an exact version/loader smoke, not a GUI or ARM runtime test.
"$APP/Contents/MacOS/menrva" --verify-release "$VERSION"
"$APP/Contents/MacOS/procraft" --verify-release "$VERSION"
if "$APP/Contents/MacOS/menrva" --verify-release "$VERSION-mismatch"; then
  echo "error: release identity check accepted wrong version" >&2; exit 1
else
  status=$?; [ "$status" = 78 ] || { echo "error: release mismatch crashed or exited $status" >&2; exit 1; }
fi

# ---- .dmg ----------------------------------------------------------------------------------------
STAGE="$WORK/dmg"
mkdir -p "$STAGE"
# Same-volume rename keeps the signed bundle's contents and metadata intact.
# Restore its original working path after hdiutil (no duplicate app tree).
mv "$APP" "$STAGE/Menrva.app"
codesign --verify --strict "$STAGE/Menrva.app"
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
# hdiutil's own guess at the image's size can fall short of a large app (no space left on the
# device while copying), so it is given one: the stage's size and a fifth more, plus 20 MB
STAGE_MB=$(du -sm "$STAGE" | cut -f1)
DMG_MB=$((STAGE_MB + STAGE_MB / 5 + 20))
# hdiutil now and then finds its disk busy: tried again
for try in 1 2 3; do
  if hdiutil create -size "${DMG_MB}m" -volname Menrva -srcfolder "$STAGE" -ov -format UDZO "$DMG"; then break; fi
  [ "$try" = 3 ] && { echo "error: hdiutil failed" >&2; exit 1; }
  sleep 5
done
mv "$STAGE/Menrva.app" "$APP"
if [ -n "${APPLE_SIGN_IDENTITY:-}" ]; then
  codesign --force --timestamp --sign "$APPLE_SIGN_IDENTITY" "$DMG"
  signing_mode=developer-id
fi

# ---- notarization --------------------------------------------------------------------------------
if [ -n "${APPLE_SIGN_IDENTITY:-}" ] && [ -n "${APPLE_API_KEY_PATH:-}" ]; then
  : "${APPLE_API_KEY_ID:?set APPLE_API_KEY_ID with APPLE_API_KEY_PATH}"
  : "${APPLE_API_ISSUER_ID:?set APPLE_API_ISSUER_ID with APPLE_API_KEY_PATH}"
  xcrun notarytool submit "$DMG" --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY_ID" \
    --issuer "$APPLE_API_ISSUER_ID" --wait
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$DMG"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$DMG"
  signing_mode=developer-id-notarized
fi

# Verify the final image signature, including after stapling if requested.
# Report nothing as completed if any signing, validation or packaging step failed.
if [ -n "${APPLE_SIGN_IDENTITY:-}" ]; then
  codesign --verify --strict --verbose=2 "$DMG"
fi
[ -s "$DMG" ] || { echo "error: missing or empty final DMG" >&2; exit 1; }
echo "wrote $DMG"
ls -l "$DIST"
case "$signing_mode" in
  app-ad-hoc) receipt="macOS package complete: verified ad hoc app signature; DMG unsigned, not notarized." ;;
  developer-id) receipt="macOS package complete: verified Developer ID app and DMG signatures; not notarized." ;;
  developer-id-notarized) receipt="macOS package complete: verified Developer ID app and DMG signatures; notarization ticket stapled and validated, Gatekeeper assessment passed." ;;
esac
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then printf '%s\n' "$receipt" >>"$GITHUB_STEP_SUMMARY"; fi
if [ -n "${GITHUB_OUTPUT:-}" ]; then printf 'signing_mode=%s\n' "$signing_mode" >>"$GITHUB_OUTPUT"; fi
printf '%s\n' "$receipt"
echo "==> done"
