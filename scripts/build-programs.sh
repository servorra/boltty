#!/usr/bin/env bash
# Builds Boltty's three programs: the window (boltty), then boltty-cli and boltty-server in a cargo run of their own
# (built in one run with the window they would link its graphics libraries). Both runs take the build lock.
#
# Usage: scripts/build-programs.sh [--faults] [CARGO_ARG...]
#   --faults  with the control-faults feature, which behaves as a release build until a gate plants a fault
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
lock=${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}
window=()
others=()
if [[ ${1:-} == --faults ]]; then
    shift
    window=(--features boltty/control-faults)
    others=(--features "boltty-cli/control-faults,boltty-server/control-faults")
fi
flock "$lock" cargo build -j 8 -p boltty "${window[@]}" "$@"
flock "$lock" cargo build -j 8 -p boltty-cli --bin boltty-cli -p boltty-server --bin boltty-server "${others[@]}" "$@"
