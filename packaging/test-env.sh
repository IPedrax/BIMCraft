#!/usr/bin/env bash
# Checks `expect_version_line` of env.sh against stand-in programs: the right line passes, and a wrong line, a failing program and
# one that never answers (killed after two seconds, as a window that opened for --version would be) are refused. Each runs in a
# shell of its own with -e on, as a packaging script runs it.
#
# Usage: packaging/test-env.sh
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/test-env.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
export DIST="$tmp/dist" CARGO_TARGET_DIR="$tmp/target" VERSION_LINE_SECS=2
# shellcheck source=env.sh
. "$here/env.sh"

program() { printf '#!/bin/sh\n%s\n' "$2" > "$tmp/$1"; chmod +x "$tmp/$1"; }
program good "echo 'bimcraft $(workspace_version)'"
program wrong "echo 'bimcraft 0.0.0'"
program fails "exit 3"
program hangs "exec sleep 30"

check() { bash -euc '. "$0"; expect_version_line "$1"' "$here/env.sh" "$tmp/$1"; }
check good > /dev/null
for bad in wrong fails hangs; do
  start=$SECONDS
  if said="$(check "$bad" 2>&1)"; then echo "error: expect_version_line accepted the $bad program" >&2; exit 1; fi
done
# The last was the hanging program: it was killed when it did not answer (a few seconds, not the 30 it sleeps), and said so.
[ $((SECONDS - start)) -lt 15 ] || { echo "error: the hanging program was not killed" >&2; exit 1; }
case "$said" in *"did not answer"*) ;; *) echo "error: the hanging program was refused for another reason: $said" >&2; exit 1 ;; esac
echo "ok: expect_version_line"
