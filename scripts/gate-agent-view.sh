#!/usr/bin/env bash
# Agent view gate (plan S8): every gate of the agent view, on the fake ACP agent only (no model, no network), then the
# window gates the agent view must leave passing. Prints one "ok:", "CAUGHT:" or "FAIL:" line per step, then one
# "PASS: ..." or "FAIL: ..." line. Exit status 0 only on PASS.
#
#   G0 scripts/agent-view/check_fake_agent.py      the fake agent itself
#   S1 scripts/agent-view/gate_acp_client.py       crates/boltty-acp, through its acp_probe example (licences, A8)
#   S2 scripts/agent-view/gate_agent_server.py     the session server's agents and API
#   S3 scripts/agent-view/gate_agent_model.py      boltty-state's agent_view, through its agent_view_dump example
#   S4 scripts/agent-view/gate_agent_view.py       the Blocks view, with the controls gate on its controls (B2) and
#                                                   the mockup's sizes (B1)
#   S5 scripts/agent-view/gate_agent_input.py      the input's Agent mode
#   S6 scripts/agent-view/gate_agent_tabs.py       side tab, status line, tools panel
#   S7 scripts/agent-view/gate_agent_fallback.py   the strip and question bar for agents without ACP
#   Y46 scripts/agent-view/gate_agent_settings.py  Settings > Agents: each tool's ACP command and adapter hint
# then gate-window-chrome.sh (the design and controls gates on the main window), gate-floating.sh and
# gate-settings.sh, which must still pass. Post-AI mode is checked in every step that has agents: P1 and P8, B6, I5,
# T9, F4 (the design and controls gates have no Post-AI screen of their own).
#
# --faults runs the same agent-view gates good first (each must pass), then every planted fault in FAULTS below, each
#   alone on the check it is aimed at: a fault counts as CAUGHT when its run exits non-zero with "FAIL <check> " in
#   its output. The window and server faults need a boltty-gpui built with `--features control-faults`, S1's need
#   acp_probe built with `--features faults`; the fake agent's faults and S3's need nothing more. The older window
#   gates are not run in --faults (each has its own --faults).
#
# Nothing is built here. The binaries are absolute paths: BOLTTY_GPUI_BIN (else target/release/boltty-gpui),
# BOLTTY_ACP_PROBE (else target/release/examples/acp_probe) and BOLTTY_AGENT_VIEW_DUMP (else
# target/release/examples/agent_view_dump); a missing one is a FAIL naming the command that builds it. Every step that
# starts a window or a server takes the gate lock (BOLTTY_GATE_LOCK, else boltty-gate.lock in BOLTTY_GATE_TMP or
# TMPDIR) for its own run only, so the older gates, which take it themselves, never wait on this script.
set -euo pipefail
cd "$(dirname "$0")/.."

DIR=scripts/agent-view
GATE_TMP=${BOLTTY_GATE_TMP:-${TMPDIR:-/tmp}}
GATE_LOCK=${BOLTTY_GATE_LOCK:-$GATE_TMP/boltty-gate.lock}
binary=$(realpath -m "${BOLTTY_GPUI_BIN:-target/release/boltty-gpui}")
probe=$(realpath -m "${BOLTTY_ACP_PROBE:-target/release/examples/acp_probe}")
model=$(realpath -m "${BOLTTY_AGENT_VIEW_DUMP:-target/release/examples/agent_view_dump}")

