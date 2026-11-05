#!/usr/bin/env bash
set -euo pipefail
trap 'rc=$?; if (( rc != 0 )); then echo "FAIL: M9 TUI" >&2; fi' EXIT
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=/tmp/boltty-pkg/target
export CARGO_HOME=/tmp/boltty-cargo
export BOLTTY_BUILD_LOCK=/tmp/boltty/.build.lock
case ${BOLTTY_GATE_FAULT:-} in ''|tui) ;; *) echo 'FAIL: unknown fault' >&2; exit 1;; esac
flock "$BOLTTY_BUILD_LOCK" cargo build --offline --locked -p boltty --bin boltty -j 8
python3 scripts/gate-m9.py "$CARGO_TARGET_DIR/debug/boltty"
env -u BOLTTY_GATE_FAULT scripts/gate-m7-core.sh
echo 'PASS: M9 TUI'
