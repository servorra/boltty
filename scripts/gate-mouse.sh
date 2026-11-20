#!/usr/bin/env bash
# Mouse gate: prints "PASS: mouse" or fails. --faults plants five faults and passes only if all are caught.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME=${CARGO_HOME:-/tmp/boltty-cargo}
export CARGO_TARGET_DIR=$(realpath -m "${CARGO_TARGET_DIR:-$PWD/target}")
# With BOLTTY_BIN the window under test is already built; today's boltty is not.
[[ -n ${BOLTTY_BIN:-} ]] || flock "${BOLTTY_BUILD_LOCK:-/tmp/boltty/.build.lock}" cargo build -q --offline --locked -j 8 -p boltty --bin boltty
if [[ ${1:-} == --faults ]]; then
    caught=0
    for fault in encoding shift wheel select mc; do
        if out=$(python3 scripts/gate-mouse.py --fault "$fault"); then
            echo "FAIL: planted fault $fault was not caught"
        else
            echo "CAUGHT: $fault ($(grep -m1 '^FAIL' <<<"$out"))"; caught=$((caught + 1))
        fi
    done
    [[ $caught == 5 ]] && { echo 'PASS: mouse gate catches all 5 planted faults'; exit 0; }
    exit 1
fi
exec python3 scripts/gate-mouse.py
