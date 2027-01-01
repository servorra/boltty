#!/usr/bin/env bash
# The final gate run for a release: every gate the release needs, good runs and planted faults, on one pinned build,
# under systemd-inhibit so the machine cannot suspend, resumable gate by gate, with one summary file.
#
# Usage: scripts/gate-final.sh [--dry-run] [RUN_DIR]
#   --dry-run lists every step with what it would run, each planted fault of a "prove" step with the checks it is run
#   for, and stops: no folder is made, no binary is pinned, nothing starts.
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
# Release checklist, besides the pinned build: the inputs of the 2.1 steps. The final run provides them through the
# environment; a step that needs one and has none fails and says so (P5, S5 and S6 of one-boltty, U10 and U8 of the
# handover, N13 of sessions-p1, R13 of ssh-transport):
#   BOLTTY_FINAL_PACKAGES     the Arch packages built from the commit under test (makepkg in packaging/arch), space
#                             separated; one-boltty gets one --package each (P5)
#   BOLTTY_FINAL_OLD_SERVER   a 2.0.2 or later window program that can run as a server, for one-boltty (S5) and the
#                             handover (U10): --old-server
#   BOLTTY_FINAL_OLD_267      the folder of release 2.6.7's programs, for the gates of an update from 2.6 and of what
#                             a state from it holds; without it they fail
#   BOLTTY_FINAL_OLD_265      the folder of release 2.6.5's programs, the last with full-width history rows, for
#                             history-rows, remote-history and the driver gates; without it they fail
#   BOLTTY_FINAL_OLD_WINDOW   the window program of the last 2.0 release (v2.0.2), for sessions-p1 (N13): --old-window
#   BOLTTY_FINAL_OLD_BOLTTY_SERVER  a boltty-server from before the compact snapshot rows (2.1.0 to v2.2.0-dev.7), for
#                             ssh-transport (R13): --old-server
#   BOLTTY_FINAL_SYSTEMD=1    adds --systemd to the handover and one-boltty steps (S6): only on a machine whose user
#                             manager is not someone's own desktop session
# The handover's U8 check runs only on a machine with such a user manager, by hand (see the handover gate's header).
#
# Steps run in the order of STEPS below. Kinds:
#   suite   a gate script run as it is; it takes the gate lock itself (wrapping it in another flock deadlocks)
#   locked  a gate that does not lock: run under flock on the gate lock
#   prove   a Python gate: its good run must PASS, then each planted fault must FAIL with every check named for it
#           among the FAIL lines. The faults come from the gate's FAULTS map (fault -> checks), or from FAULT_CHECKS
#           below for a gate with none. A fault with checks is run with --only <those checks> when the gate takes
#           --only, so it does not run the whole gate again. The gate runs under the gate lock with
#           BOLTTY_GATE_LOCK_HELD=1, so a gate that takes that lock itself does not wait for its own caller.
# Each step's output is RUN_DIR/logs/<step>.log; RUN_DIR/state/<step> holds "PASS|FAIL seconds"; RUN_DIR/summary.txt
# lists every step with its result, time and estimate, and the run's binaries, HEAD and git status.
set -euo pipefail

REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$REPO"
DRY_RUN=0
if [[ ${1:-} == --dry-run ]]; then
    DRY_RUN=1
    shift
fi
RUN_DIR=${1:-$PWD/target/final-runs/final-$(git rev-parse --short HEAD)}
# Sourced (by the gate of this script) it only defines its functions.
SOURCED=0
[[ ${BASH_SOURCE[0]} == "$0" ]] || SOURCED=1

# Keep the machine awake for the whole run: re-run this script under systemd-inhibit once.
if ((!DRY_RUN && !SOURCED)) && [[ -z ${BOLTTY_FINAL_INHIBITED:-} ]]; then
    export BOLTTY_FINAL_INHIBITED=1
    exec systemd-inhibit --what=sleep:idle:handle-lid-switch --mode=block --who="Boltty final gates" \
        --why="final gate run, resumable in $RUN_DIR" "$0" "$RUN_DIR"
