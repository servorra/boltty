#!/bin/bash
# Focused startup integration check; never runs the milestone/regression suites.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${CARGO_TARGET_DIR:?Set CARGO_TARGET_DIR to the team build directory}"
export CARGO_HOME="${CARGO_HOME:-/tmp/boltty-cargo}"
export VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS=8
mkdir -p "$CARGO_TARGET_DIR"
exec 9>"${BOLTTY_BUILD_LOCK:-/tmp/boltty/.build.lock}"
flock 9
# With BOLTTY_BIN (no startup robot) only the owner test client is needed; today's boltty is not built.
if [[ -n ${BOLTTY_BIN:-} ]]; then
  cargo build --offline -p boltty --bin boltty-agent-gate -j8
else
  cargo test --offline -p boltty --lib robot::tests::startup_schedule -j8 -- --exact --test-threads=1 --nocapture
  cargo build --offline -p boltty --bin boltty --bin boltty-agent-gate -j8
fi
work=$(mktemp -d "$CARGO_TARGET_DIR/robot-startup.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
xvfb-run -a -n 100 -f "$work/xauthority" -e "$work/xvfb.log" -s '-screen 0 1400x900x24 -nolisten tcp' \
  python3 scripts/check-robot-startup.py "$work" "$CARGO_TARGET_DIR/debug"
