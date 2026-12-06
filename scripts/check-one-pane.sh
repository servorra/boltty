#!/bin/bash
# The new window's one-pane check (one_pane_window.py): the window named by BOLTTY_BIN on a private server, home and
# display, with real X11 input. Prints "PASS: one-pane window: ..." or "FAIL: one-pane window: ...".
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ -z ${BOLTTY_BIN:-} ]]; then
  echo "FAIL: one-pane window: BOLTTY_BIN must name the window binary" >&2
  exit 2
fi
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export CARGO_TARGET_DIR="$(realpath -m "$CARGO_TARGET_DIR")"
export LIBGL_ALWAYS_SOFTWARE=1 LP_NUM_THREADS="${LP_NUM_THREADS:-8}"
. scripts/gate-render-env.sh
mkdir -p "$CARGO_TARGET_DIR"
if [[ ${BOLTTY_GATE_BINARIES_READY:-0} != 1 && -z ${BOLTTY_AGENT_GATE:-} ]]; then
  # Only the owner test client is built; the window is BOLTTY_BIN's.
  exec 9>"${BOLTTY_BUILD_LOCK:-${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}/boltty-build.lock}"
  flock 9
  cargo build --offline -p boltty-server --bin boltty-agent-gate -j8
  exec 9>&-
fi
work=$(mktemp -d "$CARGO_TARGET_DIR/one-pane.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
source scripts/private-display.sh
run_on_private_display 1400x900x24 \
  python3 scripts/check-one-pane.py "$work" "${BOLTTY_GATE_BIN_DIR:-$CARGO_TARGET_DIR/debug}"
