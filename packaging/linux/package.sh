#!/usr/bin/env bash
# Packages the desktop app for Linux into $DIST (default dist/), <arch> being this machine's:
#
#   menrva-<version>-linux-<arch>.AppImage   any distro with glibc as new as the build host's
#   menrva-<version>-linux-<arch>.AppImage.zsync  eligible public tagged latest-channel releases only
#   menrva-<version>-linux-<arch>.deb        Debian, Ubuntu, Mint, Pop!_OS, ...
#   menrva-<version>-linux-<arch>.tar.gz     the plain tree (bin/, lib/, share/)
#
# Usage: packaging/linux/package.sh [--skip-build] [--formats "appimage deb tar"]
#
# VERSION is the release's (default: procraft.version in android/gradle.properties). Needs cargo,
# WebKitGTK's headers for the web view library (libwebkit2gtk-4.1-dev; the app loads it only where
# WebKitGTK is installed), nfpm and dpkg-deb for the .deb and appimagetool for the
# AppImage (downloaded into the target folder if missing). AppImage metadata is checked with
# Python 3; eligible public release builds also need zsyncmake (Ubuntu's zsync package).
# Build on an old distro (CI: Ubuntu 22.04) so the binary
# runs on newer ones. Modelled on SolidCraft's packaging (tangency-labs/solidcraft).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
HERE="$ROOT/packaging/linux"
SKIP_BUILD=0
FORMATS="appimage deb tar"
formats_seen=0
while [ $# -gt 0 ]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --formats)
      (( formats_seen == 0 )) || { echo "duplicate --formats option" >&2; exit 2; }
      (( $# >= 2 )) || { echo "missing --formats list" >&2; exit 2; }
      formats_seen=1
      FORMATS="$2"
      shift 2 ;;
    -h | --help) sed -n '2,13p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
# Validate the entire selection before any build, mkdir, cleanup or download.
# read -a splits only this explicit list; no pathname glob expansion.
read -r -a requested_formats <<< "$FORMATS"
(( ${#requested_formats[@]} > 0 )) || { echo "no package formats selected" >&2; exit 2; }
validated_formats=""
for format in "${requested_formats[@]}"; do
  case "$format" in appimage|deb|tar) ;; *) echo "unsupported package format: $format" >&2; exit 2 ;; esac
  case " $validated_formats " in *" $format "*) echo "duplicate package format: $format" >&2; exit 2 ;; esac
  validated_formats="${validated_formats:+$validated_formats }$format"
done
[[ "$FORMATS" != *$'\n'* && "$FORMATS" != *$'\r'* ]] || { echo "multiline format list" >&2; exit 2; }
FORMATS="$validated_formats"
VERSION="${VERSION:-$(sed -n 's/^procraft\.version=//p' "$ROOT/android/gradle.properties" | tr -d '\r')}"
[ -n "$VERSION" ] || { echo "no application version" >&2; exit 2; }
export PROCRAFT_APP_VERSION="$VERSION"
DIST="$(mkdir -p "${DIST:-$ROOT/dist}" && cd "${DIST:-$ROOT/dist}" && pwd)"
# Cargo and the packager must resolve the same target directory, even when the
# caller uses a relative path or invokes this script outside the checkout.
TARGET_DIR="$(cd "$ROOT" && mkdir -p "${CARGO_TARGET_DIR:-$ROOT/target}" && cd "${CARGO_TARGET_DIR:-$ROOT/target}" && pwd)"
export CARGO_TARGET_DIR="$TARGET_DIR"
ARCH="$(uname -m)"
case "$ARCH" in
  x86_64) DEB_ARCH=amd64 ;;
  aarch64 | arm64) ARCH=aarch64; DEB_ARCH=arm64 ;;
  *) echo "unsupported architecture $ARCH" >&2; exit 2 ;;
