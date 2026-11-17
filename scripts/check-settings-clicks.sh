#!/bin/bash
# Remaining real-window M12 Settings checks; complements gate-m12-clicks.py.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to the team build directory}"
export CARGO_TARGET_DIR="$(realpath -m "$CARGO_TARGET_DIR")"
export CARGO_HOME="${CARGO_HOME:-/tmp/boltty-cargo}"
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=8
mkdir -p "$CARGO_TARGET_DIR"
exec 9>"${BOLTTY_BUILD_LOCK:-/tmp/boltty/.build.lock}"
flock 9
if [[ ${BOLTTY_GATE_BINARIES_READY:-0} != 1 ]]; then
  cargo build --offline -p boltty --bin boltty --bin boltty-agent-gate -j8
fi
work=$(mktemp -d "$CARGO_TARGET_DIR/settings-clicks.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
xvfb-run -a -n 100 -f "$work/xauthority" -e "$work/xvfb.log" -s '-screen 0 1400x900x24 -nolisten tcp' \
  python3 scripts/check-settings-clicks.py "$work" "${BOLTTY_GATE_BIN_DIR:-$CARGO_TARGET_DIR/debug}"
