#!/usr/bin/env bash
# Resolve the Linux Android prerequisites once before Gradle or native compilation.
# Release prepare/check require the APK verifiers; CI prepare-ci/check-ci require
# only the pinned compiler, not release packaging or signing tools.
# Preparation may restore the pinned NDK; checks never install or reselect.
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

ndk_compiler_ready() {
    regular_executable "$llvm/clang" &&
        [[ -f "$ndk/source.properties" ]] &&
        [[ "$(sed -n 's/^Pkg\.Revision[[:space:]]*=[[:space:]]*//p' "$ndk/source.properties" | tr -d '\r')" == "$version" ]]
}
ndk_ready() { ndk_compiler_ready && regular_executable "$readelf"; }

restore_ndk() {
    local manager="$sdk/cmdline-tools/latest/bin/sdkmanager"
    require_executable "$manager"
    # Preserve the sdkmanager exit status; yes may receive SIGPIPE.
    (set +o pipefail; yes | "$manager" --install "ndk;$version" >/dev/null)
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
            restore_ndk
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
    prepare-ci)
        [[ $# == 1 ]] || fail "Usage: android-tools.sh prepare-ci"
        if ! ndk_compiler_ready; then
            restore_ndk
        fi
        require_executable "$llvm/clang"
        ndk_compiler_ready || fail "Pinned Android compiler is missing or incomplete: $ndk"
        printf 'ANDROID_NDK_HOME=%s\n' "$ndk" >>"${GITHUB_ENV:?GITHUB_ENV must be set}"
        printf 'Android CI compiler prerequisite: NDK %s\n' "$version"
        ;;
    check-ci)
        [[ $# == 1 ]] || fail "Usage: android-tools.sh check-ci"
        [[ "${ANDROID_NDK_HOME:-}" == "$ndk" ]] ||
            fail "Android CI compiler must be prepared before Gradle checks"
        require_executable "$llvm/clang"
        ndk_compiler_ready || fail "Pinned Android compiler is missing or incomplete: $ndk"
        ;;
    *) fail "Usage: android-tools.sh prepare|check|prepare-ci|check-ci" ;;
esac
