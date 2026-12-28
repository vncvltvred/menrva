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
# Keep the received bytes until the text format is checked. A shell command
# substitution silently discards NUL bytes, which could repair an invalid row.
manifest="$(mktemp "$HERE/.release.json.sums.XXXXXXXX")"
trap 'rm -f -- "$manifest"' EXIT
curl -fsSL "https://github.com/$REPO/releases/download/$TAG/SHA256SUMS.txt" >"$manifest"
if IFS= read -r -d '' SUMS <"$manifest"; then
  echo 'invalid NUL in release checksum manifest' >&2
  exit 1
fi
rm -f -- "$manifest"
trap - EXIT

# The release producer writes GNU sha256sum's untagged format: a lowercase
# digest, one separator space, and a text (space) or binary (*) mode flag.
# Detect exact candidate basenames even in malformed rows, so a broken
# Menrva row cannot disappear and silently select a historical ProCraft feed.
# Other asset names remain unrelated; only the chosen stem needs two valid,
# unambiguous architecture records.
checksum_line='^([0-9a-f]{64}) [ *](.+)$'
# GNU escapes backslash, newline and carriage return in filenames and
# prefixes such a checksum line with a backslash. The selected assets are
# ordinary names, but a complete escaped unrelated name must not be split.
escaped_checksum_line='^\\([0-9a-f]{64}) [ *](.+)$'
escaped_name='^([^\\]|\\[\\nr])+$'
# GNU --tag uses SHA256 (filename) = digest, which the producer does not
# emit. Recognize the complete tagged filename as an unsupported candidate,
# not as a digest or a loose token. GNU may prefix the line with a backslash
# when escaping a filename containing a backslash, newline or carriage return.
# Even an incomplete tagged record belongs to this grammar, not the
# whitespace-token scan for malformed untagged records.
tagged_prefix='^[[:blank:]]*(\\)?SHA256[[:blank:]]*\((.*)$'
tagged_name='^(.*)\)([[:blank:]]*=|[[:blank:]]*$)'
candidate() {
  case "$1" in
    "menrva-$VERSION-linux-x86_64.tar.gz"|"menrva-$VERSION-linux-aarch64.tar.gz"|\
    "procraft-$VERSION-linux-x86_64.tar.gz"|"procraft-$VERSION-linux-aarch64.tar.gz") return 0 ;;
    *) return 1 ;;
  esac
}
declare -A seen=() digests=() invalid=()
while IFS= read -r line; do
  line="${line%$'\r'}"
  if [[ "$line" =~ $tagged_prefix ]]; then
    file="${BASH_REMATCH[2]}"
    if [[ "$file" =~ $tagged_name ]]; then
      file="${BASH_REMATCH[1]}"
    fi
    # With no complete closing delimiter, only an exact remaining basename
    # identifies a candidate; do not guess the subject from internal words.
    if candidate "$file"; then
      seen["$file"]=1
      invalid["$file"]=1
    fi
    continue
  fi
  # A grammatically complete untagged record names the entire filename
  # after the mode byte. A selected basename inside an unrelated filename
  # is not a record for the selected asset.
  if [[ "$line" =~ $checksum_line ]]; then
    digest="${BASH_REMATCH[1]}"
    file="${BASH_REMATCH[2]}"
    if candidate "$file"; then
      seen["$file"]=1
      if [[ -n "${digests[$file]+present}" ]]; then
        invalid["$file"]=1
      else
        digests["$file"]="$digest"
      fi
    fi
    continue
  fi
  if [[ "$line" =~ $escaped_checksum_line ]]; then
    file="${BASH_REMATCH[2]}"
    if [[ "$file" =~ $escaped_name ]]; then
      # Every permitted escape decodes to a character not present in any
      # selected basename. A selected unescaped name in this non-producer
      # form is still an unsupported candidate, not a valid record.
      if candidate "$file"; then
        seen["$file"]=1
        invalid["$file"]=1
      fi
      continue
    fi
  fi
  # Incomplete or malformed rows still fail closed for a named candidate.
  IFS=$' \t' read -r -a words <<<"$line"
  for word in "${words[@]}"; do
    file="${word#\*}"
    if candidate "$file"; then
      seen["$file"]=1
      invalid["$file"]=1
    fi
  done
done <<<"$SUMS"

stem=procraft
modern_x86="menrva-$VERSION-linux-x86_64.tar.gz"
modern_arm="menrva-$VERSION-linux-aarch64.tar.gz"
if [[ -n "${seen[$modern_x86]+present}" || -n "${seen[$modern_arm]+present}" ]]; then
  stem=menrva
fi
sum() {
  local wanted="$1-$VERSION-linux-$2.tar.gz"
  [[ -z "${invalid[$wanted]+present}" && -n "${digests[$wanted]+present}" ]] ||
    { echo "error: $TAG requires exactly one valid checksum for $wanted" >&2; return 1; }
  printf '%s' "${digests[$wanted]}"
}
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
