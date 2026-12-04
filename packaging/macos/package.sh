#!/usr/bin/env bash
# Build, sign and, when it can, notarize BIMCraft for macOS:
#
#   $DIST/bimcraft-<version>-macos-<arch>.dmg      BIMCraft.app, to drag to Applications
#   $DIST/bimcraft-cli-<version>-macos-<arch>.zip  bimcraft-cli, the readme and the licences
#
# Usage: packaging/macos/package.sh [--arch universal|aarch64|x86_64] [--skip-build]
#
# Needs the toolchain crates/ui-rune/rust-toolchain.toml pins, with both Apple targets added to it: the app is built there (build_window in
# env.sh), and bimcraft-cli, the root workspace's, with the default one.
#
# Signing (env):
#   MACOS_SIGN_IDENTITY  the codesign identity (a name or a SHA-1). Default "-", ad hoc: it runs on
#                        the Mac that built it, and Gatekeeper turns it down elsewhere. In CI,
#                        import-cert.sh sets it.
#   MACOS_KEYCHAIN       the keychain holding it (optional)
# Notarization (env; all three, and a real identity): APPLE_ID, APPLE_PASSWORD (an app-specific
# password), APPLE_TEAM_ID.
set -euo pipefail
# shellcheck source=../env.sh
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"
HERE="$ROOT/packaging/macos"

ARCH=universal
SKIP_BUILD=0
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) ARCH="$2"; shift 2 ;;
    --skip-build) SKIP_BUILD=1; shift ;;
    -h | --help) sed -n '2,18p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  universal) TARGETS=(aarch64-apple-darwin x86_64-apple-darwin) ;;
  aarch64) TARGETS=(aarch64-apple-darwin) ;;
  x86_64) TARGETS=(x86_64-apple-darwin) ;;
  *) echo "unknown --arch $ARCH" >&2; exit 2 ;;
esac

# bimcraft-cli still runs on macOS 11, Big Sur, the first on Apple silicon. The app asks for macOS 13, Ventura, which is what Rune's own
# bundles ask for (its Metal shaders are compiled for MSL 3.0): that is its LSMinimumSystemVersion in Info.plist.in.
export MACOSX_DEPLOYMENT_TARGET=11.0
APP_DEPLOYMENT_TARGET=13.0
IDENTITY="${MACOS_SIGN_IDENTITY:--}"
SHORT_VERSION="${VERSION%%-*}"
WORK="$CARGO_TARGET_DIR/macos-package"
APP="$WORK/BIMCraft.app"
DMG="$DIST/bimcraft-$VERSION-macos-$ARCH.dmg"
CLI_ZIP="$DIST/bimcraft-cli-$VERSION-macos-$ARCH.zip"

NOTARIZE=0
if [ "$IDENTITY" = "-" ]; then
  warn "macOS: signed ad hoc (no MACOS_SIGN_IDENTITY), so not notarized"
elif [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_PASSWORD:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ]; then
  NOTARIZE=1
else
  warn "macOS: APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID aren't all set, so signed but not notarized"
fi

echo "==> BIMCraft $VERSION for macOS ($ARCH), identity: $IDENTITY, notarize: $NOTARIZE"

# ---- build -------------------------------------------------------------------------------------
if [ "$SKIP_BUILD" = 0 ]; then
  args=()
  for t in "${TARGETS[@]}"; do args+=(--target "$t"); done
  (cd "$ROOT" && cargo build --release --locked -p bimcraft-cli "${args[@]}")
  MACOSX_DEPLOYMENT_TARGET="$APP_DEPLOYMENT_TARGET" build_window "${args[@]}"
fi

rm -rf "$WORK"
mkdir -p "$WORK/bin"
# bimcraft is the window's (crates/ui-rune, a workspace and a target directory of its own); bimcraft-cli is the root workspace's.
for bin in bimcraft bimcraft-cli; do
  target_dir="$CARGO_TARGET_DIR"
  [ "$bin" != bimcraft ] || target_dir="$RUNE_TARGET_DIR"
  inputs=()
  for t in "${TARGETS[@]}"; do inputs+=("$target_dir/$t/release/$bin"); done
  lipo -create -output "$WORK/bin/$bin" "${inputs[@]}"
  lipo -info "$WORK/bin/$bin"
done

# ---- signing -----------------------------------------------------------------------------------
sign() {
  # A real identity gets a secure timestamp; an ad hoc signature can't have one.
  local ts=(--timestamp)
  [ "$IDENTITY" = "-" ] && ts=(--timestamp=none)
  local kc=()
  [ -n "${MACOS_KEYCHAIN:-}" ] && kc=(--keychain "$MACOS_KEYCHAIN")
  codesign --force --sign "$IDENTITY" ${kc[@]+"${kc[@]}"} "${ts[@]}" "$@"
}

notarize() {
  local file="$1" out id status
  echo "==> notarizing $(basename "$file") (this can take a few minutes)"
  out="$(xcrun notarytool submit "$file" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" \
    --team-id "$APPLE_TEAM_ID" --wait --timeout 1h --output-format json)" || true
  echo "$out"
  id="$(printf '%s' "$out" | plutil -extract id raw -o - - 2>/dev/null || true)"
  status="$(printf '%s' "$out" | plutil -extract status raw -o - - 2>/dev/null || true)"
  if [ "$status" != "Accepted" ]; then
    if [ -n "$id" ]; then
      xcrun notarytool log "$id" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" || true
    fi
    echo "error: notarizing $(basename "$file") failed (status: ${status:-unknown})" >&2
    exit 1
  fi
}

