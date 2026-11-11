#!/usr/bin/env bash
# M12 is incomplete: a partial scene cannot pass the milestone gate.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_HOME=${CARGO_HOME:-/tmp/boltty-cargo}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/tmp/boltty-pkg/target}
export BOLTTY_BUILD_LOCK=${BOLTTY_BUILD_LOCK:-/tmp/boltty/.build.lock}
export VK_DRIVER_FILES=${BOLTTY_SOFTWARE_VULKAN_ICD:-/usr/share/vulkan/icd.d/lvp_icd.x86_64.json}
export VK_ICD_FILENAMES=$VK_DRIVER_FILES LIBGL_ALWAYS_SOFTWARE=1 WGPU_BACKEND=vulkan
case ${BOLTTY_GATE_FAULT:-} in ''|look|click|idle|robot) ;; *) echo 'FAIL: unknown M12 fault' >&2; exit 1;; esac
mkdir -p "$CARGO_TARGET_DIR/look"
work=$(mktemp -d "$CARGO_TARGET_DIR/look/m12.XXXXXXXX")
trap 'rc=$?; rm -rf -- "$work"; if ((rc != 0)); then echo "FAIL: M12 calm" >&2; fi' EXIT
flock "$BOLTTY_BUILD_LOCK" cargo build --offline --locked -p boltty --bin boltty-calm-gate --bin boltty-look-gate --bin boltty --bin boltty-agent-gate -j 8
# The shared window scheduler's no-input portion is available now. Real-window
# key echo and the remaining idle checks still fail closed below.
"$CARGO_TARGET_DIR/debug/boltty-look-gate" --idle-only
LP_NUM_THREADS=8 xvfb-run -a -s '-screen 0 1400x900x24 -nolisten tcp' python3 scripts/gate-m12-idle.py
LP_NUM_THREADS=8 xvfb-run -a -s '-screen 0 1400x900x24 -nolisten tcp' python3 scripts/gate-m12-clicks.py
if [[ ${BOLTTY_GATE_FAULT:-} == robot ]]; then
    BOLTTY_ROBOT_FAULT=1 flock "$BOLTTY_BUILD_LOCK" cargo test --offline --locked -p boltty --lib robot::tests::robot_frames -- --exact --nocapture
else
    env -u BOLTTY_ROBOT_FAULT flock "$BOLTTY_BUILD_LOCK" cargo test --offline --locked -p boltty --lib robot::tests::robot_frames -- --exact --nocapture
fi
flock "$BOLTTY_BUILD_LOCK" cargo test --offline --locked -p boltty --lib robot::tests::startup_marker -- --exact
flock "$BOLTTY_BUILD_LOCK" cargo test --offline --locked -p boltty --lib themes::tests::builtin_documents -- --exact --nocapture
python3 scripts/gate-m12-post-ai.py
"$CARGO_TARGET_DIR/debug/boltty-calm-gate" "$work" > "$work/observations.json"
python3 scripts/gate-m12-calm.py --no-idle < "$work/observations.json"
python3 scripts/m12-pictures.py "$work" "$CARGO_TARGET_DIR/look"
echo 'FAIL: M12 gate incomplete: remaining clicks, theme contrast and storage, robot input routing and regression are not yet checked' >&2
exit 1
