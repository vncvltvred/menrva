#!/usr/bin/env bash
# Isolated argument, target separation and toolchain ownership test; no compiler/network.
set -euo pipefail
here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -p "$tmp/repo/tools" "$tmp/repo/target" "$tmp/bin" "$tmp/home"
cp "$here/forge-dev.sh" "$tmp/repo/tools/forge-dev.sh"
printf '%s\n' 'ordinary cargo output' > "$tmp/repo/target/ordinary-marker"
cat > "$tmp/bin/forge" <<'STUB'
#!/usr/bin/env bash
if [[ "$1" == --version ]]; then
    printf '%s\n' "forge ${MOCK_FORGE_VERSION:-v0.2.4} (fixture, stable channel)"
    exit 0
fi
printf '%s\n' "$@" > "$MOCK_LOG.args"
printf '%s\n' "$FORGE_CARGO" "$FORGE_RUSTC" "$CARGO_TARGET_DIR" "$FORGE_HOME" "$FORGE_STORE" "$FORGE_OFFLINE" "$FORGE_STORE_VERIFY" "$CARGO_NET_OFFLINE" "$FORGE_JOBS" "$FORGE_LINKER" > "$MOCK_LOG.env"
STUB
printf '#!/bin/sh\nprintf "fixture cargo\\n"\n' > "$tmp/bin/cargo"
cat > "$tmp/bin/rustc" <<'STUB'
#!/bin/sh
printf 'fixture rustc\ncommit-hash: %s\nhost: x86_64-unknown-linux-gnu\n' "${MOCK_RUSTC_COMMIT:-wrong}"
STUB
chmod +x "$tmp/bin/"*
export MENRVA_FORGE_BIN="$tmp/bin/forge" FORGE_CARGO="$tmp/bin/cargo" FORGE_RUSTC="$tmp/bin/rustc" MENRVA_FORGE_CACHE_ROOT="$tmp/private-cache" HOME="$tmp/home" MOCK_LOG="$tmp/observed" MENRVA_FORGE_JOBS=2
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
run="$tmp/repo/tools/forge-dev.sh"
refuse() { if "$@" > /dev/null 2>&1; then echo 'unexpected admission' >&2; exit 1; fi; }
"$run" --help >/dev/null
refuse "$run" release
refuse "$run" engine-check --release
refuse env FORGE_RUSTC= "$run" engine-check
refuse env MOCK_FORGE_VERSION=v0.2.3 "$run" engine-check
refuse env RUSTFLAGS=-Zcodegen-backend=llvm "$run" engine-check
refuse env MENRVA_FORGE_JOBS=0 "$run" engine-check
refuse "$run" engine-test-codegen
printf 'not the signed plugin\n' > "$tmp/bin/plugin.so"
refuse env MENRVA_FORGE_CODEGEN_PLUGIN="$tmp/bin/plugin.so" "$run" engine-test-codegen
refuse env MENRVA_FORGE_CODEGEN_PLUGIN="$tmp/bin/plugin.so" MOCK_RUSTC_COMMIT=20ddd01716a87c0fcf06ae4752d85a4abc15bcdf "$run" engine-test-codegen
ln -s "$tmp/bin/plugin.so" "$tmp/bin/plugin-symlink.so"
refuse env MENRVA_FORGE_CODEGEN_PLUGIN="$tmp/bin/plugin-symlink.so" MOCK_RUSTC_COMMIT=20ddd01716a87c0fcf06ae4752d85a4abc15bcdf "$run" engine-test-codegen
ln -s "$tmp/repo/target" "$tmp/repo/target/forge-development-llvm"
refuse "$run" engine-check
rm "$tmp/repo/target/forge-development-llvm"
"$run" engine-check >/dev/null
printf '%s\n' check --llvm --locked --offline -p menrva-engine --tests > "$tmp/expected.args"
cmp "$tmp/expected.args" "$MOCK_LOG.args"
printf '%s\n' "$tmp/bin/cargo" "$tmp/bin/rustc" "$tmp/repo/target/forge-development-llvm" "$tmp/private-cache/home" "$tmp/private-cache/store" 1 1 true 2 system > "$tmp/expected.env"
cmp "$tmp/expected.env" "$MOCK_LOG.env"
"$run" engine-test >/dev/null
printf '%s\n' test --llvm --locked --offline -p menrva-engine --lib > "$tmp/expected.args"
cmp "$tmp/expected.args" "$MOCK_LOG.args"
"$run" desktop-check >/dev/null
printf '%s\n' check --llvm --locked --offline -p menrva-core -p menrva-gpu -p menrva-desktop --tests --bin menrva > "$tmp/expected.args"
cmp "$tmp/expected.args" "$MOCK_LOG.args"
test "$(cat "$tmp/repo/target/ordinary-marker")" = 'ordinary cargo output'
echo 'Forge development helper: exact three presets, toolchain/cache isolation and eleven refusal controls passed.'
