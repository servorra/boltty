#!/usr/bin/env bash
# A1 gate: prints "PASS: A1 agent pane" or fails. --faults plants four faults (six with BOLTTY_BIN, whose window
# faults check the agent picker) and passes only if all are caught.
set -euo pipefail
cd "$(dirname "$0")/.."
CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
export CARGO_TARGET_DIR
if [[ -z ${BOLTTY_BIN:-} ]]; then
    scripts/build-programs.sh --faults -q --release --offline --locked
    export BOLTTY_BIN=$CARGO_TARGET_DIR/release/boltty
fi
if [[ ${1:-} == --faults ]]; then
    caught=0
    faults=(missing access post-ai network)
    [[ -z ${BOLTTY_BIN:-} ]] || faults+=(picker window-post-ai)
    for fault in "${faults[@]}"; do
        if out=$(python3 scripts/gate-a1-agent-pane.py --fault "$fault"); then
            echo "FAIL: planted fault $fault was not caught"
        else
            echo "CAUGHT: $fault ($(grep -m1 '^FAIL' <<<"$out"))"; caught=$((caught + 1))
        fi
    done
    [[ $caught == "${#faults[@]}" ]] && { echo "PASS: A1 gate catches all $caught planted faults"; exit 0; }
    exit 1
fi
exec python3 scripts/gate-a1-agent-pane.py