# ---- BIMCraft.app ------------------------------------------------------------------------------
echo "==> assembling $APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
# The executable and the icon carry the name Finder shows (CFBundleExecutable, CFBundleIconFile).
cp "$WORK/bin/bimcraft" "$APP/Contents/MacOS/BIMCraft"
cp "$ROOT/assets/app-icon/bimcraft.icns" "$APP/Contents/Resources/BIMCraft.icns"
# The licences, the notice and the fonts' OFL, sealed with the bundle's signature (it is signed below).
copy_docs "$APP/Contents/Resources"
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/$SHORT_VERSION/g" -e "s/@BUILD_SHA@/$BUILD_SHA/g" \
  "$HERE/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"

# Inside out: the executable, then the bundle (no --deep on the bundle's own signature).
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP/Contents/MacOS/BIMCraft"
sign --options runtime --entitlements "$HERE/entitlements.plist" "$APP"
codesign --verify --strict --deep --verbose=2 "$APP"

if [ "$NOTARIZE" = 1 ]; then
  ditto -c -k --keepParent "$APP" "$WORK/BIMCraft-notarize.zip"
  notarize "$WORK/BIMCraft-notarize.zip"
  xcrun stapler staple "$APP"
  xcrun stapler validate "$APP"
  spctl --assess --type execute -vvv "$APP"
fi

# ---- the DMG -----------------------------------------------------------------------------------
echo "==> building $DMG"
STAGE="$WORK/dmg"
MNT="$WORK/mnt"
# hdiutil fails on CI runners now and then ("Resource busy"): try again.
retry() { local n; for n in 1 2 3 4 5; do "$@" && return 0; sleep $((n * 3)); done; return 1; }
mount_dmg() { mkdir -p "$MNT"; retry hdiutil attach "$@" -nobrowse -noautoopen -mountpoint "$MNT"; }
unmount_dmg() { retry hdiutil detach "$MNT" || hdiutil detach -force "$MNT"; }

mkdir -p "$STAGE"
ditto "$APP" "$STAGE/BIMCraft.app"
xattr -cr "$STAGE" # before the link: xattr follows it into /Applications
ln -s /Applications "$STAGE/Applications"
rm -f "$DMG"
# Not `makehybrid -hfs`: it writes Finder info into the image's catalog, which turns into a
# com.apple.FinderInfo attribute on a file once the app is copied out, and `codesign --strict`
# refuses the app for it (issue 15). A plain copy into a volume carries only what the staging tree has.
# The image doesn't open its window when mounted: `bless --openfolder` is refused on Apple Silicon.
retry hdiutil create -srcfolder "$STAGE" -volname BIMCraft -fs HFS+ -format UDZO -imagekey zlib-level=9 -ov "$DMG"
# Only a real identity signs the image. An ad hoc signature on it makes Gatekeeper refuse to mount a
# downloaded copy ("Move to Trash"); unsigned, it mounts, and the app inside is still checked below.
if [ "$IDENTITY" != "-" ]; then
  sign "$DMG"
  codesign --verify --strict --verbose=2 "$DMG"
fi

# What a user gets is the app copied out of the finished image, as Finder and the updater
# (crates/update/src/macos.rs) copy it: that copy has to verify, not only the staging tree.
rm -rf "$WORK/from-dmg.app"
mount_dmg "$DMG" -readonly -noverify
ditto "$MNT/BIMCraft.app" "$WORK/from-dmg.app" || true
unmount_dmg
codesign --verify --strict --deep --verbose=2 "$WORK/from-dmg.app"
# The check the updater makes of the copy it takes from the image (crates/update/src/macos.rs): the program in it runs and says its
# version. The Intel half of a universal build runs under Rosetta where the runner has it.
expect_version_line "$WORK/from-dmg.app/Contents/MacOS/BIMCraft"
if [ "$ARCH" = universal ] || [ "$ARCH" = x86_64 ]; then
  if [ "$(uname -m)" = x86_64 ]; then
    : # this Mac is Intel: the line above ran that half
  elif arch -x86_64 /usr/bin/true 2>/dev/null; then
    expect_version_line arch -x86_64 "$WORK/from-dmg.app/Contents/MacOS/BIMCraft"
  else
    warn "no Rosetta here, so the Intel half of the app was not run"
  fi
fi
if [ "$NOTARIZE" = 1 ]; then
  notarize "$DMG"
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$DMG"
  spctl --assess --type open --context context:primary-signature -vvv "$DMG"
fi

# ---- the CLI -----------------------------------------------------------------------------------
echo "==> building $CLI_ZIP"
CLI_DIR="$WORK/bimcraft-cli-$VERSION-macos-$ARCH"
mkdir -p "$CLI_DIR"
cp "$WORK/bin/bimcraft-cli" "$CLI_DIR/"
copy_docs "$CLI_DIR"
sign --options runtime "$CLI_DIR/bimcraft-cli"
codesign --verify --strict --verbose=2 "$CLI_DIR/bimcraft-cli"
rm -f "$CLI_ZIP"
ditto -c -k --keepParent "$CLI_DIR" "$CLI_ZIP"
# A bare executable can't hold a stapled ticket: Gatekeeper looks its notarization up online.
if [ "$NOTARIZE" = 1 ]; then notarize "$CLI_ZIP"; fi

"$WORK/bin/bimcraft-cli" --version
expect_version_line "$APP/Contents/MacOS/BIMCraft"
echo "==> done"
ls -lh "$DMG" "$CLI_ZIP"
