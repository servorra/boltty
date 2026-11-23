#!/usr/bin/env bash
# Q2 gate (command input): prints "PASS: Q2 command input" or fails. --faults plants six faults and passes only if all
# are caught. Run under the gate lock: flock /tmp/boltty/.gate.lock scripts/gate-q2-input.sh
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME=${CARGO_HOME:-/tmp/boltty-cargo}
export CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
# With BOLTTY_BIN (boltty-gpui) the gate drives that binary and today's boltty is not needed.
if [[ -z ${BOLTTY_BIN:-} ]]; then
    flock "${BOLTTY_BUILD_LOCK:-/tmp/boltty/.build.lock}" cargo build -q --offline --locked -j 8 -p boltty --bin boltty
fi
if [[ ${1:-} == --faults ]]; then
    caught=0
    for fault in colours ghost aside complete idle classic; do
        if out=$(python3 scripts/gate-q2-input.py --fault "$fault"); then
            echo "FAIL: planted fault $fault was not caught"
        else
            echo "CAUGHT: $fault ($(grep -m1 '^FAIL' <<<"$out"))"; caught=$((caught + 1))
        fi
    done
    [[ $caught == 6 ]] && { echo 'PASS: Q2 gate catches all 6 planted faults'; exit 0; }
    exit 1
fi
exec python3 scripts/gate-q2-input.py
