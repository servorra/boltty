#!/bin/bash
# Runs speed.py under the gate lock, so only one Xvfb measurement runs at a time on this machine.
# Usage: scripts/terminal-pane/speed.sh BINARY [--runs 3] [--scale 1] [--keys 200] [--out FILE.json]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# A caller that already holds the lock (BOLTTY_GATE_LOCK_HELD=1, set by bin/gate-slot and gate-final.sh) would wait for
# itself forever, so then speed.py runs without taking it again.
if [[ ${BOLTTY_GATE_LOCK_HELD:-} == 1 ]]; then
    exec python3 "${here}/speed.py" "$@"
fi
# -o: the boltty processes speed.py starts must not inherit the lock.
exec flock -o "${BOLTTY_GATE_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-gate.lock}" python3 "${here}/speed.py" "$@"
