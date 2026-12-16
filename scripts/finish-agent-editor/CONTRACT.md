# Record contract: the finish of the agent view and the editor

`gate_finish_agent_editor.py` (checks FA1 to FA8) reads these from the control record (`BOLTTY_CONTROL_RECORD`, the
format of `scripts/window-chrome/RECORD.md`). Boxes are `[x, y, w, h]` in device pixels; `[0,0,0,0]` means "not
drawn". Every new field is written on every frame the thing is drawn, like the existing fields. Faults are planted
with `BOLTTY_CONTROL_FAULT=<name>` in a build with the `control-faults` feature.

The gate needs no new environment variable, config key or palette action. Its window uses: `new_window_panes` 1,
`restore_layout` false, `tools_panel` on, `command_input` editor, `cursor_blink` off, `animations` false, `post_ai`
false, `theme` dark (Graphite), `tab_style` vertical, `tab_groups` project, `compose_spell_check` false, and one
agent tool with `acp_command`. It starts the agent with the owner API's `agent_tool_set`, `agent_start` and
`agent_prompt`, and opens the compose box with Ctrl+Shift+Enter.

## Finding 7: tool rows in Blocks (FA1)

Each `agent-row` control (main-window screen) gets these fields:

| Field | Type | Meaning |
|---|---|---|
| `tool_kind` | string | the ACP tool call's kind as the agent sent it: `search`, `read`, `edit`, `execute`, ... |
| `icon_name` | string | the name of the icon drawn for that kind; different kinds draw different icons |
| `icon` | box | (existing field) the icon's box, now not null |
| `verb` | string | the verb as drawn ("Searched", "Read", "Edited", "Ran") |
| `verb_box` | box | the verb's text box |
| `target` | string | the target as drawn ("Limiter", "src/routes.rs", "cargo test -j 8") |
| `target_box` | box | the target's text box |
| `target_family` | string | the font family the target is drawn in: the terminal font in use ("JetBrains Mono" by default) |

Look: the verb in `muted_foreground`, the target in `foreground` and the mono face, no box around the row (no side
borders), a hairline between rows.

Fault `tool-rows-boxed`: the rows keep 2.3.0's bordered box.

## Finding 4: one message field (FA2)

No new field. The Blocks message field (`field` "Message <agent>") is the only frame: no ring or box around it. The
gate measures the pixels around the field's recorded box: one border line at most, at the box's own edge.

Fault `message-field-double-ring`: the outer ring of 2.3.0 is drawn around the field again.

## Finding 3: the compose box hides the message field (FA3)

No new field. While the `compose-box` landmark is drawn, the main-window screen lists no `field` whose label starts
"Message "; when the compose box closes (Escape, or its Close button) the field is listed again. The compose box
still sends to the same agent.

Fault `message-field-with-compose`: the field stays while the compose box is open.

## Finding 6: the agent pane's title bar (FA4)

| Landmark | Index | Box | Fields |
|---|---|---|---|
| `agent-switcher` | the pane's reading-order index | the Blocks / Terminal plate (the pill holding both segments) | none |
| `agent-needs-you` | the pane's reading-order index | the "Needs you" chip, its plate included; written absent while the pane does not need you | `text`: "Needs you" |

The Compose button (`button`, group `agent-strip`) is exactly as high as the `agent-switcher` box and centred on it
(within 1 device px). "Needs you" is a chip with a plate of its own (not bare text), no taller than the switcher, at
least 16 logical px high, centred on it, and not a control.

Fault `compose-taller-than-switcher`: Compose keeps its 2.3.0 height.

## Finding 5: change colours in the Changes tool (FA5)

Each `change-file` landmark (existing: `status`, `path`, `file_name`, `text`, `focused`) gets:

| Field | Type | Meaning |
|---|---|---|
| `status_box` | box | the status letter's text box |
| `added_box` | box | the "+N" word's text box; `[0,0,0,0]` when the row draws none |
| `removed_box` | box | the "−N" word's text box; `[0,0,0,0]` when the row draws none |

