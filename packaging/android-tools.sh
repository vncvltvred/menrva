#!/usr/bin/env bash
# Resolve the Linux CI Android build-verification tools once, before assembly.
# prepare may restore the already-pinned NDK; check never installs or reselects.
set -euo pipefail

fail() { printf '::error::%s\n' "$*" >&2; exit 1; }
regular_executable() { [[ -f "$1" && -x "$1" ]]; }
require_executable() { regular_executable "$1" || fail "Missing or non-executable Android tool: $1"; }

sdk="${ANDROID_HOME:?ANDROID_HOME must be set}"
sdk="${sdk%/}"
[[ "$sdk" == /* && "$sdk" != *$'\n'* && "$sdk" != *$'\r'* && -d "$sdk" ]] ||
    fail "ANDROID_HOME must identify an existing absolute SDK directory"
version="${NDK_VERSION:?NDK_VERSION must be set}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Invalid pinned NDK version"
ndk="$sdk/ndk/$version"
llvm="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin"
readelf="$llvm/llvm-readelf"

ndk_ready() {
    regular_executable "$llvm/clang" &&
        regular_executable "$readelf" &&
        [[ -f "$ndk/source.properties" ]] &&
        [[ "$(sed -n 's/^Pkg\.Revision[[:space:]]*=[[:space:]]*//p' "$ndk/source.properties" | tr -d '\r')" == "$version" ]]
}

check_tools() {
    local tools="$1" name
    # Keep the existing newest-installed Build-Tools policy, but do not
    # fall back to older/other directories if this selected one is incomplete.
    [[ "${tools%/*}" == "$sdk/build-tools" && -d "$tools" &&
       "$tools" != *$'\n'* && "$tools" != *$'\r'* ]] ||
        fail "Selected Android Build-Tools directory is invalid: $tools"
    name="${tools##*/}"
    # Android's 16 KiB verification procedure requires Build-Tools >= 35.
    [[ "$name" =~ ^([0-9]{1,3})\.[0-9]+\.[0-9]+($|[- ]) ]] &&
        (( 10#${BASH_REMATCH[1]} >= 35 )) ||
        fail "Android Build-Tools 35.0.0 or newer required: $tools"
    require_executable "$tools/aapt2"
    require_executable "$tools/zipalign"
    require_executable "$tools/apksigner"
}

case "${1:-}" in
    prepare)
        [[ $# == 1 ]] || fail "Usage: android-tools.sh prepare"
        # Validate the already-selected SDK verify tools before an NDK install.
        shopt -s nullglob
        candidates=("$sdk"/build-tools/*/)
        (( ${#candidates[@]} > 0 )) || fail "No installed Android Build-Tools directory"
        tools="$(printf '%s\n' "${candidates[@]%/}" | LC_ALL=C sort -V | tail -n 1)"
        check_tools "$tools"
        if ! ndk_ready; then
            manager="$sdk/cmdline-tools/latest/bin/sdkmanager"
            require_executable "$manager"
            # Preserve the sdkmanager exit status; yes may receive SIGPIPE.
            (set +o pipefail; yes | "$manager" --install "ndk;$version" >/dev/null)
        fi
        require_executable "$llvm/clang"
        require_executable "$readelf"
        ndk_ready || fail "Pinned Android NDK is missing or incomplete: $ndk"
        # Commit all selected paths only after every required tool is present.
        printf 'ANDROID_NDK_HOME=%s\nMENRVA_ANDROID_BUILD_TOOLS=%s\nMENRVA_ANDROID_READELF=%s\n' \
            "$ndk" "$tools" "$readelf" >>"${GITHUB_ENV:?GITHUB_ENV must be set}"
        printf 'Android verification prerequisites: NDK %s, Build-Tools %s\n' "$version" "${tools##*/}"
        ;;
    check)
        [[ $# == 1 ]] || fail "Usage: android-tools.sh check"
        [[ "${ANDROID_NDK_HOME:-}" == "$ndk" && "${MENRVA_ANDROID_READELF:-}" == "$readelf" ]] ||
            fail "Android tools must be prepared before assembly"
        require_executable "$llvm/clang"
        require_executable "$readelf"
        ndk_ready || fail "Pinned Android NDK is missing or incomplete: $ndk"
        check_tools "${MENRVA_ANDROID_BUILD_TOOLS:?Build-Tools must be prepared before assembly}"
        ;;
    *) fail "Usage: android-tools.sh prepare|check" ;;
esac