fi

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$REPO/target}
TMP=${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}
GATE_LOCK=${BOLTTY_GATE_LOCK:-$TMP/boltty-gate.lock}
SUMMARY=$RUN_DIR/summary.txt
export BOLTTY_BIN=$RUN_DIR/bin/boltty
export BOLTTY_AGENT_GATE=$RUN_DIR/bin/boltty-agent-gate

# ---------------------------------------------------------------- the pinned build

pin() {
    local name=$1
    if [[ ! -x $RUN_DIR/bin/$name ]]; then
        [[ -x $CARGO_TARGET_DIR/release/$name ]] || { echo "FAIL: $CARGO_TARGET_DIR/release/$name is missing" >&2; exit 1; }
        cp "$CARGO_TARGET_DIR/release/$name" "$RUN_DIR/bin/$name"
    fi
}

# Makes the run folder, pins the programs and writes start.txt (once).
prepare() {
    mkdir -p "$RUN_DIR/bin" "$RUN_DIR/static" "$RUN_DIR/logs" "$RUN_DIR/state"
    local binary musl_binary
    for binary in boltty boltty-server boltty-cli boltty-agent-gate; do pin "$binary"; done
    for binary in boltty-server boltty-cli; do
        if [[ ! -x $RUN_DIR/static/$binary ]]; then
            musl_binary=$CARGO_TARGET_DIR/x86_64-unknown-linux-musl/release/$binary
            [[ -x $musl_binary ]] || { echo "FAIL: $musl_binary is missing" >&2; exit 1; }
            cp "$musl_binary" "$RUN_DIR/static/$binary"
        fi
    done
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
}

# Extra arguments of the 2.1 steps that come from the environment (see the header).
extra_handover=""
extra_one_boltty=""
extra_sessions_p1=""
extra_ssh_transport=""
[[ -z ${BOLTTY_FINAL_OLD_SERVER:-} ]] || extra_handover+=" --old-server $BOLTTY_FINAL_OLD_SERVER"
[[ -z ${BOLTTY_FINAL_OLD_SERVER:-} ]] || extra_one_boltty+=" --old-server $BOLTTY_FINAL_OLD_SERVER"
[[ -z ${BOLTTY_FINAL_OLD_WINDOW:-} ]] || extra_sessions_p1+=" --old-window $BOLTTY_FINAL_OLD_WINDOW"
[[ -z ${BOLTTY_FINAL_OLD_BOLTTY_SERVER:-} ]] || extra_ssh_transport+=" --old-server $BOLTTY_FINAL_OLD_BOLTTY_SERVER"
for package in ${BOLTTY_FINAL_PACKAGES:-}; do extra_one_boltty+=" --package $package"; done
if [[ ${BOLTTY_FINAL_SYSTEMD:-} == 1 ]]; then
    extra_handover+=" --systemd"
    extra_one_boltty+=" --systemd"
