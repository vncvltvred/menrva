#!/usr/bin/env bash
# Checks packaging/release-name.sh (the names it gives a release, a nightly and a test build, and
# the tags it refuses) and packaging/nightly-notes.sh (a nightly's notes, in a throwaway
# repository).
# Run it from anywhere in a checkout: bash packaging/release-test.sh
set -uo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
v="$(sed -n 's/^procraft\.version=//p' "$HERE/../android/gradle.properties" | tr -d '\r' | head -n 1)"
out="$(mktemp)"
repo="$(mktemp -d)"
trap 'rm -rf "$out" "$repo"' EXIT
failed=0

# names <ref type> <ref name> [event]: runs canonical resolver.
names() {
  : >"$out"
  GITHUB_REF_TYPE="$1" GITHUB_REF_NAME="$2" GITHUB_EVENT_NAME="${3:-push}" "$BASH" "$HERE/release-name.sh" "$out" >/dev/null 2>&1
}
expect() {
  local what="$1"
  shift
  diff <(printf '%s\n' "$@") "$out" >/dev/null || { echo "FAIL $what: $(tr '\n' ' ' <"$out")"; failed=1; }
}
good() {
  local what="$1" type="$2" name="$3" version="$4" build="$5" base="$6" is_nightly="$7" title="$8" event="${9:-push}"
  if names "$type" "$name" "$event"; then
    expect "$what" "version=$version" "build=$build" "title=$title" "prerelease=$is_nightly" "base=$base" "nightly=$is_nightly"
  else echo "FAIL $what: refused"; failed=1; fi
}
bad() {
  local tag="$1"
  if names tag "$tag"; then
    echo "FAIL tag '$tag': taken ($(tr '\n' ' ' <"$out"))"
    failed=1
  elif [ -s "$out" ]; then
    echo "FAIL tag '$tag': refused but wrote names"
    failed=1
  fi
}
listed_build="$(sed -n 's/^procraft\.versionCode=//p' "$HERE/../android/gradle.properties" | tr -d '\r')"
good "tracked release v$v" tag "v$v" "$v" "$listed_build" "$v" false "v$v"
good "manual branch" branch main "$v" "$listed_build" "$v" false "v$v" workflow_dispatch
good "manual tag selection still dry run" tag v2.3.4 "$v" "$listed_build" "$v" false "v$v" workflow_dispatch
# Actual newly tagged version differs from checked-in development fallback.
# Codes agree with Android versionCodeOf, before the final ABI digit.
good "automatic v0.0.10-beta" tag v0.0.10-beta 0.0.10-beta 1001 0.0.10-beta false v0.0.10-beta
good "automatic v0.0.10-beta.2" tag v0.0.10-beta.2 0.0.10-beta.2 1002 0.0.10-beta.2 false v0.0.10-beta.2
good "automatic stable v0.0.10" tag v0.0.10 0.0.10 1099 0.0.10 false v0.0.10
good "automatic high major" tag v2.3.4 2.3.4 2030499 2.3.4 false v2.3.4
good "max admissible build" tag v209.99.99 209.99.99 209999999 209.99.99 false v209.99.99
good "highest prerelease ordinal" tag v1.2.3-rc.98 1.2.3-rc.98 1020398 1.2.3-rc.98 false v1.2.3-rc.98
for t in v0.0.10-beta-nightly.20261205.1 v0.0.10-beta-nightly.20261231.3 v0.0.10-beta-nightly.20270101.12 \
  v0.0.10-beta-nightly.20280229.1; do
  good "nightly of fresh version $t" tag "$t" "${t#v}" 1001 0.0.10-beta true "Menrva $t (nightly)"
done
good "stable nightly retains stable code" tag v2.3.4-nightly.20261205.1 2.3.4-nightly.20261205.1 2030499 2.3.4 true "Menrva v2.3.4-nightly.20261205.1 (nightly)"
# Invalid SemVer, downstream code limits, unsupported metadata, malformed nightly,
# overflow and newline injection. No output may be emitted upon refusal.
for t in 0.0.10-beta v00.1.0 v1.01.0 v1.0.01 v1.2 v1.2.3.4 vv1.2.3 v1.2.3- v1.2.3-beta.0 \
  v1.2.3-beta.01 v1.2.3-beta.99 v1.2.3-01 v1.2.3+build v1.2.3-alpha.beta v1.2.3-1.2.3 \
  v1.100.0 v1.0.100 v210.0.0 v999999999999999999999999.0.0 v1.2.3-beta.999999999999999 \
  v1.2.3-nightly v1.2.3-beta-nightly v1.2.3-nightly. v1.2.3-nightly.20261205 v1.2.3-nightly.20261205.0 \
  v1.2.3-nightly.20261205.01 v1.2.3-nightly.20261205.1.2 v1.2.3-nightly.20261301.1 \
  v1.2.3-nightly.20260431.1 v1.2.3-nightly.20270229.1 v1.2.3-nightly.21000229.1 \
  v1.2.3-nightly.00001201.1 v1.2.3-Nightly.20261205.1 v1.2.3-nightly.20261205.x \
  v1.2.3-nightly.20261205.1-nightly.20261205.1 $'v1.2.3\nbuild=99' "" ; do
  bad "$t"
