#!/usr/bin/env bash
# Sourced by both iOS package/sign scripts after setting ROOT. The full core
# keeps its single version/build identity across iPad and iPhone archives.
select_edition() {
  EDITION=ipad
  case "$#" in
    0) ;;
    2) [ "$1" = --edition ] || { echo 'usage: --edition ipad|mini' >&2; return 2; }; EDITION="$2" ;;
    *) echo 'usage: --edition ipad|mini' >&2; return 2 ;;
  esac
  PROPERTIES="$ROOT/android/gradle.properties"
  FULL_VERSION="${VERSION-$(sed -n 's/^procraft\.version=//p' "$PROPERTIES" | tr -d '\r')}"
  FULL_BUILD="${BUILD-$(sed -n 's/^procraft\.versionCode=//p' "$PROPERTIES" | tr -d '\r')}"
  [[ "$FULL_VERSION" =~ ^[0-9A-Za-z][0-9A-Za-z.-]{0,127}$ && "$FULL_BUILD" =~ ^[0-9]{1,9}$ ]] || { echo 'missing/unsafe full version or build' >&2; return 2; }
  # A local override can pair a new version with the tracked build code.
  # Check the same pair that the release workflow resolves before building either edition.
  local full_identity
  full_identity="$(GITHUB_EVENT_NAME=push GITHUB_REF_TYPE=tag GITHUB_REF_NAME="v$FULL_VERSION" \
    bash "$ROOT/packaging/release-name.sh" /dev/stdout)" || return
  if [ "$(sed -n 's/^version=//p' <<<"$full_identity")" != "$FULL_VERSION" ] ||
     [ "$(sed -n 's/^build=//p' <<<"$full_identity")" != "$FULL_BUILD" ]; then
    echo 'Full version/build disagrees with the canonical release resolver' >&2
    return 2
  fi
  case "$EDITION" in
    ipad)
      PRODUCT=Menrva; VERSION="$FULL_VERSION"; BUILD="$FULL_BUILD"; ASSET="menrva-$VERSION-ipados" ;;
    mini)
      PRODUCT=MenrvaMini
      local resolved computed_version computed_build
      resolved="$(bash "$ROOT/packaging/mini-release-name.sh" "$FULL_VERSION")" || return
      computed_version="$(sed -n 's/^mini_version=//p' <<<"$resolved")"
      computed_build="$(sed -n 's/^mini_build=//p' <<<"$resolved")"
      [[ "$computed_version" =~ ^[0-9A-Za-z][0-9A-Za-z.-]{0,127}$ && "$computed_build" =~ ^[0-9]{1,9}$ ]] &&
        [ "$resolved" = "$(printf 'mini_version=%s\nmini_build=%s' "$computed_version" "$computed_build")" ] || {
        echo 'invalid canonical Mini release resolution' >&2; return 2;
      }
      [ "${MINI_VERSION-$computed_version}" = "$computed_version" ] && [ "${MINI_BUILD-$computed_build}" = "$computed_build" ] || {
        echo 'Mini version/build disagrees with the canonical release resolver' >&2; return 2;
      }
      VERSION="$computed_version"; BUILD="$computed_build"; ASSET="menrva-mini-$VERSION-iphoneos"
      # The phone target does not embed or sign the iPad widget.
      export PROCRAFT_WIDGET=NO ;;
    *) echo 'unknown iOS edition; use ipad or mini' >&2; return 2 ;;
  esac
  export PROCRAFT_APP_VERSION="$FULL_VERSION"
}

# Same-filesystem atomic replacement of a verified staged IPA. Never move
# into a pre-existing directory or follow a destination symlink.
publish_ipa() {
  python3 - "$1" "$2" <<'PY_PUBLISH'
import os, stat, sys
source,dest=sys.argv[1:]
if os.path.lexists(dest) and not stat.S_ISREG(os.lstat(dest).st_mode):
    raise SystemExit('refusing nonregular IPA destination')
os.replace(source,dest)
PY_PUBLISH
}
