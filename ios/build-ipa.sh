#!/usr/bin/env bash
# Build one unsigned sideloadable Apple mobile app, iPad by default.
# ios/build-ipa.sh [--edition ipad|mini]
# Separate Menrva/MenrvaMini schemes, versions, app IDs and output names.
# Both use the same locked iOS core/Generated bindings at the FULL version.
# VERSION/BUILD refer to Full; Mini's version/build come from the shared
# Mini release resolver (MINI_VERSION/MINI_BUILD, if given, must agree).
# The iPad widget setting is preserved; Mini explicitly disables it.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT/ios/release-edition.sh"
select_edition "$@"
SHORT="${VERSION%%-*}"
case "$VERSION" in *-*) NIGHTLY="$VERSION" ;; *) NIGHTLY="" ;; esac
DIST="$(mkdir -p "${DIST:-$ROOT/dist}" && cd "${DIST:-$ROOT/dist}" && pwd)"
TARGET_DIR="$(cd "$ROOT" && mkdir -p "${CARGO_TARGET_DIR:-$ROOT/target}" && cd "${CARGO_TARGET_DIR:-$ROOT/target}" && pwd)"
export CARGO_TARGET_DIR="$TARGET_DIR"
WORK="$TARGET_DIR/ios-package-$EDITION"
IPA="$DIST/$ASSET-unsigned.ipa"
echo "==> $PRODUCT $VERSION ($SHORT, build $BUILD), unsigned; shared core $FULL_VERSION"

# Cargo checks freshness each time; the existing byte/receipt-based binding
# reuse is shared by the two sequential editions in the same checkout.
bash "$ROOT/ios/build-rust.sh" iphoneos
(cd "$ROOT/ios" && xcodegen generate --spec project.yml)

rm -rf "$WORK"
xcodebuild -project "$ROOT/ios/Menrva.xcodeproj" -scheme "$PRODUCT" -configuration Release \
  -sdk iphoneos -destination 'generic/platform=iOS' -archivePath "$WORK/$PRODUCT.xcarchive" archive \
  ARCHS=arm64 CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" \
  MARKETING_VERSION="$SHORT" CURRENT_PROJECT_VERSION="$BUILD" PROCRAFT_NIGHTLY="$NIGHTLY"

APP="$WORK/$PRODUCT.xcarchive/Products/Applications/$PRODUCT.app"
python3 "$ROOT/ios/package-identity.py" app "$APP" "$EDITION" "$VERSION" "$BUILD"
mkdir -p "$WORK/ipa/Payload"
ditto "$APP" "$WORK/ipa/Payload/$PRODUCT.app"
# Publish only the complete, specifically identified unsigned IPA. An
# archive/zip failure cannot replace a previous valid same-version IPA.
staging="$(mktemp -d "$DIST/.menrva-ipa.XXXXXX")"
trap 'rm -rf "$staging"' EXIT
(cd "$WORK/ipa" && zip -qry "$staging/package.ipa" Payload)
python3 "$ROOT/ios/package-identity.py" unsigned-ipa "$staging/package.ipa" "$EDITION" "$VERSION" "$BUILD"
publish_ipa "$staging/package.ipa" "$IPA"
echo "wrote $IPA"
ls -l "$DIST"