fi
SERVER=$RUN_DIR/bin/boltty-server
CLI=$RUN_DIR/bin/boltty-cli
OLD_265=${BOLTTY_FINAL_OLD_265:-$RUN_DIR/old-2.6.5}
OLD_267=${BOLTTY_FINAL_OLD_267:-$RUN_DIR/old-2.6.7}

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
    # 2.1: three programs, sessions (Boltty's own tmux), the handover, restore after a reboot, the ssh transport and the
    # remote window, the side tabs' drag, accounts. Estimates are the writers' for a quiet machine, guesses until a full run has timed them.
    "one-boltty|prove|scripts/one-boltty/gate_one_boltty.py --bin $RUN_DIR/bin$extra_one_boltty|~15"
    "sessions-p1|prove|scripts/sessions/gate_sessions_p1.py --app $BOLTTY_BIN --server $SERVER --manual-ok$extra_sessions_p1|~70"
    "sessions-p2a|prove|scripts/sessions/gate_sessions_p2a.py --app $BOLTTY_BIN --server $SERVER --cli $CLI --manual-ok|~60"
    "sessions-p2b|prove|scripts/sessions/gate_sessions_p2b.py --app $BOLTTY_BIN --server $SERVER --cli $CLI|~40"
    "handover|prove|scripts/sessions/gate_handover.py --app $BOLTTY_BIN --server $SERVER --cli $CLI --manual-ok --limits$extra_handover|~55"
    "restore|prove|scripts/sessions/gate_restore.py --server $SERVER --cli $CLI --app $BOLTTY_BIN --handover|~60"
    "quiet-server|prove|scripts/sessions/gate_quiet_server.py --server $SERVER|~2"
    "keyring-start|prove|scripts/sessions/gate_keyring_start.py --server $SERVER --app $BOLTTY_BIN|~5"
    "wake|prove|scripts/terminal-pane/gate_wake.py --app $BOLTTY_BIN|~5"
    "history-rows|prove|scripts/terminal-pane/gate_history_rows.py --bin $RUN_DIR/bin --old $OLD_265|~15"
    "driver-pane|prove|scripts/instances/gate_driver_pane.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_265 --manual-ok|~10"
    "driver-asks|prove|scripts/instances/gate_driver_asks.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_265 --manual-ok|~10"
    "remote-history|prove|scripts/remote/gate_remote_history.py --app $BOLTTY_BIN --old-server $OLD_265/boltty-server|~10"
    "hostile-host|prove|scripts/remote/gate_hostile_host.py --app $BOLTTY_BIN|~5"
    "tab-real-shell|prove|scripts/terminal-pane/gate_tab_real_shell.py --app $BOLTTY_BIN|~3"
    "popup-escape|prove|scripts/editor/gate_popup_escape.py --app $BOLTTY_BIN|~10"
    "terminal-editor|prove|scripts/editor/gate_terminal_editor.py --cli $CLI|~10"
    "attach-keys|prove|scripts/instances/gate_attach_keys.py --app $BOLTTY_BIN --bin $RUN_DIR/bin|~10"
    "attach-update|prove|scripts/instances/gate_attach_update.py --app $BOLTTY_BIN --bin $RUN_DIR/bin|~10"
    "open-windows|prove|scripts/instances/gate_open_windows.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_267|~10"
    "release-update|prove|scripts/instances/gate_release_update.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_267 --manual-ok|~5"
    "run-results|prove|scripts/instances/gate_run_results.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_267 --manual-ok|~10"
    "runs-handover|prove|scripts/instances/gate_runs_handover.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_267 --manual-ok|~10"
    "session-facts|prove|scripts/instances/gate_session_facts.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_267 --manual-ok|~10"
    "session-size|prove|scripts/instances/gate_session_size.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --old-bin $OLD_267 --manual-ok|~10"
    "update-gap|prove|scripts/instances/gate_update_gap.py --app $BOLTTY_BIN --bin $RUN_DIR/bin|~10"
    "update-keys|prove|scripts/instances/gate_update_keys.py --app $BOLTTY_BIN --bin $RUN_DIR/bin|~10"
    "update-runs|prove|scripts/instances/gate_update_runs.py --app $BOLTTY_BIN --bin $RUN_DIR/bin --manual-ok|~10"
    "program-resume|prove|scripts/sessions/gate_program_resume.py --server $SERVER --old-server $OLD_267/boltty-server|~10"
    "restore-agents|prove|scripts/sessions/gate_restore_agents.py --server $SERVER --old-server $OLD_267/boltty-server|~10"
    "restore-settings|prove|scripts/settings/gate_restore_settings.py --app $BOLTTY_BIN|~10"
    "kept-output|prove|scripts/sessions/gate_kept_output.py --server $SERVER --old-server $OLD_267/boltty-server|~20"
    "finished-output|prove|scripts/sessions/gate_finished_output.py --server $SERVER --old-server $OLD_267/boltty-server|~40"
    "kept-settings|prove|scripts/settings/gate_kept_settings.py --app $BOLTTY_BIN|~10"
    "saved-recall|prove|scripts/history-panel/gate_saved_recall.py --app $BOLTTY_BIN|~20"
    "top-tabs|prove|scripts/side-tabs/gate_top_tabs.py --app $BOLTTY_BIN|~15"
    "window-frame|suite|scripts/window-chrome/gate_window_frame.py --app $BOLTTY_BIN|~1"
    # No planted faults: builds up to 2.7.2 fail KL2 and KL4.
    "key-lines|suite|scripts/sessions/gate_key_lines.py --server $SERVER|~1"
    "restart-menu|prove|scripts/terminal-pane/gate_restart_menu.py --app $BOLTTY_BIN|~10"
    "card-mouse|prove|scripts/window-chrome/gate_card_mouse.py --app $BOLTTY_BIN|~10"
    "text-fields|prove|scripts/window-chrome/gate_text_fields.py --app $BOLTTY_BIN|~10"
    # No planted faults: a window from before 2.7.2 fails its light themes.
    "chosen-button|suite|scripts/window-chrome/gate_chosen_button.py --app $BOLTTY_BIN|~5"
    "git-bars|prove|scripts/editor/gate_git_bars.py --app $BOLTTY_BIN|~10"
    "one-frame|prove|scripts/terminal-pane/gate_one_frame.py --server $SERVER --old-server $OLD_267/boltty-server|~10"
    "one-frame-window|prove|scripts/terminal-pane/gate_one_frame_window.py --app $BOLTTY_BIN --server $SERVER --old-app $OLD_267/boltty|~10"
    "whole-text|prove|scripts/windows/gate_whole_text.py --app $BOLTTY_BIN|~10"
    "project-move-server|prove|scripts/windows/gate_project_move_server.py --app $BOLTTY_BIN|~3"
    "project-move|prove|scripts/windows/gate_project_move.py --app $BOLTTY_BIN --old-server $OLD_267/boltty-server|~15"
    # The same checks on X11; their faults are proven on Wayland by the step before.
    "groups|prove|scripts/windows/gate_groups.py --app $BOLTTY_BIN --old-server $OLD_267/boltty-server|~3"
    "groups-x11|suite|scripts/windows/gate_groups.py --x11 --app $BOLTTY_BIN --old-server $OLD_267/boltty-server|~3"
    "project-move-x11|suite|scripts/windows/gate_project_move.py --x11 --app $BOLTTY_BIN --old-server $OLD_267/boltty-server|~6"
    "change-reader|prove|scripts/side-tabs/gate_change_reader.py --app $BOLTTY_BIN|~10"
    "ssh-transport|prove|scripts/remote/gate_ssh_transport.py --server $SERVER --cli $CLI --static $RUN_DIR/static$extra_ssh_transport|~35"
    "remote-window|prove|scripts/remote/gate_remote_window.py --app $BOLTTY_BIN --server $SERVER --cli $CLI|~60"
    # A defect gate (T0 to T3) with no planted faults: a plain good run, which takes the gate lock itself.
    "server-term|suite|scripts/terminal-pane/gate_server_term.py --app $BOLTTY_BIN --server $SERVER|~3"
    "side-drag|prove|scripts/side-tabs/gate_side_drag.py --app $BOLTTY_BIN|~40"
    "accounts-page|prove|scripts/accounts/gate_accounts_page.py --app $BOLTTY_BIN|~20"
    "accounts-keys|prove|scripts/accounts/gate_accounts_keys.py --app $BOLTTY_BIN|~20"
    "accounts-signin|prove|scripts/accounts/gate_accounts_signin.py --app $BOLTTY_BIN|~20"
    # This script's own list of steps and its dry run (prove runs, --only, the gate lock).
    "final-steps|prove|scripts/one-boltty/gate_final_steps.py|~1"
    # Every gate that takes --only refuses a name it does not have. Starts nothing.
    "only-names|suite|scripts/gate-only-names.py|~4"
)

