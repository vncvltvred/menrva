#!/usr/bin/env bash
# Builds the core (crates/core) for the iPad app as a static library, with its Swift bindings and
# the app's icon, into ios/Generated:
#
#   lib/<platform>/libprocraft_core.a     the core for the iPad (iphoneos) or the simulator
#                                         (iphonesimulator), always optimized (a debug engine is too
#                                         slow to paint with)
#   ProCraftCore.swift                    the bindings, compiled into the app
#   include/ProCraftCoreFFI.h             their C half, a module on the Swift import path
#   include/module.modulemap
#   Assets.xcassets                       the app icon (assets/app-icon/procraft-1024.png)
#
# Usage: ios/build-rust.sh [iphoneos | iphonesimulator]
#
# Xcode runs it before each build (PLATFORM_NAME says which); build-ipa.sh runs it before making
# the project. Needs Rust with the aarch64-apple-ios and aarch64-apple-ios-sim targets. The static
# library comes from the same crate as Android's .so (`cargo rustc --crate-type staticlib`), so its
# Cargo.toml is left as it is.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="$ROOT/ios/Generated"
PLATFORM="${1:-${PLATFORM_NAME:-iphoneos}}"
case "$PLATFORM" in
  iphoneos) TARGET=aarch64-apple-ios ;;
  iphonesimulator) TARGET=aarch64-apple-ios-sim ;;
  *) echo "unknown platform: $PLATFORM" >&2; exit 2 ;;
esac
# cargo as the user's shell has it; Xcode's settings are the app's, not those of cargo's host tools
# (an SDKROOT of the iPad's would have the build scripts linked for it), which link with the Mac's
export PATH="$HOME/.cargo/bin:$PATH"
unset SDKROOT
if [ -n "${DEVELOPER_SDK_DIR:-}" ]; then
  export LIBRARY_PATH="$DEVELOPER_SDK_DIR/MacOSX.sdk/usr/lib${LIBRARY_PATH:+:$LIBRARY_PATH}"
fi
export IPHONEOS_DEPLOYMENT_TARGET=17.0
# Cargo must establish freshness on every invocation, including the Xcode
# pre-build after build-ipa.sh and a later optional widget archive. A receipt
# below can skip only unchanged generated output, never the target build.
cd "$ROOT"
TARGET_DIR="$(mkdir -p "${CARGO_TARGET_DIR:-$ROOT/target}" && cd "${CARGO_TARGET_DIR:-$ROOT/target}" && pwd)"
export CARGO_TARGET_DIR="$TARGET_DIR"
echo "==> the core for $PLATFORM ($TARGET)"
start=$SECONDS
cargo rustc --locked --release --target "$TARGET" -p procraft-core --lib --crate-type staticlib
echo "==> iOS Cargo build: $((SECONDS-start))s"

mkdir -p "$OUT/lib/$PLATFORM" "$OUT/include"
LIB="$OUT/lib/$PLATFORM/libprocraft_core.a"
SOURCE_LIB="$TARGET_DIR/$TARGET/release/libprocraft_core.a"
[ -s "$SOURCE_LIB" ] || { echo "error: Cargo's static library is missing" >&2; exit 1; }
# Same bytes mean same inputs to Xcode's linker; keep the old output's mtime.
# Changed files must still acquire a new mtime, as the original cp did.
update() { cmp -s "$1" "$2" || cp "$1" "$2"; }
if cmp -s "$SOURCE_LIB" "$LIB"; then
  echo "==> identical $PLATFORM static library retained"
else
  cp "$SOURCE_LIB" "$LIB"
fi

# Generated/ is private build output in this checkout, not a cross-run CI
# cache. A fresh workspace must generate; a device and simulator receipt
# cannot substitute for one another. Run one Xcode build per checkout.
SCRATCH="$(mktemp -d "$OUT/.rust-build.XXXXXX")"
trap 'rm -rf "$SCRATCH"' EXIT
SWIFT="$OUT/ProCraftCore.swift"
HEADER="$OUT/include/ProCraftCoreFFI.h"
MODULEMAP="$OUT/include/module.modulemap"
RECEIPT="$OUT/.swift-bindings-receipt"
binding_outputs() {
  shasum -a 256 "$SWIFT" "$HEADER" "$MODULEMAP"
}

