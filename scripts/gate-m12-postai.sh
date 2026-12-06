#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p "$CARGO_TARGET_DIR"
flock "${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}" cargo build --offline -j 8 -p boltty-server --bin boltty-server --bin boltty-postai-gate -p boltty-cli --bin boltty-cli
if "$CARGO_TARGET_DIR/debug/boltty-postai-gate"; then
    echo 'PASS: M12 Post-AI runtime'
else
    echo 'FAIL: M12 Post-AI runtime' >&2
    exit 1
fi
