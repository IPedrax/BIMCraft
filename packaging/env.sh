# shellcheck shell=bash
# Shared setup for the packaging scripts. Source it: `. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"`.
#
# Exports:
#   ROOT              workspace root
#   VERSION           [workspace.package] version from Cargo.toml (override: BIMCRAFT_VERSION)
#   DIST              where the packages go (default: $ROOT/dist/release)
#   BUILD_DATE        UTC build date, YYYY-MM-DD (AppStream's release date)
#   BUILD_SHA         the git commit, for the macOS bundle's Info.plist
#   CARGO_TARGET_DIR  cargo's target dir (default: $ROOT/target), for the root workspace: bimcraft-cli
#   RUNE_DIR          crates/ui-rune, the desktop app `bimcraft`, a workspace of its own
#   RUNE_TARGET_DIR   its target dir (default: $RUNE_DIR/target)

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ROOT

# The version lives in one place: `[workspace.package] version` in the root Cargo.toml.
workspace_version() {
  awk '
    /^\[/ { in_pkg = ($0 == "[workspace.package]"); next }
    in_pkg && $1 == "version" { gsub(/[" ]/, "", $3); print $3; exit }
  ' "$ROOT/Cargo.toml"
}

VERSION="${BIMCRAFT_VERSION:-$(workspace_version)}"
if [ -z "$VERSION" ]; then
  echo "error: could not read [workspace.package] version from $ROOT/Cargo.toml" >&2
  exit 1
fi
export VERSION

DIST="${DIST:-$ROOT/dist/release}"
mkdir -p "$DIST"
DIST="$(cd "$DIST" && pwd)"
export DIST

BUILD_SHA="${BUILD_SHA:-$(git -C "$ROOT" rev-parse HEAD 2>/dev/null || echo unknown)}"
export BUILD_SHA
export BUILD_DATE="${BUILD_DATE:-$(date -u +%Y-%m-%d)}"
CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
mkdir -p "$CARGO_TARGET_DIR"
CARGO_TARGET_DIR="$(cd "$CARGO_TARGET_DIR" && pwd)"
export CARGO_TARGET_DIR

# The desktop app is a workspace of its own (Rune needs patches that would replace the root workspace's winit and wgpu too, so
# the root workspace excludes it): its own Cargo.lock, its own target directory and the compiler its rust-toolchain.toml
# pins. rustup picks that compiler from the folder cargo runs in, so it is built from there, and the pinned toolchain has to be
# installed first (`rustup toolchain install`; rustup does not fetch it by itself). CARGO_TARGET_DIR belongs to the root
# workspace, so this build overrides it. Arguments are cargo's (--target ...).
RUNE_DIR="$ROOT/crates/ui-rune"
RUNE_TARGET_DIR="${RUNE_TARGET_DIR:-$RUNE_DIR/target}"
export RUNE_DIR RUNE_TARGET_DIR
build_window() {
  (cd "$RUNE_DIR" && CARGO_TARGET_DIR="$RUNE_TARGET_DIR" cargo build --release --locked "$@")
}

# `bimcraft --version` must print exactly `bimcraft <the root Cargo.toml's version>` (`version_line` in crates/update): an
# installed copy runs the build it is updating to, and refuses the update unless it says that. Runs the command given, and kills it
# when it has not answered in VERSION_LINE_SECS (120, because the Intel half of the macOS app translates under Rosetta on its first
# run): a window that opens for a flag that should be answered before any window would hold the job until GitHub's limit. macOS has
# no `timeout`, so a background watchdog does it, in what bash 3.2 has.
expect_version_line() {
  local said want out late pid dog secs="${VERSION_LINE_SECS:-120}" rc=0
  want="bimcraft $(workspace_version)"
  out="$(mktemp "${TMPDIR:-/tmp}/version-line.XXXXXX")"
  late="$out.late"
  "$@" > "$out" &
  pid=$!
  # The watchdog polls once a second: one long `sleep` could not be stopped without looking as if its time had run out.
  (
    i=0
    while kill -0 "$pid"; do
      if [ "$i" -ge "$secs" ]; then pkill -P "$pid" || true; kill "$pid" && : > "$late"; break; fi
      sleep 1
      i=$((i + 1))
    done
  ) > /dev/null 2>&1 &
  dog=$!
  wait "$pid" 2> /dev/null || rc=$?
  kill "$dog" > /dev/null 2>&1 || true
  said="$(cat "$out")"
  if [ -e "$late" ]; then
    rm -f "$out" "$late"
    echo "error: $* did not answer in $secs seconds, so it was killed" >&2
    return 1
  fi
  rm -f "$out"
  [ "$rc" = 0 ] || { echo "error: $* failed with $rc" >&2; return 1; }
  echo "$said"
  [ "$said" = "$want" ] || { echo "error: $* prints '$said', not '$want'" >&2; return 1; }
}

# A GitHub Actions warning (plain stderr outside Actions).
warn() {
  if [ -n "${GITHUB_ACTIONS:-}" ]; then echo "::warning::$*"; else echo "warning: $*" >&2; fi
}

# The readme, the licences and the notice (a build that includes the Revit reader is Apache-2.0, which asks for it), and the
# licence of the fonts the desktop's executable holds (the OFL asks for it with every copy; NOTICE says where it is: IBM Plex's
# two, and Inter, which Rune builds in), into a package's directory.
copy_docs() {
  local dest="$1" f font
  for f in README.md LICENSE-MIT LICENSE-APACHE NOTICE; do
    cp "$ROOT/$f" "$dest/"
  done
  for font in ibm-plex-sans ibm-plex-mono inter; do
    mkdir -p "$dest/fonts/$font"
    cp "$ROOT/assets/fonts/$font/OFL.txt" "$dest/fonts/$font/"
  done
}