echo "==> its Swift bindings"
start=$SECONDS
CACHEABLE=0
# Ask Cargo for the actual freshly checked host executable, not a guessed
# target/debug path. If the optional parser/hash tools are absent, the
# original uncached generator runs, with exactly the same options.
if command -v python3 >/dev/null && command -v shasum >/dev/null; then
  if BINDGEN_EXE="$(cargo build --quiet --locked -p procraft-bindgen --bin uniffi-bindgen \
      --message-format=json-render-diagnostics | python3 -c '
import json, sys
paths = set()
for line in sys.stdin:
    if not line.lstrip().startswith("{"):
        continue
    msg = json.loads(line)
    target = msg.get("target", {})
    if (msg.get("reason") == "compiler-artifact" and target.get("name") == "uniffi-bindgen"
            and "bin" in target.get("kind", []) and msg.get("executable")):
        paths.add(msg["executable"])
if len(paths) != 1:
    raise SystemExit("Cargo did not report one host bindgen executable")
print(next(iter(paths)))
')"; then
    if [ -x "$BINDGEN_EXE" ]; then
      # Exact current target library and generator bytes, pinned UniFFI
      # dependencies, configuration and invocation. No mtime-only shortcut.
      KEY="$(printf 'PROCRAFT-SWIFT/1 %s %s\n' "$PLATFORM" "$TARGET"
              shasum -a 256 "$LIB" "$BINDGEN_EXE" "$ROOT/Cargo.lock" \
                "$ROOT/crates/core/Cargo.toml" "$ROOT/crates/core/uniffi.toml" \
                "$ROOT/android/bindgen/Cargo.toml" "$ROOT/ios/build-rust.sh")"
      CACHEABLE=1
    fi
  fi
fi

if [ "$CACHEABLE" = 1 ] && [ -s "$RECEIPT" ] &&
    [ "$(wc -c <"$RECEIPT")" -le 16384 ] &&
    [ -s "$SWIFT" ] && [ -s "$HEADER" ] && [ -s "$MODULEMAP" ] &&
    OUTPUTS="$(binding_outputs)" &&
    [ "$(cat "$RECEIPT")" = "$KEY"$'\n'"$OUTPUTS" ]; then
  echo "==> identical verified Swift bindings retained (no generation)"
else
  BINDINGS="$SCRATCH/bindings"
  # Keep cargo run's own environment/loader handling for the actual generator.
  cargo run --quiet --locked -p procraft-bindgen -- generate "$LIB" \
    --language swift --out-dir "$BINDINGS" --no-format
  for file in ProCraftCore.swift ProCraftCoreFFI.h ProCraftCoreFFI.modulemap; do
    [ -s "$BINDINGS/$file" ] || { echo "error: incomplete Swift bindings ($file)" >&2; exit 1; }
  done
  update "$BINDINGS/ProCraftCore.swift" "$SWIFT"
  update "$BINDINGS/ProCraftCoreFFI.h" "$HEADER"
  update "$BINDINGS/ProCraftCoreFFI.modulemap" "$MODULEMAP"
  # Publish only after the real generator and all three outputs succeeded.
  if [ "$CACHEABLE" = 1 ]; then
    { printf '%s\n' "$KEY"; binding_outputs; } >"$SCRATCH/receipt"
    mv -f "$SCRATCH/receipt" "$RECEIPT"
  else
    rm -f "$RECEIPT"
  fi
  echo "==> Swift bindings generated"
fi
echo "==> Swift binding stage: $((SECONDS-start))s"

echo "==> the app icon"
ICON="$OUT/Assets.xcassets/AppIcon.appiconset"
mkdir -p "$ICON"
printf '{"info":{"author":"xcode","version":1}}\n' >"$SCRATCH/assets.json"
cat >"$SCRATCH/icon.json" <<'JSON'
{
  "images": [{ "filename": "AppIcon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024" }],
  "info": { "author": "xcode", "version": 1 }
}
JSON
update "$SCRATCH/assets.json" "$OUT/Assets.xcassets/Contents.json"
update "$SCRATCH/icon.json" "$ICON/Contents.json"
update "$ROOT/assets/app-icon/procraft-1024.png" "$ICON/AppIcon.png"
