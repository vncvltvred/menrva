#!/usr/bin/env bash
# Deterministic Linux/CI regression of the actual Bash control flow with
# synthetic Apple tool outcomes. Never runs real security/Cargo/signing tools.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
work="$(mktemp -d "${TMPDIR:-/tmp}/procraft-macos-receipt-XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
repo="$work/repo"; mocks="$work/mocks"
mkdir -p "$repo/packaging/macos" "$repo/assets/app-icon" "$mocks" "$work/home" "$work/temp" "$work/target"
for f in package.sh signing.sh Info.plist procraft.entitlements; do
  cp "$ROOT/packaging/macos/$f" "$repo/packaging/macos/$f"
done
for f in LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md; do printf 'synthetic fixture\n' >"$repo/$f"; done
printf 'synthetic image\n' >"$repo/assets/app-icon/menrva-1024.png"
mkdir -p "$repo/assets/app-icon/hicolor/48x48/apps"
printf 'synthetic compact image\n' >"$repo/assets/app-icon/hicolor/48x48/apps/menrva.png"
cat >"$repo/packaging/macos/icns.py" <<'PY'
import sys
from pathlib import Path
Path(sys.argv[2]).write_bytes(b'synthetic icon fixture')
PY
for arch in aarch64-apple-darwin x86_64-apple-darwin; do
  mkdir -p "$work/target/$arch/release"
  printf 'synthetic slice %s\n' "$arch" >"$work/target/$arch/release/menrva"
done
cat >"$work/release-check" <<'MOCK'
#!/usr/bin/env bash
[ "${1:-}" = --verify-release ] || exit 41
[ "${MOCK_FAIL:-}" != release-check ] || exit 42
[ "${2:-}" = "$PROCRAFT_APP_VERSION" ] && exit 0
exit 78
MOCK
cat >"$mocks/dispatch" <<'MOCK'
#!/usr/bin/env bash
set -eu
cmd=${0##*/}
last=''; for arg in "$@"; do last=$arg; done
case "$cmd" in
  openssl) printf '0123456789abcdef0123456789abcdef0123456789abcdef\n' ;;
  security)
    printf 'security:%s\n' "$1" >>"$TRACE"
    [ "${MOCK_FAIL:-}" != "$1" ] || exit 51
    if [ "$1" = find-identity ] && [ "${MOCK_FAIL:-}" != no-identity ]; then
      printf '  1) 0123456789ABCDEF0123456789ABCDEF01234567 "Developer ID Application: Fixture"\n'
    fi ;;
  lipo)
    printf 'lipo:%s\n' "$1" >>"$TRACE"
    if [ "$1" = -create ]; then
      # The synthetic input markers stand for two distinct Darwin slices.
      # Do not silently accept missing, duplicate, wrong-platform, or swapped
      # input content and then manufacture a successful universal executable.
      [ "$#" = 5 ] && [ "$2" = -output ] || exit 57
      arm=0; intel=0
      for slice in "$4" "$5"; do
        [ -s "$slice" ] || exit 57
        case "$(cat "$slice")" in
          'synthetic slice aarch64-apple-darwin') [[ "$slice" == */aarch64-apple-darwin/release/menrva ]] || exit 57; arm=$((arm + 1)) ;;
          'synthetic slice x86_64-apple-darwin') [[ "$slice" == */x86_64-apple-darwin/release/menrva ]] || exit 57; intel=$((intel + 1)) ;;
          *) exit 57 ;;
        esac
      done
      [ "$arm" = 1 ] && [ "$intel" = 1 ] || exit 57
      cp "$CHECK_PROGRAM" "$3"; chmod +x "$3"
    elif [ "$1" = -info ]; then
      [ "$#" = 2 ] && [ "$2" = "$EXPECTED_UNIVERSAL" ] && [ -x "$2" ] || exit 57
    else
      # Apple's -verify_arch consumes every following argument as an architecture.
      # The input file must precede it; reject the previously accepted wrong order.
      [ "$#" = 4 ] && [ "$1" = "$EXPECTED_UNIVERSAL" ] && [ -x "$1" ] && [ "$2" = -verify_arch ] &&
        [ "$3" = arm64 ] && [ "$4" = x86_64 ] || exit 57
      [ "${MOCK_FAIL:-}" != verify-arch ] || exit 58
      printf 'lipo:verified both slices\n' >>"$TRACE"
    fi ;;
  strip|plutil|sleep) : ;;
  codesign)
    if [[ "$last" == *.dmg ]]; then owner=dmg; else owner=app; fi
    if [ "$1" = --verify ]; then action=verify; else action=sign; fi
    what="$owner-$action"; printf '%s\n' "$what" >>"$TRACE"
    [ "${MOCK_FAIL:-}" != "$what" ] || exit 52 ;;
  hdiutil)
    printf 'hdiutil:%s\n' "$1" >>"$TRACE"
    [ "${MOCK_FAIL:-}" != hdiutil ] || exit 53
    if [ "${MOCK_FAIL:-}" = empty-dmg ]; then : >"$last"; else printf 'synthetic dmg\n' >"$last"; fi ;;
  xcrun)
    what="$1-$2"; printf '%s\n' "$what" >>"$TRACE"
    [ "${MOCK_FAIL:-}" != "$what" ] || exit 54 ;;
  spctl)
    printf 'spctl\n' >>"$TRACE"; [ "${MOCK_FAIL:-}" != spctl ] || exit 55 ;;
  *) echo "unexpected mock command: $cmd" >&2; exit 56 ;;
