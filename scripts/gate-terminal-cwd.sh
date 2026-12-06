#!/usr/bin/env bash
set -euo pipefail
trap 'status=$?; if (( status != 0 )); then echo "FAIL: terminal cwd" >&2; fi' EXIT
: "${CARGO_TARGET_DIR:?set CARGO_TARGET_DIR}"
: "${CARGO_HOME:?set CARGO_HOME}"
: "${BOLTTY_BUILD_LOCK:=${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}"
case "${BOLTTY_GATE_FAULT:-}" in
    ''|cwd) ;;
    *) echo "FAIL: unknown BOLTTY_GATE_FAULT" >&2; exit 1 ;;
esac
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
umask 077
scratch=$(mktemp -d "$CARGO_TARGET_DIR/boltty-cwd.XXXXXXXX")
trap 'status=$?; rm -rf -- "$scratch"; if (( status != 0 )); then echo "FAIL: terminal cwd" >&2; fi' EXIT
# Snapshot under the same lock as the build, so concurrent builders cannot
# replace the binary between the parent and its self-child server launch.
(
    flock 9
    cargo build --offline --locked -p boltty-server --bin boltty-cwd-gate -j 8
    cp -- "$CARGO_TARGET_DIR/debug/boltty-cwd-gate" "$scratch/boltty-cwd-gate"
) 9>"$BOLTTY_BUILD_LOCK"
"$scratch/boltty-cwd-gate" "$scratch"
