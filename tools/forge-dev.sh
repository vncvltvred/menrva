#!/usr/bin/env bash
# Opt-in LLVM development cache. Never used by release or ordinary CI.
set -euo pipefail
usage() {
    cat <<'HELP'
Usage: tools/forge-dev.sh {engine-check|engine-test|desktop-check|--help}

Uses verified Forge v0.2.4 only as an LLVM build-cache frontend.
No automatic installation, release build or codegen switch. Cargo and Forge run offline.
Set MENRVA_FORGE_BIN to the absolute path of your verified Forge executable.
Set FORGE_CARGO and FORGE_RUSTC together to pin actual toolchain binaries;
otherwise the active installed Rust toolchain is used.
MENRVA_FORGE_CACHE_ROOT overrides the shared per-version private cache root.
MENRVA_FORGE_JOBS overrides the default of one Cargo job.
HELP
}
[[ $# -eq 1 ]] || { usage >&2; exit 2; }
case "$1" in
    --help|-h) usage; exit 0 ;;
    engine-check) args=(check --llvm --locked --offline -p menrva-engine --tests) ;;
    engine-test) args=(test --llvm --locked --offline -p menrva-engine --lib) ;;
    desktop-check) args=(check --llvm --locked --offline -p menrva-core -p menrva-gpu -p menrva-desktop --tests --bin menrva) ;;
    *) usage >&2; exit 2 ;;
esac
repo=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)
cd -- "$repo"
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || { echo 'Forge development cache is currently qualified only on x86-64 Linux.' >&2; exit 2; }
forge=${MENRVA_FORGE_BIN:-}
if [[ -z "$forge" ]]; then
    forge=$(command -v rforge || command -v forge || true)
fi
[[ "$forge" == /* && -x "$forge" ]] || { echo 'Provide an already verified Forge v0.2.4 executable.' >&2; exit 2; }
if [[ -n ${FORGE_CARGO:-} || -n ${FORGE_RUSTC:-} ]]; then
    [[ ${FORGE_CARGO:-} == /* && ${FORGE_RUSTC:-} == /* && -x $FORGE_CARGO && -x $FORGE_RUSTC ]] || { echo 'Set both FORGE_CARGO and FORGE_RUSTC to absolute executable paths.' >&2; exit 2; }
elif command -v rustup >/dev/null; then
    FORGE_CARGO=$(rustup which cargo)
    FORGE_RUSTC=$(rustup which rustc)
else
    FORGE_CARGO=$(command -v cargo)
    FORGE_RUSTC=$(command -v rustc)
fi
[[ "$FORGE_CARGO" == /* && "$FORGE_RUSTC" == /* && -x $FORGE_CARGO && -x $FORGE_RUSTC ]] || { echo 'No exact installed Rust toolchain.' >&2; exit 2; }
export FORGE_CARGO FORGE_RUSTC RUSTC="$FORGE_RUSTC"
export FORGE_OFFLINE=1 CARGO_NET_OFFLINE=true
if [[ ${RUSTFLAGS:-} == *codegen-backend* || ${CARGO_ENCODED_RUSTFLAGS:-} == *codegen-backend* ]]; then
    echo 'Explicit alternate codegen flags are not supported by the LLVM development cache.' >&2; exit 2
fi
version=$("$forge" --version)
[[ ${version%%$'\n'*} == 'forge v0.2.4 ('* ]] || { echo 'Unexpected Forge version; see docs/forge-development-cache.md.' >&2; exit 2; }
"$FORGE_RUSTC" -Vv
"$FORGE_CARGO" -V
# Different targets and cache namespaces from normal Cargo and release artifacts.
cache=${MENRVA_FORGE_CACHE_ROOT:-${XDG_CACHE_HOME:-$HOME/.cache}/menrva/forge-v0.2.4-llvm}
[[ "$cache" == /* ]] || { echo 'Cache root must be absolute.' >&2; exit 2; }
if [[ -e "$cache" && ! -d "$cache" ]]; then echo 'Cache root is not a directory.' >&2; exit 2; fi
jobs=${MENRVA_FORGE_JOBS:-1}
[[ "$jobs" =~ ^[1-9][0-9]*$ ]] || { echo 'Job count must be a positive integer.' >&2; exit 2; }
umask 077
if [[ -L "$repo/target/forge-development-llvm" ]]; then
    echo 'Refusing a symlinked Forge target directory.' >&2; exit 2
fi
mkdir -p -- "$cache/home" "$cache/store" "$repo/target/forge-development-llvm"
export FORGE_HOME="$cache/home" FORGE_STORE="$cache/store"
export CARGO_TARGET_DIR="$repo/target/forge-development-llvm"
export FORGE_STORE_VERIFY=1
export FORGE_JOBS="$jobs" FORGE_THREADS=1 FORGE_TURBO=0 FORGE_LINKER=system
export CARGO_BUILD_JOBS="$jobs"
unset RUSTC_WRAPPER RUSTC_WORKSPACE_WRAPPER FORGE_BACKEND FORGE_NO_LLVM_FALLBACK
exec "$forge" "${args[@]}"