done

# nightly-notes.sh, in a repository of its own: a release, a merged branch, two nightlies
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GITHUB_REPOSITORY=owner/repo
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
unset GITHUB_SERVER_URL
U=https://github.com/owner/repo
git -C "$repo" init -q -b main
# each commit a second after the one before
n=0
d() {
  n=$((n + 1))
  export GIT_AUTHOR_DATE="@$((1765000000 + n)) +0000" GIT_COMMITTER_DATE="@$((1765000000 + n)) +0000"
}
c() { d && git -C "$repo" commit -q --allow-empty -m "$1"; }
c "feat: the first"
git -C "$repo" tag v1.0.0
c "fix: one (#3)"
git -C "$repo" switch -q -c side
c "fix: on a branch"
git -C "$repo" switch -q main
d && git -C "$repo" merge -q --no-ff -m "merge: the branch" side
git -C "$repo" tag v1.0.0-nightly.20261205.1
c "perf: two"
git -C "$repo" tag -a -m two v1.0.0-nightly.20261206.1
c "fix: three"
git -C "$repo" tag v1.0.1
c "fix: four"
git -C "$repo" tag v1.0.1-nightly.20261207.1
notes() { (cd "$repo" && "$BASH" "$HERE/nightly-notes.sh" "$@") >"$out" || { echo "FAIL notes $*: exit $?"; failed=1; }; }
# about <commit>: the lines every nightly's notes open with, what a nightly is and its commit
about() {
  local full
  full="$(git -C "$repo" rev-parse "$1^{commit}")"
  printf '%s\n' "These are in-development builds between releases, to test fixes and features that might be implemented for major releases; feedback is welcome. Source: [${full:0:7}]($U/commit/$full)" "" "Nightly builds are (not stable)."
}
# expect_notes <what> <the previous tag> <this tag> [<the commit, else this tag>]: the opening
# lines, then the line linking the two tags
expect_notes() {
  local want
  want="$(about "${4:-$3}")"$'\n\n'"A full list of changes from the previous release ($2) is available through the [Git commit log between the releases]($U/compare/$2...$3)."
  diff <(printf '%s\n' "$want") "$out" >/dev/null || { echo "FAIL notes $1:"; diff <(printf '%s\n' "$want") "$out"; failed=1; }
}
notes v1.0.0-nightly.20261205.1
expect_notes "after a release" v1.0.0 v1.0.0-nightly.20261205.1
notes v1.0.0-nightly.20261206.1
expect_notes "after a nightly" v1.0.0-nightly.20261205.1 v1.0.0-nightly.20261206.1
notes v1.0.0-nightly.20261206.2 main~3
expect_notes "on the same commit as the one before" v1.0.0-nightly.20261205.1 v1.0.0-nightly.20261206.2 main~3
notes v1.0.1-nightly.20261207.1
expect_notes "after a release that followed nightlies" v1.0.1 v1.0.1-nightly.20261207.1
notes v1.0.1-nightly.20261207.2 main
expect_notes "not yet tagged, after a nightly" v1.0.1-nightly.20261207.1 v1.0.1-nightly.20261207.2 main
notes v1.0.0
diff <(about v1.0.0) "$out" >/dev/null || { echo "FAIL notes with no release before: $(cat "$out")"; failed=1; }
GITHUB_SERVER_URL=https://example.com notes v1.0.0-nightly.20261205.1
grep -qF "(https://example.com/owner/repo/compare/v1.0.0...v1.0.0-nightly.20261205.1)." "$out" ||
  { echo "FAIL notes on another server: $(cat "$out")"; failed=1; }

# Simulate a history error without corrupting the real throwaway Git repository.
# The old blanket error suppression emitted first-release notes in this case.
real_git="$(command -v git)"
mkdir -p "$repo/mock-bin"
cat >"$repo/mock-bin/git" <<'MOCK'
#!/bin/bash
if [[ "$1" == describe ]]; then echo 'synthetic history read failure' >&2; exit 128; fi
exec "$REAL_GIT" "$@"
MOCK
chmod +x "$repo/mock-bin/git"
(
  cd "$repo" && PATH="$repo/mock-bin:$PATH" REAL_GIT="$real_git" "$BASH" "$HERE/nightly-notes.sh" v1.0.1-nightly.20261207.1
) >"$out" 2>"$repo/history-error"
status=$?
if [[ "$status" != 128 || -s "$out" ]] || ! grep -Fxq 'synthetic history read failure' "$repo/history-error"; then
  echo 'FAIL nightly history error did not refuse notes'; failed=1
fi

if ! python3 -B "$HERE/distro-tag-test.py"; then failed=1; fi
if [ "$failed" = 0 ]; then echo "release-name.sh: canonical tag versions/codes and dry-run defaults right, every bad tag refused; nightly-notes.sh: notes right"; fi
exit "$failed"
