#!/usr/bin/env bash
# One Mini version for Android and iPhone. Reuse the exact tag resolver's
# numeric/date validation; inherit only the full release's nightly suffix.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
full="${1:?usage: mini-release-name.sh <resolved full version>}"
[ "$#" = 1 ] || exit 2
props="$ROOT/mini/android/version.properties"
base="$(sed -n 's/^mini\.version=//p' "$props" | tr -d '\r')"
build="$(sed -n 's/^mini\.versionCode=//p' "$props" | tr -d '\r')"
a="$(mktemp)"; trap 'rm -f "$a"' EXIT
resolve_tag() {
  : >"$a"
  GITHUB_EVENT_NAME=push GITHUB_REF_TYPE=tag GITHUB_REF_NAME="v$1" bash "$ROOT/packaging/release-name.sh" "$a"
}
resolve_tag "$full"
[ "$(sed -n 's/^version=//p' "$a")" = "$full" ]
resolve_tag "$base"
[ "$(sed -n 's/^version=//p' "$a")" = "$base" ]
[ "$(sed -n 's/^nightly=//p' "$a")" = false ] || { echo 'tracked Mini version must be a base release' >&2; exit 1; }
[ "$(sed -n 's/^build=//p' "$a")" = "$build" ] || { echo 'tracked Mini versionCode disagrees with resolver' >&2; exit 1; }
version="$base"
case "$full" in *-nightly.*) version="$base-nightly.${full##*-nightly.}" ;; esac
resolve_tag "$version"
if [ "$(sed -n 's/^version=//p' "$a")" != "$version" ] || [ "$(sed -n 's/^build=//p' "$a")" != "$build" ]; then
  echo 'Mini version/build disagrees with the canonical release resolver' >&2
  exit 1
fi
printf 'mini_version=%s\nmini_build=%s\n' "$version" "$build"
