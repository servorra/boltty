#!/usr/bin/env bash
set -euo pipefail
trap 'status=$?; if (( status != 0 )); then echo "FAIL: M7 editor core" >&2; fi' EXIT
: "${CARGO_TARGET_DIR:?set CARGO_TARGET_DIR}"
: "${CARGO_HOME:?set CARGO_HOME}"
: "${BOLTTY_BUILD_LOCK:=${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}"
case "${BOLTTY_GATE_FAULT:-}" in
    ''|accepted) ;;
    *) echo "FAIL: unknown BOLTTY_GATE_FAULT" >&2; exit 1 ;;
esac
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
if [[ ${BOLTTY_GATE_BINARIES_READY:-} != 1 ]]; then
    flock "$BOLTTY_BUILD_LOCK" cargo build --offline --locked -p boltty-edit --bin editor-core-gate -j 8
fi
"$CARGO_TARGET_DIR/debug/editor-core-gate"