# step:gate:window: every agent-view gate in plan order; window is "lock" for a gate that starts a window or a server.
GATES=(
  "G0:check_fake_agent.py:-"
  "S1:gate_acp_client.py:-"
  "S2:gate_agent_server.py:lock"
  "S3:gate_agent_model.py:-"
  "S4:gate_agent_view.py:lock"
  "S5:gate_agent_input.py:lock"
  "S6:gate_agent_tabs.py:lock"
  "S7:gate_agent_fallback.py:lock"
  "Y46:gate_agent_settings.py:lock"
)
# gate:fault:check: a planted fault, its gate, and the check that must fail because of it.
FAULTS=(
  "check_fake_agent.py:log-drops-in:C1"
  "check_fake_agent.py:turn-short:C2"
  "check_fake_agent.py:diff-miscounted:C3"
  "check_fake_agent.py:ask-run-wrong-command:C4"
  "check_fake_agent.py:slow-fast:C5"
  "check_fake_agent.py:ignore-cancel:C6"
  "check_fake_agent.py:flood-short:C7"
  "check_fake_agent.py:big-diff-4999:C8"
  "check_fake_agent.py:ansi-clean:C9"
  "check_fake_agent.py:crash-exit-0:C10"
  "check_fake_agent.py:bad-json-valid:C11"
  "check_fake_agent.py:fs-reads-itself:C12"
  "check_fake_agent.py:echo-wrong:C13"
  "gate_acp_client.py:acp-drop-tool-update:A1"
  "gate_acp_client.py:acp-offer-fs:A2"
  "gate_acp_client.py:acp-serve-fs:A3"
  "gate_acp_client.py:acp-panic-on-bad-line:A4"
  "gate_acp_client.py:acp-keep-pending-after-exit:A5"
  "gate_acp_client.py:acp-cancel-noop:A6"
  "gate_acp_client.py:boltty-acp:A7"
  "gate_acp_client.py:gpl-lock:A8"
  "gate_agent_server.py:postai-start-agent:P1"
  "gate_agent_server.py:answer-any-client:P2"
  "gate_agent_server.py:approval-auto-allow:P3"
  "gate_agent_server.py:acp-context-unmasked:P4"
  "gate_agent_server.py:transcript-unmasked-for-agents:P5"
  "gate_agent_server.py:stopall-skips-acp:P6"
  "gate_agent_server.py:agent-dies-with-window:P7"
  "gate_agent_server.py:postai-live-keeps-agent:P8"
  "gate_agent_server.py:no-agent-update-event:P9"
  "gate_agent_model.py:view-tools-open:V1"
  "gate_agent_model.py:view-diff-uncut:V2"
  "gate_agent_model.py:view-raw-control-bytes:V3"
  "gate_agent_model.py:view-postai-rows:V4"
  "gate_agent_model.py:engine-gpui:V5"
  "gate_agent_view.py:agent-strip-39:B1"
  "gate_agent_view.py:agent-card-out-of-tab-order:B2"
  "gate_agent_view.py:approval-on-focus:B3"
  "gate_agent_view.py:card-steals-focus:B4"
  "gate_agent_view.py:queued-prompt-sent-at-once:B4"
  "gate_agent_view.py:tab-dot-shifts:B11"
  "gate_agent_view.py:always-allow-prefix-match:B5"
  "gate_agent_view.py:postai-shows-agent-strip:B6"
  "gate_agent_view.py:terminal-side-empty:B7"
  "gate_agent_view.py:agent-redraw-all-rows:B8"
  "gate_agent_view.py:crash-keeps-card:B9"
  "gate_agent_view.py:shift-enter-sends:B10"
  "gate_agent_view.py:terminal-copy-wrong:B12"
  "gate_agent_view.py:tool-output-raw:B13"
  "gate_agent_input.py:start-in-new-pane:I1"
  "gate_agent_input.py:alt-enter-same-pane:I2"
  "gate_agent_input.py:shell-mode-starts-agent:I3"
  "gate_agent_input.py:picker-unbound:I4"
  "gate_agent_input.py:postai-agent-mode:I5"
  "gate_agent_tabs.py:pending-not-needs-you:T1"
  "gate_agent_tabs.py:turn-not-working:T2"
  "gate_agent_tabs.py:done-stays-unread:T3"
  "gate_agent_tabs.py:crash-not-failed:T4"
  "gate_agent_tabs.py:status-agents-miscounted:T5"
  "gate_agent_tabs.py:changes-miscounted:T6"
  "gate_agent_tabs.py:tools-agent-state-stale:T7"
  "gate_agent_tabs.py:access-switch-noop:T8"
  "gate_agent_tabs.py:postai-tab-state:T9"
  "gate_agent_fallback.py:strip-on-shell:F1"
  "gate_agent_fallback.py:hook-default-allow:F2"
  "gate_agent_fallback.py:bar-types-key:F3"
  "gate_agent_fallback.py:postai-hook-bar:F4"
  "gate_agent_fallback.py:fallback-strip-39:F5"
  "gate_agent_settings.py:agent-row-mode-swapped:E1"
  "gate_agent_settings.py:adapter-install-button:E2"
  "gate_agent_settings.py:acp-command-not-applied:E3"
  "gate_agent_settings.py:acp-command-empty-kept:E4"
  "gate_agent_settings.py:agent-field-out-of-tab-order:E5"
  "gate_agent_settings.py:postai-agent-tool-rows:E6"
)
# Gates without --only run whole for a fault; the check named still has to be the one that fails.
NO_ONLY=(gate_agent_fallback.py)
# Older window gates that must still pass, each taking the gate lock itself.
OLDER=(scripts/gate-window-chrome.sh scripts/gate-floating.sh scripts/gate-settings.sh)