# The planted faults of the "prove" gates that have no FAULTS map of their own: "gate:fault" -> the checks that must be
# among its FAIL lines (a fault with none listed must only fail the gate).
declare -A FAULT_CHECKS=(
    ["gate_post_ai_live.py:post-ai-ignored"]="A2 A3"
    ["gate_post_ai_live.py:ai-features-old-label"]="A5 A2 A7"
    ["gate_post_ai_live.py:ai-features-inverted"]="A5 A2"
    ["gate_post_ai_live.py:stale-look-followed"]="A10"
    ["gate_post_ai_live.py:docs-post-ai"]="A8"
    ["gate_post_ai_live.py:source-post-ai"]="A9"
    # The faults of gate_remote_window.py, from its header (BOLTTY_CONTROL_FAULT).
    ["gate_remote_window.py:connect-shortcut"]="W1"
    ["gate_remote_window.py:picker-pattern-hosts"]="W2"
    ["gate_remote_window.py:picker-passes-option"]="W3"
    ["gate_remote_window.py:connect-in-place"]="W4"
    ["gate_remote_window.py:no-host-line"]="W5"
    ["gate_remote_window.py:top-tabs-no-host"]="W6"
    ["gate_remote_window.py:files-on-remote"]="W7"
    ["gate_remote_window.py:answer-shown"]="W8"
    ["gate_remote_window.py:cancel-leaves-ssh"]="W9"
    ["gate_remote_window.py:lost-not-dimmed"]="W10"
    ["gate_remote_window.py:keys-kept-while-down"]="W11"
    ["gate_remote_window.py:retry-every-second"]="W12"
    ["gate_remote_window.py:back-not-undimmed"]="W13"
    ["gate_remote_window.py:restart-said-same"]="W14"
    ["gate_remote_window.py:retry-asks"]="W15"
    ["gate_remote_window.py:close-asks"]="W16"
    ["gate_remote_window.py:disconnect-stops-server"]="W17"
    ["gate_remote_window.py:stop-default-stop"]="W18"
    ["gate_remote_window.py:missing-said-generic"]="W19"
    ["gate_remote_window.py:connect-cli-line-only"]="W20"
    ["gate_remote_window.py:connect-cli-window-headless"]="W20"
    ["gate_remote_window.py:session-ignored"]="W21"
    ["gate_remote_window.py:connect-help-after-host"]="W21"
    ["gate_remote_window.py:connect-session-dash"]="W21"
    ["gate_remote_window.py:newer-talks"]="W22"
    ["gate_remote_window.py:older-not-said"]="W23"
    ["gate_remote_window.py:connect-cli-ignores-window-exit"]="W24"
)

