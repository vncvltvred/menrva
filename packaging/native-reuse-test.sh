#!/usr/bin/env bash
# Fast native build-script control. This intentionally uses a tiny Cargo
# protocol stub for the receipt stage only: it does not compile Swift/Rust
# or qualify any IPA, MSI, DMG, AppImage or other release executable.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
command -v python3 >/dev/null
command -v shasum >/dev/null
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
CASE="$TMP/checkout with spaces"
mkdir -p "$CASE/ios" "$CASE/crates/core" "$CASE/android/bindgen" "$CASE/assets/app-icon" "$CASE/home/.cargo/bin"
cp "$ROOT/ios/build-rust.sh" "$CASE/ios/build-rust.sh"
for f in Cargo.lock crates/core/Cargo.toml crates/core/uniffi.toml android/bindgen/Cargo.toml assets/app-icon/procraft-1024.png; do
  printf 'fixture %s\n' "$f" >"$CASE/$f"
done
MOCK_BINDGEN="$CASE/fixture bindgen"
printf 'generator v1\n' >"$MOCK_BINDGEN"
chmod +x "$MOCK_BINDGEN"
MOCK_LOG="$CASE/cargo-calls"
: >"$MOCK_LOG"
MOCK_ROOT="$CASE"
MOCK_SOURCE=one
export MOCK_BINDGEN MOCK_LOG MOCK_ROOT MOCK_SOURCE

cat >"$CASE/home/.cargo/bin/cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail
mode="$1"; shift
printf '%s\n' "$mode" >>"$MOCK_LOG"
case "$mode" in
  rustc)
    target=
    while [ "$#" -gt 0 ]; do
      case "$1" in --target) target="$2"; shift 2 ;; *) shift ;; esac
    done
    test -n "$target"
    mkdir -p "$CARGO_TARGET_DIR/$target/release"
    printf 'static library %s %s\n' "$target" "$MOCK_SOURCE" >"$CARGO_TARGET_DIR/$target/release/libprocraft_core.a"
    ;;
  build)
    python3 -c 'import json,os; print(json.dumps({"reason":"compiler-artifact","target":{"name":"uniffi-bindgen","kind":["bin"]},"executable":os.environ["MOCK_BINDGEN"],"fresh":True}))'
    ;;
  run)
    lib=; out=
    while [ "$#" -gt 0 ]; do
      case "$1" in generate) lib="$2"; shift 2 ;; --out-dir) out="$2"; shift 2 ;; *) shift ;; esac
    done
    test -f "$lib"
    test -n "$out"
    mkdir -p "$out"
    for f in ProCraftCore.swift ProCraftCoreFFI.h ProCraftCoreFFI.modulemap; do
      { printf 'generated %s\n' "$f"; shasum -a 256 "$lib" "$MOCK_BINDGEN" "$MOCK_ROOT/crates/core/uniffi.toml"; } >"$out/$f"
    done
    ;;
  *) exit 42 ;;
esac
STUB
chmod +x "$CASE/home/.cargo/bin/cargo"

invoke() {
  # Relative CARGO_TARGET_DIR deliberately resolved by the real script in
  # the checkout, not the caller's current directory.
  (cd "$TMP" && HOME="$CASE/home" CARGO_TARGET_DIR=cache bash "$CASE/ios/build-rust.sh" "$1")
}
calls() { grep -c "^$1$" "$MOCK_LOG"; }
snapshot() {
  python3 -c 'import hashlib,json,pathlib,sys
root=pathlib.Path(sys.argv[1])
files={}
for p in sorted(root.rglob("*")):
    if p.is_file():
        files[str(p.relative_to(root))]=(hashlib.sha256(p.read_bytes()).hexdigest(),p.stat().st_mtime_ns)
print(json.dumps(files,sort_keys=True))' "$1"
}
G="$CASE/ios/Generated"

invoke iphoneos
test "$(calls rustc)" = 1
test "$(calls build)" = 1
test "$(calls run)" = 1
test -s "$CASE/cache/aarch64-apple-ios/release/libprocraft_core.a"
# Stable byte-and-mtime receipt, not merely file-size equality or a warm timestamp.
find "$G" -type f -exec touch -t 200101010101 {} +
before="$(snapshot "$G")"
invoke iphoneos
test "$(calls rustc)" = 2
test "$(calls build)" = 2
test "$(calls run)" = 1
test "$(snapshot "$G")" = "$before"
cp "$G/include/ProCraftCoreFFI.h" "$TMP/original-header"
printf 'corrupted header\n' >"$G/include/ProCraftCoreFFI.h"
invoke iphoneos
test "$(calls run)" = 2
cmp "$TMP/original-header" "$G/include/ProCraftCoreFFI.h"
MOCK_SOURCE=two; export MOCK_SOURCE
invoke iphoneos
test "$(calls run)" = 3
printf 'generator v2\n' >"$MOCK_BINDGEN"
invoke iphoneos
test "$(calls run)" = 4
rm "$G/include/module.modulemap"
invoke iphoneos
test "$(calls run)" = 5
printf 'different config\n' >>"$CASE/crates/core/uniffi.toml"
invoke iphoneos
test "$(calls run)" = 6
printf 'invalid receipt\n' >"$G/.swift-bindings-receipt"
invoke iphoneos
test "$(calls run)" = 7
invoke iphonesimulator
test "$(calls run)" = 8
test -s "$G/lib/iphoneos/libprocraft_core.a"
test -s "$G/lib/iphonesimulator/libprocraft_core.a"
invoke iphoneos
test "$(calls run)" = 9
test "$(calls rustc)" = 10
test "$(calls build)" = 10

# Actual authored native localization resources and read/write behavior:
# app-only and widget-only builds must not rewrite byte-identical outputs.
LOCALE="$TMP/localizations with spaces"
bash "$ROOT/ios/localize.sh" "$LOCALE" all
test -s "$LOCALE/Settings.bundle/Root.plist"
test -d "$LOCALE/App"
test -d "$LOCALE/Widget"
find "$LOCALE" -type f -exec touch -t 200101010101 {} +
before="$(snapshot "$LOCALE")"
bash "$ROOT/ios/localize.sh" "$LOCALE" app
test "$(snapshot "$LOCALE")" = "$before"
bash "$ROOT/ios/localize.sh" "$LOCALE" widget
test "$(snapshot "$LOCALE")" = "$before"
printf 'corrupted root\n' >"$LOCALE/Settings.bundle/Root.plist"
bash "$ROOT/ios/localize.sh" "$LOCALE" app
cmp "$ROOT/ios/Settings.bundle/Root.plist" "$LOCALE/Settings.bundle/Root.plist"
echo "native reuse controls: exact cold/warm/corrupt/config/generator/platform receipt; actual locale bytes and mtimes"