esac
MOCK
chmod +x "$mocks/dispatch" "$work/release-check"
for cmd in openssl security lipo strip plutil sleep codesign hdiutil xcrun spctl; do ln -s dispatch "$mocks/$cmd"; done
# Exercise the creation mock itself independently of package.sh. Each refused
# invocation must leave the output absent; either valid input order is accepted.
arm_slice="$work/target/aarch64-apple-darwin/release/menrva"
intel_slice="$work/target/x86_64-apple-darwin/release/menrva"
wrong="$work/target/aarch64-apple-ios/release/menrva"
mkdir -p "$(dirname "$wrong")"
printf 'synthetic slice aarch64-apple-ios\n' >"$wrong"
mock_create() {
  env -i "PATH=$mocks:/usr/bin:/bin" "TRACE=$work/trace" "CHECK_PROGRAM=$work/release-check" \
    "$mocks/lipo" -create -output "$work/mock-universal" "$@"
}
refuse_create() {
  rm -f "$work/mock-universal"
  if mock_create "$@" >/dev/null 2>&1; then echo 'invalid mock slices accepted' >&2; exit 1; fi
  [ ! -e "$work/mock-universal" ]
}
refuse_create
refuse_create "$arm_slice"
refuse_create "$arm_slice" "$arm_slice"
refuse_create "$intel_slice" "$intel_slice"
refuse_create "$arm_slice" "$wrong"
refuse_create "$arm_slice" "$work/absent"
refuse_create "$arm_slice" "$intel_slice" "$wrong"
refuse_create "$arm_slice" "$work/release-check"
mock_create "$arm_slice" "$intel_slice"; [ -x "$work/mock-universal" ]
rm -f "$work/mock-universal"
mock_create "$intel_slice" "$arm_slice"; [ -x "$work/mock-universal" ]
rm -f "$work/mock-universal"
# Empty environment prevents accidental real credentials or signing receipt paths.
common=("PATH=$mocks:/usr/bin:/bin" "HOME=$work/home" "RUNNER_TEMP=$work/temp" "TRACE=$work/trace" "CHECK_PROGRAM=$work/release-check" "EXPECTED_UNIVERSAL=$work/target/macos-package/Menrva.app/Contents/MacOS/menrva" "GITHUB_ENV=$work/env" "GITHUB_STEP_SUMMARY=$work/summary" "GITHUB_OUTPUT=$work/output")
cert=("APPLE_CERTIFICATE_P12=Zml4dHVyZQ==" "APPLE_CERTIFICATE_PASSWORD=fixture-password")
identity="APPLE_SIGN_IDENTITY=0123456789ABCDEF0123456789ABCDEF01234567"
notary=("APPLE_API_KEY_P8=synthetic-fixture-key" "APPLE_API_KEY_ID=fixture-id" "APPLE_API_ISSUER=fixture-issuer")
reset() { : >"$work/trace"; : >"$work/env"; : >"$work/summary"; : >"$work/output"; }
no_receipt() {
  [ ! -s "$work/output" ]
  if grep -q 'macOS package complete:' "$work/summary" "$work/log"; then echo 'premature package receipt' >&2; exit 1; fi
}
setup() {
  env -i "${common[@]}" "$@" bash "$repo/packaging/macos/signing.sh" --setup >"$work/log" 2>&1
}
# Setup is strictly a configuration message, never a completed package receipt.
reset; setup
[ ! -s "$work/env" ]; grep -Fq 'Packaging pending.' "$work/summary"; no_receipt
reset; setup "${cert[@]}"
grep -Fqx "$identity" "$work/env"; grep -Fq 'Signing pending packaging.' "$work/summary"; no_receipt
reset; setup "${cert[@]}" "${notary[@]}"
grep -Fqx "APPLE_API_KEY_PATH=$work/temp/procraft-notary-key.p8" "$work/env"
grep -Fq 'Signing and notarization pending packaging.' "$work/summary"; no_receipt
if grep -q 'synthetic-fixture-key\|fixture-password' "$work/summary" "$work/log"; then echo 'fixture credentials exposed' >&2; exit 1; fi
env -i "${common[@]}" bash "$repo/packaging/macos/signing.sh" --cleanup >"$work/log" 2>&1
[ ! -e "$work/temp/procraft-notary-key.p8" ]
for fail in import no-identity; do
  reset; if setup "${cert[@]}" "MOCK_FAIL=$fail"; then echo "unexpected setup success $fail" >&2; exit 1; fi
  no_receipt