# faults_of GATE: the gate's FAULTS map, read from its source without running it, one "fault check..." line each (checks
# sorted). The map is a literal dict whose values are a check or a list, tuple or set of checks, and may spread other
# literal dicts with **NAME; a map that is not literal is read by running the gate's module code.
faults_of() {
    python3 - "$1" <<'EOF'
import ast
import importlib.util
import sys

path = sys.argv[1]
tree = ast.parse(open(path, encoding="utf-8").read())


def assigned(name):
    """The value node of the module-level assignment to `name`, or None."""
    for node in tree.body:
        targets = node.targets if isinstance(node, ast.Assign) else [node.target] if isinstance(node, ast.AnnAssign) else []
        if node is not None and any(isinstance(target, ast.Name) and target.id == name for target in targets):
            return node.value
    return None


def literal_map(node):
    if isinstance(node, ast.Dict):
        found = {}
        for key, value in zip(node.keys, node.values):
            if key is None:
                found.update(literal_map(assigned(value.id)))
            else:
                found[ast.literal_eval(key)] = ast.literal_eval(value)
        return found
    return ast.literal_eval(node)


node = assigned("FAULTS")
try:
    faults = literal_map(node) if node is not None else {}
except (ValueError, AttributeError, TypeError):
    sys.argv = [path]
    spec = importlib.util.spec_from_file_location("gate", path)
    gate = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gate)
    faults = getattr(gate, "FAULTS", {})
