#!/usr/bin/env bash
set -euo pipefail
trap 'rc=$?; if (( rc != 0 )); then echo "FAIL: session polish" >&2; fi' EXIT
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export BOLTTY_BUILD_LOCK=${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}
case ${BOLTTY_GATE_FAULT:-} in ''|polish) ;; *) echo 'FAIL: unknown fault' >&2; exit 1;; esac
flock "$BOLTTY_BUILD_LOCK" cargo build --offline --locked -p boltty-server --bin boltty-server --bin polish-session-gate -j 8
python3 scripts/gate-polish-session.py "$CARGO_TARGET_DIR/debug/polish-session-gate" "$CARGO_TARGET_DIR/debug/boltty-server"
if [[ ${BOLTTY_RC_NO_NESTED:-0} != 1 ]]; then
    env -u BOLTTY_GATE_FAULT scripts/gate-m9.sh
fi
echo 'PASS: session polish'