done
reset; if setup "APPLE_CERTIFICATE_P12=Zml4dHVyZQ=="; then echo 'missing password accepted' >&2; exit 1; fi; no_receipt
reset; if setup "${cert[@]}" "APPLE_API_KEY_P8=synthetic-fixture-key"; then echo 'missing notary ID accepted' >&2; exit 1; fi; no_receipt

package() {
  env -i "${common[@]}" "VERSION=1.2.3-test" "BUILD=123" "DIST=$work/dist" "CARGO_TARGET_DIR=$work/target" "$@" bash "$repo/packaging/macos/package.sh" --skip-build >"$work/log" 2>&1
}
notary_package=("$identity" "APPLE_API_KEY_PATH=$work/temp/fixture.p8" "APPLE_API_KEY_ID=fixture-id" "APPLE_API_ISSUER_ID=fixture-issuer")
printf 'synthetic fixture key\n' >"$work/temp/fixture.p8"
completed() {
  grep -Fqx "signing_mode=$1" "$work/output"
  [ "$(grep -c 'macOS package complete:' "$work/summary")" = 1 ]
  grep -Fq "$2" "$work/summary"
  [ -s "$work/dist/menrva-1.2.3-test-macos-universal.dmg" ]
  [ "$(readlink "$work/target/macos-package/Menrva.app/Contents/MacOS/procraft")" = menrva ]
  [ -x "$work/target/macos-package/Menrva.app/Contents/MacOS/menrva" ]
  grep -Fqx "lipo:verified both slices" "$work/trace"
}
printf 'synthetic slice x86_64-apple-darwin\n' >"$arm_slice"
reset; if package; then echo 'package accepted substituted synthetic slice' >&2; exit 1; fi
no_receipt
printf 'synthetic slice aarch64-apple-darwin\n' >"$arm_slice"
reset; package; completed app-ad-hoc 'ad hoc app signature; DMG unsigned, not notarized.'
if grep -q '^dmg-\|^notarytool-\|^stapler-\|^spctl$' "$work/trace"; then echo 'ad hoc path signed/notarized DMG' >&2; exit 1; fi
reset; package "$identity"; completed developer-id 'Developer ID app and DMG signatures; not notarized.'
grep -Fqx dmg-verify "$work/trace"
if grep -q '^notarytool-\|^stapler-\|^spctl$' "$work/trace"; then echo 'Developer ID-only path invoked notarization' >&2; exit 1; fi
reset; package "${notary_package[@]}"; completed developer-id-notarized 'notarization ticket stapled and validated, Gatekeeper assessment passed.'
last_checks=$(tail -n 5 "$work/trace")
[ "$last_checks" = $'notarytool-submit\nstapler-staple\nstapler-validate\nspctl\ndmg-verify' ]
# Each mocked failure is reached on the real shell route; no fallback success
# or signing claim is emitted, regardless of whether an image was created.
for fail in verify-arch app-sign app-verify release-check hdiutil empty-dmg dmg-sign dmg-verify notarytool-submit stapler-staple stapler-validate spctl; do
  reset
  if package "${notary_package[@]}" "MOCK_FAIL=$fail"; then echo "unexpected package success $fail" >&2; exit 1; fi
  no_receipt
  if [[ "$fail" = verify-arch ]]; then
    if grep -Fqx -e 'lipo:verified both slices' -e 'app-sign' "$work/trace"; then echo 'premature verification trace'; exit 1; fi
  fi
