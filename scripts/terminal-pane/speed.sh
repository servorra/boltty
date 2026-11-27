#!/bin/bash
# Runs speed.py under the gate lock, so only one Xvfb measurement runs at a time on this machine.
# Usage: scripts/terminal-pane/speed.sh BINARY [--runs 3] [--scale 1] [--keys 200] [--out FILE.json]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# -o: the boltty-gpui processes speed.py starts must not inherit the lock.
exec flock -o "${BOLTTY_GATE_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-gate.lock}" python3 "${here}/speed.py" "$@"