failed=0
ok() { echo "ok: $*"; }
fail() {
  echo "FAIL: $*"
  failed=1
}

# The arguments that point gate $1 at the binaries under test.
paths_for() {
  case $1 in
    gate_acp_client.py) echo "--probe $probe" ;;
    gate_agent_model.py) echo "--model $model" ;;
    check_fake_agent.py) echo "" ;;
    *) echo "--app $binary" ;;
  esac
}

needs_lock() {
  local entry listed window
  for entry in "${GATES[@]}"; do
    IFS=: read -r _ listed window <<<"$entry"
    [[ $listed == "$1" && $window == lock ]] && return 0
  done
  return 1
}

# run_gate GATE ARGS...: runs one agent-view gate, under the gate lock when it starts a window or a server, with no
# display or session bus of the caller's; sets output and status.
run_gate() {
  local gate=$1
  shift
  local paths
  read -r -a paths <<<"$(paths_for "$gate")"
  status=0
  if needs_lock "$gate"; then
    output=$(env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS flock "$GATE_LOCK" \
      python3 "$DIR/$gate" "${paths[@]}" "$@" 2>&1) || status=$?
  else
    output=$(python3 "$DIR/$gate" "${paths[@]}" "$@" 2>&1) || status=$?
  fi
}

summary() { grep '^FAIL' <<<"$1" | head -n 3 | tr '\n' ';' || true; }

for path in "$binary:cargo build -j 8 --release -p boltty-gpui --features control-faults" \
  "$probe:cargo build -j 8 --release -p boltty-acp --example acp_probe --features faults" \
  "$model:cargo build -j 8 --release -p boltty-state --example agent_view_dump"; do
  file=${path%%:*}
  if [[ -x $file ]]; then ok "binary $file"; else fail "no binary at $file (build it with \`${path#*:}\`)"; fi
done

for entry in "${GATES[@]}"; do
  IFS=: read -r step gate _ <<<"$entry"
  run_gate "$gate"
  if ((status == 0)) && [[ $(tail -n 1 <<<"$output") == PASS ]]; then
    ok "$step $gate: $(grep -c '^PASS ' <<<"$output") checks pass"
  else
    fail "$step $gate (exit $status): $(summary "$output")"
  fi
done

if [[ ${1:-} == --faults ]]; then
  caught=0
  for entry in "${FAULTS[@]}"; do
    IFS=: read -r gate fault check <<<"$entry"
    only=(--only "$check")
    for whole in "${NO_ONLY[@]}"; do [[ $gate == "$whole" ]] && only=(); done
    run_gate "$gate" --fault "$fault" "${only[@]}"
    if ((status != 0)) && grep -q "^FAIL $check " <<<"$output"; then
      echo "CAUGHT: $fault by $check ($gate)"
      caught=$((caught + 1))
    else
      fail "planted fault $fault was not caught by $check in $gate (exit $status): $(summary "$output")"
    fi
  done
  if ((failed == 0 && caught == ${#FAULTS[@]})); then
    echo "PASS: agent view gates pass and catch all $caught planted faults"
    exit 0
  fi
  echo "FAIL: agent view gates caught $caught of ${#FAULTS[@]} planted faults"
  exit 1
fi

for gate in "${OLDER[@]}"; do
  status=0
  output=$(BOLTTY_GPUI_BIN=$binary bash "$gate" 2>&1) || status=$?
  if ((status == 0)); then ok "$gate: $(tail -n 1 <<<"$output")"; else fail "$gate (exit $status): $(summary "$output")"; fi
done

if ((failed)); then
  echo "FAIL: agent view"
  exit 1
fi
echo "PASS: agent view"