esac
BASENAME="menrva-$VERSION-linux-$ARCH"
has() { case " $FORMATS " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
if has appimage; then
  # Exact release identity is already resolved once by the workflow;
  # the helper independently verifies the public tag and real repository.
  UPDATE_INFO="$(python3 "$HERE/appimage-update.py" locator "$VERSION" "$ARCH")"
  python3 "$HERE/appimage-update.py" fresh "$VERSION" "$ARCH" "$DIST"
  if [[ -n "$UPDATE_INFO" ]]; then
    command -v zsyncmake >/dev/null || { echo "error: eligible AppImage release needs zsyncmake (zsync package)" >&2; exit 1; }
  fi
fi
echo "==> Menrva $VERSION for Linux $ARCH ($FORMATS)"

# Explicit --skip-build retains the prebuilt host release layout. A fresh
# build instead admits only the artifacts reported by that invocation; a
# configured target can place outputs in a triple-specific directory.
DESKTOP_OUTPUT="$TARGET_DIR/release/menrva"
WEBVIEW_OUTPUT="$TARGET_DIR/release/libprocraft_web_view.so"
if [ "$SKIP_BUILD" = 0 ]; then
  pkg-config --exists webkit2gtk-4.1 || { echo "error: WebKitGTK's headers missing (libwebkit2gtk-4.1-dev)" >&2; exit 1; }
  start=$SECONDS
  artifact_paths="$(
    cd "$ROOT" && cargo build --release --locked -p menrva-desktop -p menrva-web-view \
      --message-format=json,json-render-diagnostics |
      python3 -B "$HERE/cargo-artifacts.py" --root "$ROOT" --target-dir "$TARGET_DIR" --arch "$ARCH"
  )"
  mapfile -t built_outputs <<< "$artifact_paths"
  (( ${#built_outputs[@]} == 2 )) || { echo "error: incomplete Cargo artifact pair" >&2; exit 1; }
  DESKTOP_OUTPUT="${built_outputs[0]}"
  WEBVIEW_OUTPUT="${built_outputs[1]}"
  echo "==> Linux Cargo build: $((SECONDS-start))s"
fi

# ---- the tree every format holds -----------------------------------------------------------------
WORK="$TARGET_DIR/linux-package"
STAGE="$WORK/root"
rm -rf "$WORK"
# Stripping is optional, but must never damage the admitted staged binary
# if the tool partially writes and then reports failure. Use a private
# candidate on the same filesystem, retaining the original on refusal.
strip_candidate() {
  local original="$1" role="$2" candidate
  shift 2
  candidate="$(mktemp "$WORK/.strip.XXXXXXXX")"
  if cp -p -- "$original" "$candidate" &&
     strip "$@" "$candidate" && test -f "$candidate" && test ! -L "$candidate" &&
     test -s "$candidate" && chmod --reference="$original" "$candidate" &&
     python3 -B "$HERE/cargo-artifacts.py" --validate-elf "$candidate" --arch "$ARCH" --role "$role"; then
    mv -f -- "$candidate" "$original"
  else
    printf 'Optional strip failed; retaining original staged bytes: %s\n' "$original" >&2
    rm -f -- "$candidate"
  fi
}
install -Dm755 "$DESKTOP_OUTPUT" "$STAGE/usr/bin/menrva"
strip_candidate "$STAGE/usr/bin/menrva" app
# A tiny owned compatibility launcher, not a second application binary.
install -Dm755 "$HERE/procraft-launch" "$STAGE/usr/bin/procraft"
# a plugin's web panel, loaded from ../lib/procraft/ beside the app where WebKitGTK is installed
install -Dm644 "$WEBVIEW_OUTPUT" "$STAGE/usr/lib/procraft/libprocraft_web_view.so"
strip_candidate "$STAGE/usr/lib/procraft/libprocraft_web_view.so" webview --strip-unneeded
install -Dm644 "$HERE/procraft.desktop" "$STAGE/usr/share/applications/procraft.desktop"
install -Dm644 "$HERE/procraft.xml" "$STAGE/usr/share/mime/packages/procraft.xml"
python3 "$HERE/appstream.py" "$STAGE"
mkdir -p "$STAGE/usr/share/icons"
cp -R "$ROOT/assets/app-icon/hicolor" "$STAGE/usr/share/icons/"
# The new icon ID is primary; old desktop caches still resolve the same icon.
for icon in "$STAGE"/usr/share/icons/hicolor/*/apps/menrva.png; do
  [ -f "$icon" ] || { echo "error: missing Menrva app icon" >&2; exit 1; }
  cp "$icon" "$(dirname "$icon")/procraft.png"
done
for f in LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md; do
  install -Dm644 "$ROOT/$f" "$STAGE/usr/share/doc/procraft/$f"
done
# Ship the optional theme-specific app files as documentation assets rather than
# claiming ownership of files in the system's third-party Papirus themes.
mkdir -p "$STAGE/usr/share/doc/procraft/papirus"
cp -R "$ROOT/assets/app-icon/papirus/." "$STAGE/usr/share/doc/procraft/papirus/"
# Every newly produced format must obey the release consumer's complete
# icon and documentation inventory. A wildcard alone can miss a size.
for edge in 16 24 32 48 64 128 256 512; do
  icon_dir="$STAGE/usr/share/icons/hicolor/${edge}x${edge}/apps"
  for name in menrva.png procraft.png; do
    test -s "$icon_dir/$name" && test ! -L "$icon_dir/$name" || { echo "missing required icon: $edge/$name" >&2; exit 1; }
  done
  cmp -- "$icon_dir/menrva.png" "$icon_dir/procraft.png"
done
test -s "$STAGE/usr/share/doc/procraft/papirus/README.md" && test ! -L "$STAGE/usr/share/doc/procraft/papirus/README.md" || { echo "missing required Papirus documentation" >&2; exit 1; }
# The privately staged public data belongs to the package, not to the build
# user's umask. Apply ordinary read/traverse permissions to all formats.
# Binaries and the native library already have explicit install modes.
find "$STAGE" -type d -exec chmod 0755 {} +
find "$STAGE/usr/share" -type f -exec chmod 0644 {} +

# Execute the exact staged binary, not an unstripped Cargo sibling.
# Both the desktop and its linked core must report this tag. No GUI or
# user configuration is opened by this command.
"$STAGE/usr/bin/menrva" --verify-release "$VERSION"
"$STAGE/usr/bin/procraft" --verify-release "$VERSION"  # exact same sibling via compatibility launcher
if "$STAGE/usr/bin/menrva" --verify-release "$VERSION-mismatch"; then
  echo "error: release identity check accepted wrong version" >&2; exit 1
else
  status=$?; [ "$status" = 78 ] || { echo "error: release mismatch crashed or exited $status" >&2; exit 1; }
fi
if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate "$STAGE/usr/share/applications/procraft.desktop"
fi

# ---- .tar.gz -------------------------------------------------------------------------------------
if has tar; then
  mkdir -p "$WORK/tar"
  # Both paths are under WORK: rename the staged tree instead of copying
  # the executable a second time. The archive has exactly its former root.
  mv "$STAGE/usr" "$WORK/tar/$BASENAME"
  start=$SECONDS
  epoch="${SOURCE_DATE_EPOCH:-$(git -C "$ROOT" log -1 --format=%ct)}"
  if ! python3 "$HERE/tar-payload.py" "$WORK/tar/$BASENAME" "$DIST/$BASENAME.tar.gz" "$epoch"; then
    mv "$WORK/tar/$BASENAME" "$STAGE/usr"
    exit 1
  fi
  mv "$WORK/tar/$BASENAME" "$STAGE/usr"
  echo "wrote $DIST/$BASENAME.tar.gz (tar: $((SECONDS-start))s)"
fi

# ---- .deb ----------------------------------------------------------------------------------------
if has deb; then
  command -v nfpm >/dev/null || { echo "error: nfpm not found (https://nfpm.goreleaser.com/install/)" >&2; exit 1; }
  command -v dpkg-deb >/dev/null || { echo "error: Debian package verification needs dpkg-deb" >&2; exit 1; }
  export VERSION NFPM_ARCH="$DEB_ARCH"
  # Source paths are literal YAML scalars, not shell substitutions or globs.
  python3 "$HERE/nfpm-config.py" "$HERE/nfpm.yaml" "$STAGE" "$WORK/nfpm.yaml"
  python3 -B "$HERE/deb-package.py" --root "$ROOT" --stage "$STAGE" --config "$WORK/nfpm.yaml" \
    --output "$DIST/$BASENAME.deb" --version "$VERSION" --arch "$ARCH"
fi

# ---- AppImage ------------------------------------------------------------------------------------
if has appimage; then
  APPDIR="$WORK/Menrva.AppDir"
  # AppImage is last: all formats needing the shared tree are complete.
  # Transfer its ownership, rather than retaining a second large copy.
  mv "$STAGE" "$APPDIR"
  # Every binary distribution includes its existing notices and licenses.
  for f in LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md; do
    test -s "$APPDIR/usr/share/doc/procraft/$f"
  done
  install -Dm755 "$HERE/AppRun" "$APPDIR/AppRun"
  install -m0644 "$HERE/procraft.desktop" "$APPDIR/procraft.desktop"
  # Only the AppImage entry gets these keys; deb and tar remain unchanged.
  python3 "$HERE/appimage-update.py" desktop "$VERSION" "$ARCH" >>"$APPDIR/procraft.desktop"
  desktop-file-validate "$APPDIR/procraft.desktop"
  install -m0644 "$ROOT/assets/app-icon/hicolor/256x256/apps/menrva.png" "$APPDIR/menrva.png"
  ln -s menrva.png "$APPDIR/.DirIcon"
  TOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
  if [ -z "$TOOL" ]; then
    TOOL="$TARGET_DIR/appimagetool-$ARCH.AppImage"
    if [ ! -x "$TOOL" ]; then
      curl -fsSL -o "$TOOL" "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-$ARCH.AppImage"
      chmod +x "$TOOL"
    fi
  fi
  # Resolve the existing tool before changing directories (relative caller
  # overrides continue to work). appimagetool runs zsyncmake in its cwd,
  # and the relative URL in the companion must be this exact basename.
  TOOL="$(realpath -e -- "$(command -v -- "$TOOL")")"
  [[ -x "$TOOL" ]] || { echo "error: appimagetool is not executable" >&2; exit 1; }
  python3 "$HERE/appimage-update.py" fresh "$VERSION" "$ARCH" "$DIST"
  (cd "$APPDIR" && sha256sum AppRun usr/bin/menrva usr/bin/procraft procraft.desktop menrva.png usr/lib/procraft/libprocraft_web_view.so) >"$WORK/appimage-payload.sha256"
  args=(--no-appstream)
  if [[ -n "$UPDATE_INFO" ]]; then args+=(-u "$UPDATE_INFO"); fi
  # Extracted and run, so it needs no FUSE (containers, CI).
  (cd "$DIST" && VERSION="$VERSION" ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 "$TOOL" "${args[@]}" "$APPDIR" "$BASENAME.AppImage")
  # The supported appimagetool generates its companion after the final image
  # bytes. If an override omitted it, use the same real zsyncmake explicitly.
  # A malformed or stale pre-existing companion never triggers replacement.
  if [[ -n "$UPDATE_INFO" && ! -e "$DIST/$BASENAME.AppImage.zsync" && ! -L "$DIST/$BASENAME.AppImage.zsync" ]]; then
    (cd "$DIST" && zsyncmake -u "$BASENAME.AppImage" "$BASENAME.AppImage")
  fi
  python3 "$HERE/appimage-update.py" verify "$VERSION" "$ARCH" "$DIST"
  bash "$HERE/verify-appimage-payload.sh" "$DIST/$BASENAME.AppImage" "$WORK/appimage-payload.sha256" "$VERSION" "$WORK"
  echo "wrote $DIST/$BASENAME.AppImage"
  if [[ -n "$UPDATE_INFO" ]]; then echo "wrote $DIST/$BASENAME.AppImage.zsync"; fi
fi

echo "==> done"
ls -l "$DIST"
