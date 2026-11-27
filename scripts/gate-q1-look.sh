#!/usr/bin/env bash
# Q1 gate (quiet look): prints "PASS: Q1 quiet look" or fails. --faults plants six faults and passes only if all are
# caught. Run under the gate lock: flock "${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-gate.lock" scripts/gate-q1-look.sh
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
flock "${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}" cargo build -q --offline --locked -j 8 -p boltty --bin boltty
if [[ ${1:-} == --faults ]]; then
    caught=0
    for fault in dots rails preview exit idle tools; do
        if out=$(python3 scripts/gate-q1-look.py --fault "$fault"); then
            echo "FAIL: planted fault $fault was not caught"
        else
            echo "CAUGHT: $fault ($(grep -m1 '^FAIL' <<<"$out"))"; caught=$((caught + 1))
        fi
    done
    [[ $caught == 6 ]] && { echo 'PASS: Q1 gate catches all 6 planted faults'; exit 0; }
    exit 1
fi
exec python3 scripts/gate-q1-look.py
