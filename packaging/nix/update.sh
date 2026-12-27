#!/usr/bin/env bash
# Points the Nix package (package.nix) at a release: writes release.json, beside this script, from
# the release's SHA256SUMS.txt. Run it once the release is published, then commit release.json.
# Needs Bash, curl and standard GNU coreutils, no Nix.
#
# Usage: packaging/nix/update.sh <tag> [owner/repo]    (v1.2.3-beta)
# Defaults to the current Menrva repository. An explicit repository (or the
# MENRVA_RELEASE_REPOSITORY environment override) still supports historical releases.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
(( $# == 1 || $# == 2 )) || { echo 'usage: update.sh <tag of a release, such as v1.2.3-beta> [owner/repo]' >&2; exit 2; }
TAG="$1"
[[ "$TAG" =~ ^v[0-9A-Za-z][0-9A-Za-z.-]{0,127}$ ]] || { echo 'invalid release tag' >&2; exit 2; }
VERSION="${TAG#v}"
# Only an omitted override uses the next default; an explicitly empty
# selected repository is invalid, not permission to fetch a different feed.
REPO="${2-${MENRVA_RELEASE_REPOSITORY-vncvltvred/menrva}}"
[[ "$REPO" =~ ^[A-Za-z0-9][A-Za-z0-9_.-]{0,99}/[A-Za-z0-9][A-Za-z0-9_.-]{0,99}$ ]] || { echo 'invalid release repository' >&2; exit 2; }
SUMS="$(curl -fsSL "https://github.com/$REPO/releases/download/$TAG/SHA256SUMS.txt")"

# A release's exact artifact stems, not the installed executable name.
# Historical pinned releases retain the procraft name; new Menrva releases
# use menrva. If a Menrva asset appears, both architectures must be valid.
has_name() {
  local wanted="$1-$VERSION-linux-$2.tar.gz" digest file tail
  while read -r digest file tail; do
    file="${file%$'\r'}"; file="${file#\*}"
    if [ "$file" = "$wanted" ]; then return 0; fi
  done <<<"$SUMS"
  return 1
}
sum() {
  local wanted="$1-$VERSION-linux-$2.tar.gz" digest file tail found='' count=0
  while read -r digest file tail; do
    file="${file%$'\r'}"; file="${file#\*}"
    if [ "$file" = "$wanted" ]; then
      [[ "$digest" =~ ^[0-9a-f]{64}$ && -z "$tail" ]] || { echo "invalid checksum for $wanted" >&2; return 1; }
      count=$((count+1)); found="$digest"
    fi
  done <<<"$SUMS"
  [ "$count" = 1 ] || { echo "error: $TAG requires exactly one checksum for $wanted" >&2; return 1; }
  printf '%s' "$found"
}
stem=procraft
if has_name menrva x86_64 || has_name menrva aarch64; then stem=menrva; fi
X86_64="$(sum "$stem" x86_64)"
AARCH64="$(sum "$stem" aarch64)"

# Do not truncate the previous receipt before every checked byte is staged.
# A same-directory rename publishes either the old or the complete new JSON.
receipt="$HERE/release.json"
[[ ! -L "$receipt" && ( ! -e "$receipt" || -f "$receipt" ) ]] ||
  { echo 'release.json is not a regular receipt' >&2; exit 1; }
temporary="$(mktemp "$HERE/.release.json.XXXXXXXX")"
trap 'rm -f -- "$temporary"' EXIT
cat >"$temporary" <<JSON
{
  "version": "$VERSION",
  "assetStem": "$stem",
  "repository": "$REPO",
  "sha256": {
    "x86_64": "$X86_64",
    "aarch64": "$AARCH64"
  }
}
JSON
chmod 0644 "$temporary"
mv -fT -- "$temporary" "$receipt"
trap - EXIT
echo "release.json is at $TAG"