Colours: the editor gutter's added, removed and changed colours, the terminal palette's ANSI 2, 1 and 4 (Graphite
dark: `#4ec27a`, `#f0716a`, `#5e9cf0`). "+N" is drawn in ANSI 2, "−N" in ANSI 1; the status letter M in ANSI 4, A
and U in ANSI 2, D in ANSI 1. (This picks the one added/removed/changed triple Boltty already draws; the Blocks edit
card's "+N −N" use `ok` and `err`, which the gate does not ask for here.)

Fault `change-colours-plain`: the letter and the counts are drawn as in 2.3.0.

## Finding 2: the editor's review bar text (FA6)

The `editor-review-bar` landmark (existing: `text`, `position`) gets:

| Field | Type | Meaning |
|---|---|---|
| `shown` | string | the bar text as drawn: `text` whole, or cut at the end of a word with "…" (U+2026) after it |
| `text_box` | box | the drawn text's box |
| `position_box` | box | the position words' box as drawn ("1 stale · 1 waiting", "Edit 1 of 2", or their numbers form) |
| `position_shown` | string | the position words as drawn: the whole of `position`, or its numbers form |
| `position_tooltip` | string | the words the position shows on hover: `position` while the numbers form is drawn, else `""` |

When the bar is too narrow for everything, things give way in this order:

1. The position words shrink to their numbers form. Counts keep their numbers and separators ("1 stale · 1
   waiting" is drawn "1 · 1", "1 rejected · 1 stale" is "1 · 1"); "Edit k of N" and "k of N · against HEAD"
   are drawn "k/N". The numbers form has a tooltip with the full words (`position_tooltip`, and a `tooltip` surface
   drawn while the pointer rests on `position_box`). It is used only when the whole words do not fit.
2. Then the text shortens: whole words with "…" (U+2026) after them, never a cut word.
3. The buttons ("Reject all", and "Accept all" or, while a stale edit is listed, "Accept all others" as in 2.3.0)
   never give way: their labels are drawn whole, as wide as in a wide window. The gate's FA6 scenario has a stale
   edit from the start, so it expects "Accept all others" there (corrected 2026-12-14).

The text never runs under the position words or the buttons, and the buttons stay inside the bar. A cut text comes
only with the numbers form.

Expected values in the gate's window (scale 2), with `text` "Coding agent proposed 2 edits in 2 files":

| Position | Window width | `shown` | `position_shown` | `position_tooltip` |
|---|---|---|---|---|
| `1 stale · 1 waiting` | 2600 | `text` | `1 stale · 1 waiting` | `""` |
| `1 stale · 1 waiting` | 1600 | either, by the rules above | either, by the rules above | as above |
| `1 stale · 1 waiting` | 1370 | either, by the rules above | either, by the rules above | as above |
| `1 stale · 1 waiting` | 1100 (editor pane 313 px) | ends with "…" | `1 · 1` | `1 stale · 1 waiting` |
| `1 rejected · 1 stale` | 2600 | `text` | `1 rejected · 1 stale` | `""` |
| `1 rejected · 1 stale` | 1100 | ends with "…" | `1 · 1` | `1 rejected · 1 stale` |

The edit to src/limits.rs is stale from the start (the working tree already holds its new lines). The second
position comes from the first hunk band's Reject button (group `editor-hunk-0`), which rejects the waiting edit to
src/routes.rs; the review stays open on the stale one.

| Fault | What it plants |
|---|---|
| `review-text-mid-word` | the text is cut at the last character that fits, mid-word |
| `review-position-never-shrinks` | the position words are always drawn whole; only the text gives way |
| `review-text-cut-first` | the text is cut first, down to its first word, and the position words shrink only when the text cannot shrink further |
| `review-position-no-tooltip` | the numbers form is drawn with no tooltip (`position_tooltip` `""`, no tooltip on hover) |
| `review-buttons-lose-labels` | the buttons give way with the text: their labels are cut with "…" to fit |

## Finding 13: editor tabs (FA7)

No new field. Every editor `tab` has the same top, height, radius and label inset. The active tab is marked by its
plate only: no border ring around it (its edge pixel is the plate's colour). Inactive tabs have no plate at rest.

Fault `editor-tab-pill-border`: the active tab keeps 2.3.0's ring.

## Finding 14: a block's duration (FA8)

The `meta-text` landmark (existing) gets:

| Field | Type | Meaning |
|---|---|---|
| `text` | string | the meta row's words as drawn, joined by single spaces; `""` when it draws none |

At rest no meta row draws a bare duration ("3 ms"): either the duration shows only while the pointer is on that
block, or it reads "took 3 ms". With the pointer on the last block, its duration is drawn (either form).

Fault `duration-bare`: the bare "N ms" of 2.3.0 is drawn at rest.

## Existing gates

Nothing above renames a control or a landmark; the new fields are additions. The Compose button keeps its label and
group, the message field its label, the tool rows their kind `agent-row`, and `editor-review-bar` its `text`.
