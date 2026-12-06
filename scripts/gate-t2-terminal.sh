#!/usr/bin/env bash
# T2 gate: prints "PASS: T2 terminal" or fails. --faults plants five faults and passes only if all are caught.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
# With BOLTTY_BIN the window under test is already built.
if [[ -z ${BOLTTY_BIN:-} ]]; then
    scripts/build-programs.sh --faults -q --release --offline --locked
    export BOLTTY_BIN=$CARGO_TARGET_DIR/release/boltty
fi
if [[ ${1:-} == --faults ]]; then
    caught=0
    for fault in scale blink colors keys bold; do
        if out=$(python3 scripts/gate-t2-terminal.py --fault "$fault"); then
            echo "FAIL: planted fault $fault was not caught"
        else
            echo "CAUGHT: $fault ($(grep -m1 '^FAIL' <<<"$out"))"; caught=$((caught + 1))
        fi
    done
    [[ $caught == 5 ]] && { echo 'PASS: T2 gate catches all 5 planted faults'; exit 0; }
    exit 1
fi
exec python3 scripts/gate-t2-terminal.py
