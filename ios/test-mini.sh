#!/usr/bin/env bash
# Real Mini native hosted and UI tests on Apple silicon's iPhone simulator.
# Generated/ and Cargo target output belong to this checkout. Do not run concurrently
# with an iPad/another Mini build in the same checkout.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
[ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ] || {
  echo "error: Mini qualification requires an Apple silicon Mac" >&2
  exit 1
}
OUT="${MINI_TEST_OUTPUT:-$(mktemp -d "${TMPDIR:-/tmp}/menrva-mini.XXXXXX")}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"
RESULT="$OUT/MenrvaMini.xcresult"
DERIVED="$OUT/derived"
[ ! -e "$RESULT" ] && [ ! -e "$DERIVED" ] || {
  echo "error: choose a fresh MINI_TEST_OUTPUT directory" >&2
  exit 1
}
echo "Mini native test output: $OUT"
cd "$ROOT"
export PROCRAFT_WIDGET=NO
bash ios/build-rust.sh iphonesimulator 2>&1 | tee "$OUT/core.log"
(cd ios && xcodegen generate --spec project.yml) 2>&1 | tee "$OUT/xcodegen.log"

xcrun simctl list devices available -j >"$OUT/devices.json"
device="$(python3 ios/mini-test-tools.py select "$OUT/devices.json")"
echo "iPhone simulator: $device"
xcrun simctl bootstatus "$device" -b 2>&1 | tee "$OUT/simulator.log"

status=0
xcodebuild -project ios/Menrva.xcodeproj -scheme MenrvaMini -configuration Debug \
  -sdk iphonesimulator -destination "platform=iOS Simulator,id=$device" \
  -derivedDataPath "$DERIVED" -resultBundlePath "$RESULT" \
  -parallel-testing-enabled NO test \
  ARCHS=arm64 ONLY_ACTIVE_ARCH=YES CODE_SIGNING_ALLOWED=NO \
  2>&1 | tee "$OUT/xcodebuild.log" || status=$?

if [ -d "$RESULT" ]; then
  xcrun xcresulttool get test-results summary --path "$RESULT" >"$OUT/result-summary.json" || true
  xcrun xcresulttool get test-results tests --path "$RESULT" >"$OUT/result-tests.json" || {
    echo "error: native test result tree unavailable" >&2
    exit 1
  }
fi
[ "$status" = 0 ] || { echo "error: native xcodebuild test failed ($status)" >&2; exit "$status"; }
[ -s "$OUT/result-tests.json" ] || { echo "error: native test results missing" >&2; exit 1; }

python3 - "$DERIVED/Build/Products/Debug-iphonesimulator/MenrvaMini.app/Info.plist" <<'PY'
import pathlib, plistlib, sys
info = plistlib.loads(pathlib.Path(sys.argv[1]).read_bytes())
expected = {
    "CFBundleIdentifier": "hex.vncvltvred.menrva.mini",
    "CFBundleExecutable": "MenrvaMini",
    "CFBundleDisplayName": "Menrva Mini",
    "UIDeviceFamily": [1],
}
for key, value in expected.items():
    if info.get(key) != value:
        raise SystemExit(f"Mini simulator product {key}: {info.get(key)!r}, expected {value!r}")
PY
python3 ios/mini-test-tools.py verify "$ROOT" "$OUT/result-tests.json" | tee "$OUT/qualification.txt"
