#!/usr/bin/env bash
# A1 gate: prints "PASS: A1 agent pane" or fails. --faults plants four faults (six with BOLTTY_BIN, whose window
# faults check the agent picker) and passes only if all are caught.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME=${CARGO_HOME:-/tmp/boltty-cargo}
CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
export CARGO_TARGET_DIR
flock "${BOLTTY_BUILD_LOCK:-/tmp/boltty/.build.lock}" cargo build -q --offline --locked -j 8 -p boltty --bin boltty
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
