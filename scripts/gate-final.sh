#!/usr/bin/env bash
# The final gate run for a release: every gate the release needs, good runs and planted faults, on one pinned build,
# under systemd-inhibit so the machine cannot suspend, resumable gate by gate, with one summary file.
#
# Usage: scripts/gate-final.sh [RUN_DIR]
#   RUN_DIR defaults to target/final-runs/final-<HEAD short sha>. Run it again with the same
#   RUN_DIR to resume: a step with a result in RUN_DIR/state is skipped, the pinned binaries in RUN_DIR/bin are reused
#   (never rebuilt or re-copied), and the summary is written again from the states.
#
# Before starting: the tree is the commit under test (git status clean; the older gates build `boltty` from it with
# cargo, so the source must not change during the run), target/release holds the three programs and
# boltty-agent-gate built from that commit (scripts/build-programs.sh --faults --release, then cargo build --release
# -p boltty-server --bin boltty-agent-gate), target/x86_64-unknown-linux-musl/release holds the static boltty-server and
# boltty-cli (scripts/build-programs.sh --release --static), and nothing else on the machine runs gates
# or builds (the speed checks wait for a quiet machine). The run takes the whole machine for most of a day.
#
# Steps run in the order of STEPS below. Kinds:
#   suite   a gate script run as it is; it takes the gate lock itself (wrapping it in another flock deadlocks)
#   locked  a gate that does not lock: run under flock on the gate lock
#   prove   a Python gate: its good run must PASS, then each planted fault (FAULT_CHECKS) must FAIL with every check
#           named for it among the FAIL lines
# Each step's output is RUN_DIR/logs/<step>.log; RUN_DIR/state/<step> holds "PASS|FAIL seconds"; RUN_DIR/summary.txt
# lists every step with its result, time and estimate, and the run's binaries, HEAD and git status.
set -euo pipefail

REPO=$(cd "$(dirname "$0")/.." && pwd)
cd "$REPO"
RUN_DIR=${1:-$PWD/target/final-runs/final-$(git rev-parse --short HEAD)}

# Keep the machine awake for the whole run: re-run this script under systemd-inhibit once.
if [[ -z ${BOLTTY_FINAL_INHIBITED:-} ]]; then
    export BOLTTY_FINAL_INHIBITED=1
    exec systemd-inhibit --what=sleep:idle:handle-lid-switch --mode=block --who="Boltty final gates" \
        --why="final gate run, resumable in $RUN_DIR" "$0" "$RUN_DIR"
fi

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$REPO/target}
TMP=${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}
GATE_LOCK=${BOLTTY_GATE_LOCK:-$TMP/boltty-gate.lock}
mkdir -p "$RUN_DIR/bin" "$RUN_DIR/static" "$RUN_DIR/logs" "$RUN_DIR/state"
SUMMARY=$RUN_DIR/summary.txt

# ---------------------------------------------------------------- the pinned build

pin() {
    local name=$1
    if [[ ! -x $RUN_DIR/bin/$name ]]; then
        [[ -x $CARGO_TARGET_DIR/release/$name ]] || { echo "FAIL: $CARGO_TARGET_DIR/release/$name is missing" >&2; exit 1; }
        cp "$CARGO_TARGET_DIR/release/$name" "$RUN_DIR/bin/$name"
    fi
}
for binary in boltty boltty-server boltty-cli boltty-agent-gate; do pin "$binary"; done
for binary in boltty-server boltty-cli; do
    if [[ ! -x $RUN_DIR/static/$binary ]]; then
        musl_binary=$CARGO_TARGET_DIR/x86_64-unknown-linux-musl/release/$binary
        [[ -x $musl_binary ]] || { echo "FAIL: $musl_binary is missing" >&2; exit 1; }
        cp "$musl_binary" "$RUN_DIR/static/$binary"
    fi
done
export BOLTTY_BIN=$RUN_DIR/bin/boltty
export BOLTTY_AGENT_GATE=$RUN_DIR/bin/boltty-agent-gate
if [[ ! -f $RUN_DIR/start.txt ]]; then
    {
        echo "start $(date '+%F %T')"
        echo "HEAD $(git rev-parse HEAD)"
        for binary in boltty boltty-server boltty-cli boltty-agent-gate; do
            echo "$binary $(sha256sum "$RUN_DIR/bin/$binary" | cut -d' ' -f1)"
        done
        for binary in boltty-server boltty-cli; do
            echo "static $binary $(sha256sum "$RUN_DIR/static/$binary" | cut -d' ' -f1)"
        done
        echo "git status:"
        git status --short
    } >"$RUN_DIR/start.txt"
