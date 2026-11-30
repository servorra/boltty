#!/usr/bin/env bash
# AI help gate (ai-help-plan.md): every AI help gate, with the fake model server only (no model, no network, no
# keyring of the user's), then the window, floating, Settings and agent view gates, which must still pass. One "ok:",
# "CAUGHT:" or "FAIL:" line per step, then "PASS: ..." or "FAIL: ..." with the time taken; exit 0 only on PASS.
#
#   G0 scripts/ai-help/check_fake_model.py       the fake model server and the kit
#   M  scripts/ai-help/gate_model_client.py      crates/boltty-model, through its model_probe example
#   V  scripts/ai-help/gate_ai_view.py           boltty-state's ai_help_view, through ai_view_probe
#   C  scripts/ai-help/gate_ai_config.py         config and keys (ai_config_probe and a window)
#   H  scripts/ai-help/gate_ai_help_api.py       the session server's AI help API (H and X checks)
#   A  scripts/ai-help/gate_ai_help.py           Ask in the input, in a real window
#   P  scripts/ai-help/gate_ai_panel.py          the help panel
#   S  scripts/ai-help/gate_ai_settings.py       Settings > AI help
#   M1 scripts/agent-view/gate_record_masked.py  the control record holds no secret
# then gate-window-chrome.sh, gate-floating.sh, gate-settings.sh and gate-agent-view.sh.
#
# --faults runs the gates good first, then every planted fault below on the check it is aimed at (hours; the older
# gates are not run, each has its own --faults). Binaries: BOLTTY_GPUI_BIN (else target/release/boltty-gpui, built with
# control-faults), BOLTTY_MODEL_PROBE, BOLTTY_AI_VIEW_PROBE and BOLTTY_AI_CONFIG_PROBE (else target/release/examples/...);
# all are pinned for the run. scripts/full-gate-lib.sh does the running.
set -euo pipefail
cd "$(dirname "$0")/.."
NAME="AI help"
GATES=(
  "G0:scripts/ai-help/check_fake_model.py:-:-"
  "M:scripts/ai-help/gate_model_client.py:probe=BOLTTY_MODEL_PROBE=target/release/examples/model_probe:-"
  "V:scripts/ai-help/gate_ai_view.py:probe=BOLTTY_AI_VIEW_PROBE=target/release/examples/ai_view_probe:-"
  "C:scripts/ai-help/gate_ai_config.py:app+probe=BOLTTY_AI_CONFIG_PROBE=target/release/examples/ai_config_probe:-"
  "H:scripts/ai-help/gate_ai_help_api.py:app:-"
  "A:scripts/ai-help/gate_ai_help.py:app:-"
  "P:scripts/ai-help/gate_ai_panel.py:app:-"
  "S:scripts/ai-help/gate_ai_settings.py:app:-"
  "M1:scripts/agent-view/gate_record_masked.py:app:-"
)
FAULTS=(
  "scripts/ai-help/check_fake_model.py:log-drops-headers:C1"
  "scripts/ai-help/check_fake_model.py:propose-two-chunks:C2"
  "scripts/ai-help/check_fake_model.py:anthropic-no-message-stop:C3"
  "scripts/ai-help/check_fake_model.py:anthropic-version-optional:C4"
  "scripts/ai-help/check_fake_model.py:control-clean:C5"
  "scripts/ai-help/check_fake_model.py:slow-fast:C6"
  "scripts/ai-help/check_fake_model.py:stall-ends:C7"
  "scripts/ai-help/check_fake_model.py:bad-sse-valid:C8"
  "scripts/ai-help/check_fake_model.py:huge-short:C9"
  "scripts/ai-help/check_fake_model.py:status-200:C10"
  "scripts/ai-help/check_fake_model.py:injected-ignores:C11"
  "scripts/ai-help/check_fake_model.py:models-reversed:C12"
  "scripts/ai-help/check_fake_model.py:disconnect-late:C13"
  "scripts/ai-help/check_fake_model.py:scenario-file-ignored:C14"
  "scripts/ai-help/check_fake_model.py:kit-port-wrong:C15"
  "scripts/ai-help/check_fake_model.py:raw-clean:C16"
  "scripts/ai-help/check_fake_model.py:tls-off:C17"
  "scripts/ai-help/gate_model_client.py:model-drop-last-chunk:M1"
  "scripts/ai-help/gate_model_client.py:anthropic-no-version:M2"
  "scripts/ai-help/gate_model_client.py:model-retry-forever:M3"
  "scripts/ai-help/gate_model_client.py:model-no-idle-timeout:M4"
  "scripts/ai-help/gate_model_client.py:model-panic-on-bad-sse:M5"
  "scripts/ai-help/gate_model_client.py:model-no-cap:M6"
  "scripts/ai-help/gate_model_client.py:model-ignore-status:M7"
  "scripts/ai-help/gate_model_client.py:model-cancel-noop:M8"
  "scripts/ai-help/gate_model_client.py:boltty-model:M9"
  "scripts/ai-help/gate_model_client.py:gpl-lock:M9"
  "scripts/ai-help/gate_model_client.py:model-no-header-limit:M10"
  "scripts/ai-help/gate_model_client.py:model-lax-chunks:M11"
  "scripts/ai-help/gate_model_client.py:model-length-wraps:M12"
  "scripts/ai-help/gate_model_client.py:model-close-delimited-refused:M13"
  "scripts/ai-help/gate_model_client.py:cloud-plain-http-allowed:M14"
  "scripts/ai-help/gate_model_client.py:tls-accept-any:M15"
  "scripts/ai-help/gate_ai_view.py:parse-keeps-tag:V1"
  "scripts/ai-help/gate_ai_view.py:parse-prose-as-command:V2"
  "scripts/ai-help/gate_ai_view.py:parse-joins-lines:V3"
  "scripts/ai-help/gate_ai_view.py:parse-strips-esc:V4"
  "scripts/ai-help/gate_ai_view.py:parse-coding-as-prose:V5"
  "scripts/ai-help/gate_ai_view.py:view-postai-shows-ask:V6"
  "scripts/ai-help/gate_ai_view.py:boltty-state:V7"
  "scripts/ai-help/gate_ai_view.py:parse-no-length-limit:V8"
  "scripts/ai-help/gate_ai_config.py:config-unknown-model-ok:C1"
  "scripts/ai-help/gate_ai_config.py:config-accepts-key:C2"
  "scripts/ai-help/gate_ai_config.py:key-not-read:K1"
  "scripts/ai-help/gate_ai_config.py:key-any-endpoint:K2"
  "scripts/ai-help/gate_ai_config.py:nokeyring-crash:K3"
  "scripts/ai-help/gate_ai_config.py:key-in-error:K4"
  "scripts/ai-help/gate_ai_config.py:key-not-registered:K5"
  "scripts/ai-help/gate_ai_help_api.py:ai-any-client:H1"
  "scripts/ai-help/gate_ai_help_api.py:ai-update-to-agents:H2"
  "scripts/ai-help/gate_ai_help_api.py:postai-ask:H3"
  "scripts/ai-help/gate_ai_help_api.py:postai-live-keeps-stream:H4"
  "scripts/ai-help/gate_ai_help_api.py:ai-context-unmasked:H5"
  "scripts/ai-help/gate_ai_help_api.py:ai-block-unmasked:H6"
  "scripts/ai-help/gate_ai_help_api.py:context-off-by-one:H7"
  "scripts/ai-help/gate_ai_help_api.py:conversation-per-feature:H8"
  "scripts/ai-help/gate_ai_help_api.py:stopall-skips-ai:H9"
  "scripts/ai-help/gate_ai_help_api.py:ai-dies-with-window:H10"
  "scripts/ai-help/gate_ai_help_api.py:key-in-context:X3"
  "scripts/ai-help/gate_ai_help.py:ask-segment-missing:A1"
  "scripts/ai-help/gate_ai_help.py:ask-runs-command:A2"
  "scripts/ai-help/gate_ai_help.py:ask-esc-loses-question:A3"
  "scripts/ai-help/gate_ai_help.py:ask-esc-keeps-stream:A4"
  "scripts/ai-help/gate_ai_help.py:ask-error-clears-question:A5"
  "scripts/ai-help/gate_ai_help.py:coding-starts-agent:A6"
  "scripts/ai-help/gate_ai_help.py:ask-puts-prose:A7"
  "scripts/ai-help/gate_ai_help.py:ask-chip-out-of-tab-order:A8"
  "scripts/ai-help/gate_ai_help.py:postai-ask-segment:A9"
  "scripts/ai-help/gate_ai_help.py:panel-runs-card:X2"
  "scripts/ai-help/gate_ai_help.py:input-scrolls-command:X4"
  "scripts/ai-help/gate_ai_help.py:postai-calls-model:X7"
  "scripts/ai-help/gate_ai_panel.py:help-panel-260:P1"
  "scripts/ai-help/gate_ai_panel.py:panel-window-wide:P2"
  "scripts/ai-help/gate_ai_panel.py:help-run-button:P3"
  "scripts/ai-help/gate_ai_panel.py:put-in-input-runs:P4"
  "scripts/ai-help/gate_ai_panel.py:sent-line-missing:P5"
  "scripts/ai-help/gate_ai_panel.py:ask-about-unattached:P6"
  "scripts/ai-help/gate_ai_panel.py:ask-about-failed-only:P6b"
  "scripts/ai-help/gate_ai_panel.py:help-raw-control-bytes:P7"
  "scripts/ai-help/gate_ai_panel.py:help-card-out-of-tab-order:P8"
  "scripts/ai-help/gate_ai_panel.py:postai-shows-help:P9"
  "scripts/ai-help/gate_ai_panel.py:help-fence-lines:P10"
  "scripts/ai-help/gate_ai_panel.py:cards-after-prose:P10"
  "scripts/ai-help/gate_ai_settings.py:ai-field-120:S1"
  "scripts/ai-help/gate_ai_settings.py:ai-setting-not-written:S2"
  "scripts/ai-help/gate_ai_settings.py:key-field-records-text:S3"
  "scripts/ai-help/gate_ai_settings.py:test-connection-no-list:S4"
  "scripts/ai-help/gate_ai_settings.py:postai-ai-page:S5"
  "scripts/ai-help/gate_ai_settings.py:reset-keeps-value:S6"
  "scripts/ai-help/gate_ai_settings.py:reset-shown-at-default:S6"
  "scripts/ai-help/gate_ai_settings.py:page-reset-clears-models:S7"
  "scripts/ai-help/gate_ai_settings.py:timeout-ignores-config:S8"
  "scripts/agent-view/gate_record_masked.py:record-unmasked:M1"
)
NO_ONLY=(scripts/agent-view/gate_record_masked.py)
OLDER=(scripts/gate-window-chrome.sh scripts/gate-floating.sh scripts/gate-settings.sh scripts/gate-agent-view.sh)
# shellcheck source=scripts/full-gate-lib.sh
source scripts/full-gate-lib.sh
full_gate_main "$@"
