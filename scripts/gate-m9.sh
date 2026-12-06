#!/usr/bin/env bash
set -euo pipefail
trap 'rc=$?; if (( rc != 0 )); then echo "FAIL: M9 TUI" >&2; fi' EXIT
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export BOLTTY_BUILD_LOCK=${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}
case ${BOLTTY_GATE_FAULT:-} in ''|tui) ;; *) echo 'FAIL: unknown fault' >&2; exit 1;; esac
flock "$BOLTTY_BUILD_LOCK" cargo build --offline --locked -p boltty-cli --bin boltty-cli -j 8
python3 scripts/gate-m9.py "$CARGO_TARGET_DIR/debug/boltty-cli"
if [[ ${BOLTTY_RC_NO_NESTED:-0} != 1 ]]; then
    env -u BOLTTY_GATE_FAULT scripts/gate-m7-core.sh
fi
echo 'PASS: M9 TUI'