fi

# ---------------------------------------------------------------- the steps

# name|kind|command|estimate in minutes (from the runs folder's logs where a run was logged; "~" marks a guess)
STEPS=(
    "docs|suite|scripts/gate-docs.sh|~2"
    "bump-version|suite|scripts/gate-bump-version.sh --faults|~2"
    "render-env|suite|scripts/gate-render-env.sh|~2"
    "m5|suite|scripts/gate-m5.sh|~40"
    "exit|suite|scripts/gate-exit.sh --faults|~10"
    "terminal-cwd|suite|scripts/gate-terminal-cwd.sh|~5"
    "h1-history|suite|scripts/gate-h1-history.sh|~10"
    # Packaging for Arch/Omarchy only (Marc, 2026-11-29): packaging/arch ships boltty, boltty-cli and boltty-server.
    # Fedora and Debian are not built. p1 builds the package from `git archive HEAD` in a clean container, once per
    # fault (arch-version, arch-no-window, arch-no-cli, arch-debug, arch-lto).
    "linux-packaging|suite|scripts/gate-linux-packaging.sh --arch|~5"
    "p1-arch|suite|scripts/gate-p1-packages.sh --arch|~25"
    "p1-arch-faults|suite|scripts/gate-p1-packages.sh --arch --faults|~125"
    "window-chrome|suite|scripts/gate-window-chrome.sh|37"
    "window-chrome-faults|suite|scripts/gate-window-chrome.sh --faults|~25"
    "floating|suite|scripts/gate-floating.sh|27"
    "floating-faults|suite|scripts/gate-floating.sh --faults|30"
    "settings|suite|scripts/gate-settings.sh|20"
    "settings-faults|suite|scripts/gate-settings.sh --faults|~15"
    "terminal-pane|suite|scripts/gate-terminal-pane.sh|~30"
    "terminal-pane-faults|suite|scripts/gate-terminal-pane.sh --faults|~45"
    "q3-syntax|locked|env BOLTTY_BIN=$BOLTTY_BIN scripts/gate-q3-syntax.sh --faults|~40"
    "ai-features|prove|scripts/settings/gate_post_ai_live.py --app $BOLTTY_BIN|~35"
    "ai-first-start|prove|scripts/settings/gate_ai_first_start.py --app $BOLTTY_BIN|~12"
    "hierarchy-side|prove|scripts/side-tabs/gate_hierarchy_side.py --app $BOLTTY_BIN|~75"
    "hierarchy-files|prove|scripts/side-tabs/gate_hierarchy_files.py --app $BOLTTY_BIN|~40"
    "editor|suite|scripts/gate-editor.sh --faults|~250"
    "agent-view|suite|scripts/gate-agent-view.sh --faults|~285"
    "ai-help|suite|scripts/gate-ai-help.sh --faults|~180"
    # --help and -h on every program and command: the good run, then the planted fault (the gate's FAULTS map).
    "help|prove|scripts/one-boltty/gate_help.py --bin $RUN_DIR/bin|~1"
    # The release binaries carry no path of the build machine: the good run, then each planted fault.
    "release-paths|prove|scripts/one-boltty/gate_release_paths.py --bin $RUN_DIR/bin|~1"
    # The static boltty-server and boltty-cli (musl): no loader, no shared library, run, no paths, no debug info.
    "static|prove|scripts/one-boltty/gate_static.py --bin $RUN_DIR/static|~1"
    # Release builds of checkouts sharing one cargo target folder never hold each other's crates (builds two programs twice).
    "build-isolation|prove|scripts/one-boltty/gate_build_isolation.py|~10"
)

# The planted faults of the "prove" gates, fault -> the checks that must be among its FAIL lines (a fault with none
# listed must only fail the gate).
declare -A FAULT_CHECKS=(
    ["gate_post_ai_live.py:post-ai-ignored"]="A2 A3"
    ["gate_post_ai_live.py:ai-features-old-label"]="A5 A2 A7"
    ["gate_post_ai_live.py:ai-features-inverted"]="A5 A2"
    ["gate_post_ai_live.py:stale-look-followed"]="A10"
    ["gate_post_ai_live.py:docs-post-ai"]="A8"
    ["gate_post_ai_live.py:source-post-ai"]="A9"
)

