#!/usr/bin/env bash
# One release identity for every native artifact. A pushed v<version> tag
# is authoritative; no need to edit or commit local-development properties.
# Manual branch runs keep the tracked Android version and code. A nightly's
# full tag appears in runtime/file names but it deliberately retains its
# base release's Android build code.
#
# This is the cross-platform supported SemVer subset used by Gradle/MSI/
# Apple bundle owners: X.Y.Z, X.Y.Z-label[.N], optional project-specific
# nightly suffix. Numeric minor/patch <100, prerelease ordinal 1..98;
# no build metadata or arbitrarily long prerelease paths that downstream
# packages cannot represent. The latest policy is unchanged (nightly only).
# Output: version, build (before Android ABI digit), title, prerelease,
# base (without nightly suffix), nightly. No outputs before all checks.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:?usage: release-name.sh <file to append the names to>}"
fail() {
  local message="$1"
  # Escape workflow command data even for malformed local environment inputs.
  message="${message//%/%25}"; message="${message//$'\r'/%0D}"; message="${message//$'\n'/%0A}"
  printf '::error::%s\n' "$message" >&2
  exit 1
}
export LC_ALL=C

# Bash 3.2 on macOS-compatible regular expressions; no GNU date or arithmetic
# on unbounded tag fragments. Leading zeroes in numeric SemVer identifiers
# are refused before conversion. The Android version-code owner packs
# ((M*100+m)*100+p)*100+rank, times 10 plus ABI digit.
CORE='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-([0-9A-Za-z-]+)(\.([1-9][0-9]*))?)?$'
NIGHTLY='^(.+)-nightly\.([0-9]{8})\.([1-9][0-9]*)$'
build_code() {
  local candidate="$1" major minor patch label ordinal
  [[ "${#candidate}" -le 128 && "$candidate" =~ $CORE ]] ||
    fail "unsupported version: $candidate (expected X.Y.Z or X.Y.Z-label[.N])"
  major="${BASH_REMATCH[1]}" minor="${BASH_REMATCH[2]}" patch="${BASH_REMATCH[3]}"
  label="${BASH_REMATCH[5]}" ordinal="${BASH_REMATCH[7]}"
  if [[ -n "$label" ]]; then
    case "$label" in
      [nN][iI][gG][hH][tT][lL][yY]|*-[nN][iI][gG][hH][tT][lL][yY]) fail "nightly requires -nightly.YYYYMMDD.N";;
    esac
    if [[ "$label" =~ ^[0-9]+$ && "$label" =~ ^0[0-9]+$ ]]; then
      fail "numeric prerelease identifier cannot have leading zeroes"
    fi
    ordinal="${ordinal:-1}"
  else
    ordinal=99
  fi
  # Length checks precede numeric arithmetic to eliminate overflow and shell
  # expression interpretation. Max APK code is 2,100,000,000 (Google Play).
  # major 210 already exceeds this once the ABI digit is appended.
  [[ "${#major}" -le 3 && "${#minor}" -le 2 && "${#patch}" -le 2 && "${#ordinal}" -le 2 ]] ||
    fail "version components exceed the existing Android code format"
  (( major <= 209 && minor <= 99 && patch <= 99 &&
     ordinal >= 1 && ordinal <= 99 )) || fail "version outside cross-platform numeric limits"
  if [[ -n "$label" ]] && (( ordinal > 98 )); then fail "prerelease ordinal must be 1..98"; fi
  build=$(( ((major * 100 + minor) * 100 + patch) * 100 + ordinal ))
  (( build > 0 && build * 10 + 3 <= 2100000000 )) ||
    fail "version exceeds the APK versionCode limit"
}
valid_date() {
  local value="$1" year month day max
  year=$((10#${value:0:4})); month=$((10#${value:4:2})); day=$((10#${value:6:2}))
  (( year >= 1 && month >= 1 && month <= 12 && day >= 1 )) ||
    fail "nightly date must be a Gregorian YYYYMMDD"
  case "$month" in
    4|6|9|11) max=30;;
    2) max=28; if (( year % 400 == 0 || (year % 4 == 0 && year % 100 != 0) )); then max=29; fi;;
    *) max=31;;
  esac
  (( day <= max )) || fail "nightly date must be a Gregorian YYYYMMDD"
}

nightly=false prerelease=false
if [[ "${GITHUB_REF_TYPE:-}" == tag && "${GITHUB_EVENT_NAME:-}" != workflow_dispatch ]]; then
  tag="${GITHUB_REF_NAME:-}"
  [[ "$tag" == v* && "${#tag}" -le 129 ]] || fail "a release tag must start with v and carry a supported version"
  version="${tag#v}"
  base="$version"
  if [[ "$version" =~ $NIGHTLY ]]; then
    base="${BASH_REMATCH[1]}"
    date="${BASH_REMATCH[2]}"
    valid_date "$date"
    nightly=true prerelease=true
  fi
  build_code "$base"
  if [[ "$nightly" == true ]]; then title="ProCraft $tag (nightly)"; else title="$tag"; fi
else
  PROPERTIES="$ROOT/android/gradle.properties"
  version="$(sed -n 's/^procraft\.version=//p' "$PROPERTIES" | tr -d '\r')"
  listed_code="$(sed -n 's/^procraft\.versionCode=//p' "$PROPERTIES" | tr -d '\r')"
  base="$version"
  build_code "$base"
  [[ "$listed_code" == "$build" ]] ||
    fail "local procraft.versionCode=$listed_code disagrees with $version (expected $build)"
  title="v$version"
fi
{
  printf 'version=%s\n' "$version"
  printf 'build=%s\n' "$build"
  printf 'title=%s\n' "$title"
  printf 'prerelease=%s\n' "$prerelease"
  printf 'base=%s\n' "$base"
  printf 'nightly=%s\n' "$nightly"
} >>"$OUT"
