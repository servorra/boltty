#!/usr/bin/env bash
# Editor gate (editor-plan.md 12 and 13): every gate of the code editor and the work around it, then the window,
# floating, Settings and agent view gates, which must still pass. One "ok:", "CAUGHT:" or "FAIL:" line per step, then
# "PASS: ..." or "FAIL: ..." with the time taken; exit 0 only on PASS.
#
#   D   scripts/editor/gate_document.py          the Document on ropey (cargo tests)
#   E   scripts/editor/gate_editing.py           boltty-editor's editing model (cargo tests)
#   S   scripts/editor/gate_syntax.py            Tree-sitter: grammars, parsing off the window thread, folds, indent
#   L0  scripts/editor/check_fake_lsp.py         the fake language server
#   L   scripts/editor/gate_lsp.py               boltty-lsp (cargo tests against the fake)
#   W   scripts/editor/gate_pane.py              the editor pane in a real window (W3 is a speed check)
#   T   scripts/editor/gate_tabs.py              editor tabs and path:line
#   G   scripts/editor/gate_git.py               git marks and the Files tree's status
#   G7  scripts/editor/gate_git_ticks.py         the git ticks in the marks column
#   R   scripts/editor/gate_review.py            reviewing an agent's change
#   K   scripts/editor/gate_lsp_pane.py          the language server in the pane (K6 and K7 are speed checks)
#   C   scripts/editor/gate_config.py            the editor's config keys and Settings > Editor's server rows
#   J   scripts/side-tabs/gate_projects.py       grouping per project
#   SP  scripts/side-tabs/gate_side_panels.py    the side panels on either side
#   N1  scripts/agent-view/gate_agent_events.py  agent events on the session server
#   N2  scripts/agent-view/gate_agent_cards.py   agent cards and desktop notifications
#   F   scripts/terminal-pane/gate_font_fallback.py  font fallback and the bundled symbols
#   FL  scripts/terminal-pane/gate_coding_fonts.py   the bundled coding fonts and ligatures
#   CL  scripts/agent-view/gate_connection_limits.py the session server's connection limits
# then gate-window-chrome.sh, gate-floating.sh, gate-settings.sh and gate-agent-view.sh.
#
# --faults runs the gates good first, then every planted fault below on the check it is aimed at (hours; the older
# gates are not run, each has its own --faults). The binary is BOLTTY_GPUI_BIN (else target/release/boltty-gpui, built
# with control-faults), pinned for the run; the cargo-test gates build their own tests. Speed gates wait for a quiet
# machine first (BOLTTY_QUIET_LOAD per CPU, at most BOLTTY_QUIET_WAIT_S). scripts/full-gate-lib.sh does the running.
set -euo pipefail
cd "$(dirname "$0")/.."
NAME="editor"
GATES=(
  "D:scripts/editor/gate_document.py:-:-"
  "E:scripts/editor/gate_editing.py:-:-"
  "S:scripts/editor/gate_syntax.py:-:-"
  "L0:scripts/editor/check_fake_lsp.py:-:-"
  "L:scripts/editor/gate_lsp.py:-:-"
  "W:scripts/editor/gate_pane.py:app:speed"
  "T:scripts/editor/gate_tabs.py:app:-"
  "G:scripts/editor/gate_git.py:app:-"
  "G7:scripts/editor/gate_git_ticks.py:app:-"
  "R:scripts/editor/gate_review.py:app:-"
  "K:scripts/editor/gate_lsp_pane.py:app:speed"
  "C:scripts/editor/gate_config.py:app:-"
  "J:scripts/side-tabs/gate_projects.py:app:-"
  "SP:scripts/side-tabs/gate_side_panels.py:app:-"
  "N1:scripts/agent-view/gate_agent_events.py:app:-"
  "N2:scripts/agent-view/gate_agent_cards.py:app:-"
  "F:scripts/terminal-pane/gate_font_fallback.py:app:-"
  "FL:scripts/terminal-pane/gate_coding_fonts.py:app:-"
  "CL:scripts/agent-view/gate_connection_limits.py:app:-"
)
FAULTS=(
  "scripts/editor/gate_document.py:editor-save:D1"
  "scripts/editor/gate_document.py:doc-reflatten:D2"
  "scripts/editor/gate_document.py:disk-keeps-copy:D3"
  "scripts/editor/gate_document.py:point-counts-cr:D4"
  "scripts/editor/gate_document.py:hash-ignored:D5"
  "scripts/editor/gate_document.py:binary-opened:D6"
  "scripts/editor/gate_editing.py:multi-two-steps:E1"
  "scripts/editor/gate_editing.py:column-skips-short:E2"
  "scripts/editor/gate_editing.py:undo-per-key:E3"
  "scripts/editor/gate_editing.py:move-loses-last:E4"
  "scripts/editor/gate_editing.py:comment-col0:E5"
  "scripts/editor/gate_editing.py:find-case-ignored:E6"
  "scripts/editor/gate_editing.py:regex-panics:E7"
  "scripts/editor/gate_editing.py:pair-always:E8"
  "scripts/editor/gate_editing.py:newline-lf:E9"
  "scripts/editor/gate_editing.py:paste-joins:E10"
  "scripts/editor/gate_syntax.py:q3-edit:S1"
  "scripts/editor/gate_syntax.py:grammar-missing-kotlin:S2"
  "scripts/editor/gate_syntax.py:parse-on-window:S3"
  "scripts/editor/gate_syntax.py:limit-off:S4"
  "scripts/editor/gate_syntax.py:no-cancel:S5"
  "scripts/editor/gate_syntax.py:fold-off-by-one:S6"
  "scripts/editor/gate_syntax.py:indent-none:S7"
  "scripts/editor/gate_syntax.py:outline-drops-impl:S8"
  "scripts/editor/gate_syntax.py:grow-skips:S9"
  "scripts/editor/check_fake_lsp.py:log-drops-in:F1"
  "scripts/editor/check_fake_lsp.py:ignore-cancel:F4"
  "scripts/editor/check_fake_lsp.py:fixable-stale:F12"
  "scripts/editor/gate_lsp.py:lsp-no-encoding:L1"
  "scripts/editor/gate_lsp.py:lsp-via-shell:L2"
  "scripts/editor/gate_lsp.py:lsp-drop-last-item:L3"
  "scripts/editor/gate_lsp.py:lsp-full-sync:L4"
  "scripts/editor/gate_lsp.py:lsp-bytes-as-utf16:L5"
  "scripts/editor/gate_lsp.py:lsp-restart-forever:L6"
  "scripts/editor/gate_lsp.py:lsp-no-cancel:L7"
  "scripts/editor/gate_lsp.py:lsp-trust-length:L8"
  "scripts/editor/gate_lsp.py:lsp-no-cap:L9"
  "scripts/editor/gate_lsp.py:lsp-keep-all:L10"
  "scripts/editor/gate_lsp.py:lsp-leak:L11"
  "scripts/editor/gate_lsp.py:lsp-tokio:L12"
  "scripts/editor/gate_pane.py:save-not-written:W1"
  "scripts/editor/gate_pane.py:marker-stays:W1"
  "scripts/editor/gate_pane.py:close-drops-pending:W1"
  "scripts/editor/gate_pane.py:gutter-short:W2"
  "scripts/editor/gate_pane.py:editor-full-relayout:W3"
  "scripts/editor/gate_pane.py:escapes-raw:W4"
  "scripts/editor/gate_pane.py:ime-stub:W5"
  "scripts/editor/gate_pane.py:binary-opened:W6"
  "scripts/editor/gate_pane.py:blink-redraws-all:W7"
  "scripts/editor/gate_pane.py:comments-old-grey:W8"
  "scripts/editor/gate_tabs.py:path-click-no-ctrl:T1"
  "scripts/editor/gate_tabs.py:path-cwd-guess:T2"
  "scripts/editor/gate_tabs.py:preview-never:T3"
  "scripts/editor/gate_tabs.py:close-drops-pending:T4"
  "scripts/editor/gate_tabs.py:outside-writable:T5"
  "scripts/editor/gate_git.py:diff-off-by-one:G1"
  "scripts/editor/gate_git.py:revert-whole-file:G2"
  "scripts/editor/gate_git.py:blob-converted:G3"
  "scripts/editor/gate_git.py:status-ignores-index:G4"
  "scripts/editor/gate_git.py:gix-network:G6"
  "scripts/editor/gate_git.py:git-runs-config:A8"
  "scripts/editor/gate_git_ticks.py:git-ticks-missing:G7"
  "scripts/editor/gate_review.py:hunk-band-missing:R1"
  "scripts/editor/gate_review.py:review-not-offered:R2"
  "scripts/editor/gate_review.py:enter-in-text-accepts:R3"
  "scripts/editor/gate_review.py:reject-writes-disk:R4"
  "scripts/editor/gate_review.py:stale-accepts:R5"
  "scripts/editor/gate_review.py:postai-review:R6"
  "scripts/editor/gate_review.py:no-reload:R7"
  "scripts/editor/gate_review.py:save-over-conflict:R8"
  "scripts/editor/gate_lsp_pane.py:completion-unfiltered:K1"
  "scripts/editor/gate_lsp_pane.py:hover-raw-markdown:K2"
  "scripts/editor/gate_lsp_pane.py:diag-off-by-one:K3"
  "scripts/editor/gate_lsp_pane.py:rename-writes-disk:K4"
  "scripts/editor/gate_lsp_pane.py:missing-silent:K5"
  "scripts/editor/gate_lsp_pane.py:notice-every-file:K5"
  "scripts/editor/gate_lsp_pane.py:crash-blocks:K6"
  "scripts/editor/gate_lsp_pane.py:slow-blocks:K7"
  "scripts/editor/gate_lsp_pane.py:format-waits-forever:K8"
  "scripts/editor/gate_lsp_pane.py:definition-peeks:K9"
  "scripts/editor/gate_lsp_pane.py:problems-stale:K10"
  "scripts/editor/gate_lsp_pane.py:quickfix-runs-local:K11"
  "scripts/editor/gate_config.py:command-string-split:C1"
  "scripts/editor/gate_config.py:settings-row-lies:C2"
  "scripts/side-tabs/gate_projects.py:group-by-name:J1"
  "scripts/side-tabs/gate_projects.py:tree-ignores-project:J2"
  "scripts/side-tabs/gate_projects.py:header-switches-project:J2"
  "scripts/side-tabs/gate_projects.py:switch-first-tab:J3"
  "scripts/side-tabs/gate_projects.py:folded-hides-needs:J4"
  "scripts/side-tabs/gate_projects.py:off-still-filters:J5"
  "scripts/side-tabs/gate_projects.py:label-raw:J6"
  "scripts/side-tabs/gate_projects.py:tab-stuck-in-group:J7"
  "scripts/side-tabs/gate_side_panels.py:tools-left-default:SP1"
  "scripts/side-tabs/gate_side_panels.py:order-ignored:SP2"
  "scripts/side-tabs/gate_side_panels.py:give-way-by-side:SP3"
  "scripts/side-tabs/gate_side_panels.py:order-row-live:SP4"
  "scripts/side-tabs/gate_side_panels.py:side-unchecked:SP5"
  "scripts/agent-view/gate_agent_events.py:no-needs-you-event:E1"
  "scripts/agent-view/gate_agent_events.py:hook-question-no-event:E2"
  "scripts/agent-view/gate_agent_events.py:no-resolved-event:E3"
  "scripts/agent-view/gate_agent_events.py:turn-end-no-event:E4"
  "scripts/agent-view/gate_agent_events.py:exit0-stopped:E5"
  "scripts/agent-view/gate_agent_events.py:tool-pane-no-event:E6"
  "scripts/agent-view/gate_agent_events.py:stopkey-no-event:E7"
  "scripts/agent-view/gate_agent_events.py:event-text-unmasked:E8"
  "scripts/agent-view/gate_agent_events.py:events-any-client:E9"
  "scripts/agent-view/gate_agent_events.py:postai-events:E10"
  "scripts/agent-view/gate_agent_events.py:cursor-repeats:E11"
  "scripts/agent-view/gate_agent_cards.py:card-types-key:N1"
  "scripts/agent-view/gate_agent_cards.py:card-hook-keys:N2"
  "scripts/agent-view/gate_agent_cards.py:done-sticks:N3"
  "scripts/agent-view/gate_agent_cards.py:exit0-stopped:N3"
  "scripts/agent-view/gate_agent_cards.py:cards-uncapped:N3b"
  "scripts/agent-view/gate_agent_cards.py:card-orphan:N4"
  "scripts/agent-view/gate_agent_cards.py:card-steals-enter:N5"
  "scripts/agent-view/gate_agent_cards.py:desktop-when-focused:N6"
  "scripts/agent-view/gate_agent_cards.py:desktop-actions:N6"
  "scripts/agent-view/gate_agent_cards.py:markup-raw:N7"
  "scripts/agent-view/gate_agent_cards.py:card-unmasked:N8"
  "scripts/agent-view/gate_agent_cards.py:no-rate:N9"
  "scripts/agent-view/gate_agent_cards.py:setting-ignored:N10"
  "scripts/agent-view/gate_agent_cards.py:postai-cards:N11"
  "scripts/agent-view/gate_agent_cards.py:card-for-focused-pane:N13"
  "scripts/terminal-pane/gate_font_fallback.py:bundled-symbols-dropped:F1"
  "scripts/terminal-pane/gate_font_fallback.py:fallback-unscaled:F2"
  "scripts/terminal-pane/gate_font_fallback.py:fallback-as-primary:F3"
  "scripts/terminal-pane/gate_font_fallback.py:default-ignores-fontconfig:F4"
  "scripts/terminal-pane/gate_font_fallback.py:missing-font-no-fallback:F5"
  "scripts/terminal-pane/gate_font_fallback.py:no-glyph-fallback:F6"
  "scripts/terminal-pane/gate_font_fallback.py:notice-stale-hash:F7"
  "scripts/terminal-pane/gate_coding_fonts.py:coding-font-dropped:T1"
  "scripts/terminal-pane/gate_coding_fonts.py:notice-stale-hash:T2"
  "scripts/terminal-pane/gate_coding_fonts.py:ligatures-always:T3"
  "scripts/terminal-pane/gate_coding_fonts.py:ligatures-never:T4"
  "scripts/terminal-pane/gate_coding_fonts.py:ligature-cursor-cluster:T5"
  "scripts/terminal-pane/gate_coding_fonts.py:ligature-selection-cluster:T6"
  "scripts/terminal-pane/gate_coding_fonts.py:ligatures-default-on:T7"
  "scripts/agent-view/gate_connection_limits.py:owners-count-as-agents:C1"
)
NO_ONLY=(scripts/editor/gate_git_ticks.py scripts/agent-view/gate_connection_limits.py)
OLDER=(scripts/gate-window-chrome.sh scripts/gate-floating.sh scripts/gate-settings.sh scripts/gate-agent-view.sh)
# shellcheck source=scripts/full-gate-lib.sh
source scripts/full-gate-lib.sh
full_gate_main "$@"
