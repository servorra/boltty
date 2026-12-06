#!/usr/bin/env bash
# Q3 gate: prints "PASS: Q3 syntax" or fails. --faults plants seven faults and passes only if all are caught.
# Run it under the window-gate lock: flock "${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-gate.lock" scripts/gate-q3-syntax.sh
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
if [[ -z ${BOLTTY_BIN:-} ]]; then
    scripts/build-programs.sh --faults -q --release --offline --locked
    export BOLTTY_BIN=$CARGO_TARGET_DIR/release/boltty
fi
if [[ ${1:-} == --faults ]]; then
    caught=0
    for fault in table theme edit italic idle language oldmap; do
        if out=$(python3 scripts/gate-q3-syntax.py --fault "$fault"); then
            echo "FAIL: planted fault $fault was not caught"
        else
            echo "CAUGHT: $fault ($(grep -m1 '^FAIL' <<<"$out"))"; caught=$((caught + 1))
        fi
    done
    [[ $caught == 7 ]] && { echo 'PASS: Q3 gate catches all 7 planted faults'; exit 0; }
    exit 1
fi
exec python3 scripts/gate-q3-syntax.py
