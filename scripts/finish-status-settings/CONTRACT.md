# Record contract: the finish of the status line, the theme cards and Accounts & models

`gate_finish_status_settings.py` (checks FB1 to FB9) reads these from the control record (`BOLTTY_CONTROL_RECORD`,
the format of `scripts/window-chrome/RECORD.md`). Boxes are `[x, y, w, h]` in device pixels (the gate's windows run
at scale 1). Faults are planted with `BOLTTY_CONTROL_FAULT=<name>` in a build with the `control-faults` feature.

The gate needs no new environment variable or palette action. Its windows are the AI help kit's `AiWindow` (agent
tools "Fake ACP" and "Fake terminal", no models), one with `post_ai` true, and one with a private keyring and a user
theme file `$XDG_CONFIG_HOME/boltty/themes/gate-long-name.json` (Graphite dark's colours, name "Gate Theme With An
Uncommonly Long Name"). An agent program is a plain connection to the window's socket that sends
`{"v":4,"op":"hello","client_name":"gate-agent"}` and stays open (the server's `look_state` lists it under `agents`).

## Finding 1: one agent item in the status line (FB1, FB2, FB3)

The `status-line` landmark (index 0) gets:

| Field | Type | Meaning |
|---|---|---|
| `items` | list of strings | every item of the line as drawn, left to right ("Session 1", "1 tab", "server up · 0 min", "masking on", ...) |

The line holds one agent item, never two: `Agents: ` and then, joined with ` · ` (U+00B7 with a space each side),
the parts that are not zero of `1 needs you` (`N need you`) and `N working`, then always `N with access`, where N is
the number of agent programs connected to the socket (the count 2.3.0 shows as "N agents"). Examples:
`Agents: 0 with access`, `Agents: 1 with access`, `Agents: 1 working · 0 with access`,
`Agents: 1 needs you · 1 working · 0 with access`. With AI features off (`post_ai`) there is no agent item.

The existing `status-agents` landmark keeps its text (`Agents: 1 working`, absent while none), so the gates that read
it still pass; it marks the part of the one item that counts needs you and working.

Faults: `status-agents-two-items` (the "N agents" item of 2.3.0 is drawn beside the other), `status-access-miscounted`
(the access count also counts the agents running in panes), `status-agents-in-post-ai` (the agent item shows with
AI features off).

## Finding 8: theme card names (FB4, FB5)

Each `theme-card` control (settings screen; existing `label`, `tooltip`, `checked`, `check`, `saved`) gets:

| Field | Type | Meaning |
|---|---|---|
| `name_shown` | string | the name as drawn: the whole name, or cut with "…" (U+2026) at its end |
| `name_lines` | number | how many lines the name takes: always 1 |

The name is one line in a slightly smaller size than 2.3.0's, so every card of a set has the same height. A cut name
shows whole in the card's tooltip on hover. While a tooltip shows, landmark `tooltip` (index 0) has its box and
`text` the words; written absent when it goes.

Faults: `theme-name-wraps` (names wrap to two lines as in 2.3.0), `theme-name-no-ellipsis` (a long name is clipped
with no "…").

## Finding 9: the key field (FB6)

The `provider-key-row` landmark (existing: `provider`, `stored`, `masked`, `own`) gets:

| Field | Type | Meaning |
|---|---|---|
| `text_box` | box | the row's title and description block, at the full width of the card's content |
| `description_lines` | number | lines the description is drawn in |

The key field sits under that text, starting at its left edge, with "Show" and "Save key" at its end on the same
line, "Save key" ending at the text block's right edge; the field stays at least 280 logical px wide. The separate
"Store the key" row is gone (its words are drawn nowhere). Labels stay: field "<Provider> API key", buttons "Show"
(then "Hide" when shown) and "Save key", group `provider:<id>`.

Fault `key-field-beside-text`: the 2.3.0 layout (field beside the text, Show and Save key on a row of their own).

## Finding 10: the system prompt box (FB7, FB8)

The provider's prompt `text-area` (label "System prompt for <Provider>") gets:

| Field | Type | Meaning |
|---|---|---|
| `placeholder` | string | the placeholder drawn while the box is empty, saying what goes there; `""` for none |
| `field_text` | string | the text in the box, lines joined with `\n` (as for fields) |

The empty box is 4 lines high (4 x 18 + 2 x 8 = 88 logical px) and grows a line at a time with its text (6 lines:
124). The placeholder is drawn in the muted colour inside the box.

Faults: `prompt-no-placeholder` (an empty box draws nothing), `prompt-box-fixed` (the box keeps 2.3.0's fixed 124).

## Finding 11: folding a provider card (FB9)

The `provider-card` landmark (existing: `provider`, `state`, `dot`, `open`, `dead`) gets:

| Field | Type | Meaning |
|---|---|---|
| `header` | box | the card's header band (name, subtitle, state, buttons) |

The header holds an `icon-button` chevron in group `provider:<id>`, labelled `Fold <Provider>` while the card is open
and `Unfold <Provider>` while it is folded (pointing down and right, as the side tabs' headers do). No control in the
header is labelled "Hide". "Set up" and "Manage" stay in the folded header as in 2.3.0.

Fault `card-hide-button`: the header keeps 2.3.0's "Hide" button.

Existing gate affected by design: `scripts/accounts/gate_accounts_keys.py` presses the header's "Hide" after "Manage"
to close each card; with this change it presses `Fold <Provider>` instead (the same action under its new label).
