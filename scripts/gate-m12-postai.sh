#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME="${CARGO_HOME:-/tmp/boltty-cargo}"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p "$CARGO_TARGET_DIR"
flock /tmp/boltty/.build.lock cargo build --offline -j 8 -p boltty --bin boltty --bin boltty-postai-gate
if "$CARGO_TARGET_DIR/debug/boltty-postai-gate"; then
    echo 'PASS: M12 Post-AI runtime'
else
    echo 'FAIL: M12 Post-AI runtime' >&2
    exit 1
fi
