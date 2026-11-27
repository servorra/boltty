#!/usr/bin/env bash
# Side tabs gate: boltty-gpui's side column (tab_style vertical), its rows, groups, states, limits and idle drawing.
# Prints "PASS <n> <name>" or "FAIL <n> <name>: <why>" per gate, then PASS (exit 0) or FAIL (exit 1). The gates and
# their expected values are in scripts/side-tabs/gate_side_tabs.py.
#
# Usage: scripts/gate-s1-side-tabs.sh [--only N,N...] [--keep]
#   Builds boltty-gpui (release, with the control-faults feature, which behaves as a release build until a fault is
#   planted) and the boltty server, unless BOLTTY_GPUI_BIN names a binary already built that way.
#   BOLTTY_GATE_FAULT=side-width plants the window's side-width fault (the column 240 px wide) and runs gate 3 only;
#   that run must print FAIL. The full run does this itself as gate 18.
set -euo pipefail
cd "$(dirname "$0")/.."

binary=${BOLTTY_GPUI_BIN:-}
if [[ -z $binary ]]; then
  if ! log=$(cargo build -q --release --locked -j 8 -p boltty-gpui -p boltty --bin boltty-gpui --bin boltty \
    --features boltty-gpui/control-faults 2>&1); then
    echo "FAIL 0 build: $(tail -n 3 <<<"$log" | tr '\n' ' ')"
    echo "FAIL"
    exit 1
  fi
  binary=${CARGO_TARGET_DIR:-target}/release/boltty-gpui
fi
args=(--app "$(realpath "$binary")")
if [[ -n ${BOLTTY_GATE_FAULT:-} ]]; then
  args+=(--fault "$BOLTTY_GATE_FAULT")
fi
exec env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS \
  python3 scripts/side-tabs/gate_side_tabs.py "${args[@]}" "$@"