# The gate's own FAULTS map (Python), for the gates that have one: one "fault check..." line each.
faults_of() {
    python3 - "$1" <<'EOF'
import importlib.util, sys
path = sys.argv[1]
sys.argv = [path]
spec = importlib.util.spec_from_file_location("gate", path)
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)
for fault, checks in getattr(gate, "FAULTS", {}).items():
    print(fault, *checks)
EOF
}

# prove LOG GATE ARGS...: the good run must PASS; every planted fault must FAIL with its checks among the FAIL lines.
prove() {
    local log=$1 gate=$2
    shift 2
    local base faults
    base=$(basename "$gate")
    echo "== good run" >>"$log"
    if ! flock "$GATE_LOCK" python3 "$gate" "$@" >>"$log" 2>&1; then
        echo "FAIL: the good run did not pass" >>"$log"
        return 1
    fi
    if [[ $base == gate_post_ai_live.py ]]; then
        faults=$(for key in "${!FAULT_CHECKS[@]}"; do [[ $key == "$base:"* ]] && echo "${key#*:} ${FAULT_CHECKS[$key]}"; done)
    else
        faults=$(faults_of "$gate")
    fi
    local caught=0 total=0 fault checks out check missing
    while read -r fault checks; do
        [[ -n $fault ]] || continue
        total=$((total + 1))
        echo "== fault $fault (checks: ${checks:-any})" >>"$log"
        out=$(flock "$GATE_LOCK" python3 "$gate" "$@" --fault "$fault" 2>&1) && status=0 || status=$?
        echo "$out" >>"$log"
        missing=""
        for check in $checks; do
            grep -q "^FAIL $check " <<<"$out" || missing+=" $check"
        done
        if ((status != 0)) && [[ -z $missing ]]; then
            caught=$((caught + 1))
            echo "CAUGHT: $fault" >>"$log"
        else
            echo "FAIL: planted fault $fault not caught (exit $status, checks not failed:${missing:- none})" >>"$log"
        fi
    done <<<"$faults"
    echo "$caught of $total planted faults caught" >>"$log"
    ((caught == total))
}

run_step() {
    local name=$1 kind=$2 command=$3
    local log=$RUN_DIR/logs/$name.log start status
    : >"$log"
    start=$(date +%s)
    # The gates take no display or session bus of the caller's.
    local -a args
    read -r -a args <<<"$command"
    case $kind in
        suite) env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS "${args[@]}" >>"$log" 2>&1 && status=PASS || status=FAIL ;;
        locked) env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS flock "$GATE_LOCK" "${args[@]}" >>"$log" 2>&1 && status=PASS || status=FAIL ;;
        prove) (unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS; prove "$log" "${args[@]}") && status=PASS || status=FAIL ;;
    esac
    echo "$status $(($(date +%s) - start))" >"$RUN_DIR/state/$name"
}

write_summary() {
    {
        cat "$RUN_DIR/start.txt"
        echo
        printf '%-22s %-7s %9s %9s\n' step result minutes estimate
        local entry name kind command estimate result
        for entry in "${STEPS[@]}"; do
            IFS='|' read -r name kind command estimate <<<"$entry"
            if [[ -f $RUN_DIR/state/$name ]]; then
                read -r result seconds <"$RUN_DIR/state/$name"
                printf '%-22s %-7s %9d %9s\n' "$name" "$result" $((seconds / 60)) "$estimate"
            else
                printf '%-22s %-7s %9s %9s\n' "$name" "-" "-" "$estimate"
            fi
        done
        echo
        if grep -q '^FAIL' "$RUN_DIR"/state/* 2>/dev/null; then echo "RESULT: FAIL"; else echo "RESULT: so far PASS"; fi
    } >"$SUMMARY"
}

for entry in "${STEPS[@]}"; do
    IFS='|' read -r name kind command estimate <<<"$entry"
    if [[ -f $RUN_DIR/state/$name ]]; then
        echo "skip $name ($(cat "$RUN_DIR/state/$name"))"
        continue
    fi
    echo "run $name (estimate $estimate min)"
    run_step "$name" "$kind" "$command"
    write_summary
done
write_summary
cat "$SUMMARY"
if grep -q '^FAIL' "$RUN_DIR"/state/*; then exit 1; fi