done
# Verify cannot pass against a different executable, even a same-byte fixture.
reset
if env -i "${common[@]}" "$mocks/lipo" "$work/release-check" -verify_arch arm64 x86_64; then
  echo 'verified wrong executable' >&2; exit 1
fi
if grep -Fqx 'lipo:verified both slices' "$work/trace"; then echo 'wrong executable trace'; exit 1; fi
reset; if package "$identity" "APPLE_API_KEY_PATH=$work/temp/fixture.p8"; then echo 'missing notary credentials accepted' >&2; exit 1; fi; no_receipt
# Run the actual platform-summary shell block, including its upload-ID gate.
# Extract only its precisely indented run body from the checked-in workflow.
awk '
  /^      - name: Report actual build and Apple artifacts$/ { step=1; next }
  step && /^        run: \|$/ { body=1; next }
  body { if ($0 !~ /^          /) exit; sub(/^          /, ""); print }
' "$ROOT/.github/workflows/release.yml" >"$work/report.sh"
[ -s "$work/report.sh" ]; bash -n "$work/report.sh"
report() {
  : >"$work/summary"
  env -i "${common[@]}" VERSION=1.2.3-test VERSION_STATUS=success PREVIEWS_STATUS=success APK_STATUS=success \
    DESKTOP_STATUS=success WINDOWS_ARM_STATUS=success LINUX_ARM_STATUS=success MAC_STATUS=success \
    "MAC_ARTIFACT=$1" "MAC_SIGNING_MODE=$2" IPAD_STATUS=skipped IPAD_ARTIFACT= REPOSITORY_PRIVATE=false \
    RELEASE_MAC= RELEASE_IPAD=false GITHUB_EVENT_NAME=push bash "$work/report.sh"
}
report 123 app-ad-hoc; grep -Fq 'DMG unsigned, not notarized.' "$work/summary"
report 123 developer-id; grep -Fq 'Developer ID app and DMG signatures; not notarized.' "$work/summary"
report 123 developer-id-notarized; grep -Fq 'notarization ticket stapled and validated, Gatekeeper assessment passed.' "$work/summary"
report 123 ''; grep -Fq 'No recognized completed package signing receipt' "$work/summary"
report '' developer-id-notarized; grep -Fq 'No universal DMG upload receipt.' "$work/summary"
if grep -q 'Gatekeeper assessment passed' "$work/summary"; then echo 'claim without upload receipt' >&2; exit 1; fi
printf 'macOS receipt tests passed: configuration, 3 simulated success modes, 14 package and 4 setup failures, 5 upload-summary cases, 10 creation controls, wrong-executable and failed-verify trace controls\n'