for fault, checks in faults.items():
    checks = (checks,) if isinstance(checks, str) else checks
    print(fault, *sorted(checks))
EOF
}

# faults_for GATE: its planted faults, one "fault check..." line each: FAULT_CHECKS, then the FAULTS map; a fault is listed
# once.
faults_for() {
    local gate=$1 base key
    base=$(basename "$gate")
    {
        for key in "${!FAULT_CHECKS[@]}"; do
            if [[ $key == "$base:"* ]]; then echo "${key#*:} ${FAULT_CHECKS[$key]}"; fi
        done | sort
        faults_of "$gate"
    } | awk '!seen[$1]++'
}

# fault_arguments GATE FAULT CHECKS...: the arguments of the run that plants FAULT: --fault, and --only with the checks
# the fault must fail when the gate takes --only, by an argument of its own or by the instance or window gates' shared parser.
fault_arguments() {
    local gate=$1 fault=$2
    shift 2
    local only
    echo -n "--fault $fault"
    if (($# > 0)) && grep -qE -- '"--only"|make_arg_parser\(|make_parser\(' "$gate"; then
        only=$(IFS=,; echo "$*")
        echo -n " --only $only"
    fi
    echo
}

# prove LOG GATE ARGS...: the good run must PASS; every planted fault must FAIL with its checks among the FAIL lines.
prove() {
    local log=$1 gate=$2
    shift 2
    echo "== good run" >>"$log"
    if ! BOLTTY_GATE_LOCK_HELD=1 flock "$GATE_LOCK" python3 "$gate" "$@" >>"$log" 2>&1; then
        echo "FAIL: the good run did not pass" >>"$log"
        return 1
    fi
    local caught=0 total=0 fault checks out check missing status fault_args
    local -a fault_words
    while read -r fault checks; do
        [[ -n $fault ]] || continue
        total=$((total + 1))
        echo "== fault $fault (checks: ${checks:-any})" >>"$log"
        # shellcheck disable=SC2086 # checks is a list of words
        fault_args=$(fault_arguments "$gate" "$fault" $checks)
        read -r -a fault_words <<<"$fault_args"
        out=$(BOLTTY_GATE_LOCK_HELD=1 flock "$GATE_LOCK" python3 "$gate" "$@" "${fault_words[@]}" 2>&1) && status=0 || status=$?
        echo "$out" >>"$log"
        missing=""
        for check in $checks; do
            grep -q "^FAIL ${check}[ :]" <<<"$out" || missing+=" $check"
        done
        if ((status != 0)) && [[ -z $missing ]]; then
            caught=$((caught + 1))
            echo "CAUGHT: $fault" >>"$log"
        else
            echo "FAIL: planted fault $fault not caught (exit $status, checks not failed:${missing:- none})" >>"$log"
        fi
    done < <(faults_for "$gate")
    echo "$caught of $total planted faults caught" >>"$log"
    ((caught == total))
}

# list_steps: what a run would do, without doing any of it (--dry-run).
list_steps() {
    local entry name kind command estimate fault checks
    local -a args
    echo "RUN_DIR $RUN_DIR"
    for entry in "${STEPS[@]}"; do
        IFS='|' read -r name kind command estimate <<<"$entry"
        echo "step $name ($kind, estimate $estimate min)"
        if [[ $kind != prove ]]; then
            echo "  run: $command"
            continue
        fi
        read -r -a args <<<"$command"
        echo "  good: ${args[*]}"
        while read -r fault checks; do
            [[ -n $fault ]] || continue
            # shellcheck disable=SC2086 # checks is a list of words
            echo "  fault $fault: ${args[*]} $(fault_arguments "${args[0]}" "$fault" $checks)"
        done < <(faults_for "${args[0]}")
    done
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

((!SOURCED)) || return 0
if ((DRY_RUN)); then
    list_steps
    exit 0
fi
prepare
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
