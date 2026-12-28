# The control record

`boltty` writes this record when it starts with the environment variable `BOLTTY_CONTROL_RECORD=<path>`: one JSON
object per line, appended, written only when something changed. `gate-controls.py` and `gate-design-tokens.py` read
it; the G2 window code is built to this file. Without the variable nothing is written.

Units: every box is `[x, y, w, h]` in **device pixels**, whole numbers, measured from the window's top-left corner.
A box is the control's painted outer box including its border; never the box of an inner element. The `hit` box is
the area the pointer really hits, taken from the control's `Hitbox` and converted to device pixels the way painting
converts bounds, never copied from `box`.

## The rule for the window code

`hit` is only worth recording if it is the box that takes the clicks. The control's interactive element (the one with
its click, hover and press handlers) is the element the measuring child lies over, and it fills the wrapper: no margin
or padding around it inside the wrapper. gpui does not let one element read another's hitbox, so the record's `hit` is
the measuring child's own hitbox over the same bounds; handlers on some other, larger or smaller element would make it
a copy of `box` in effect. The gates' pointer probes one device pixel inside and outside each edge test the real
control and are the check on this rule.

## Screen line

Written whenever a screen's controls, focus or keyboard flag change:

```
{"record":"screen","screen":NAME,"scale":S,"focus":ID|null,"keyboard":true|false,
 "popover":null|{"box","opener","opener_id","opener_pane"},"controls":[CONTROL,...]}
```

`screen` is `main-window` or `context-menu` in G2 (G3 and G4 add the others). `keyboard` is true when the focus came
from the keyboard (so the focus ring is drawn). A screen with no controls writes its line with an empty list. `popover`
is null unless a popover is open; `box` is its outer box, `opener` the box of what opened it (a control's box, or a
zero-size box at the pointer for a right-click on a pane), `opener_id` that control's id, `opener_pane` the pane's id
for a right-click on a pane. Each floating screen has its own name (`palette`, `context-menu`, `agent-picker`,
`completion-list`, `find-bar`; the debug build's `test-popover` and `test-popover-corner`), and its line carries the
popover object while it is open.

## Control

| Field | Meaning | gpui-ce source (our copy, branch `boltty`, head 2c9b682a7a) |
|---|---|---|
| `id` | number, stable from frame to frame | the app's own |
| `kind` | `button-small`, `button-bar`, `button`, `button-large`, `icon-button`, `chip`, `tab`, `switch`, `field`, `menu-item`, `list-row`, `palette-row`, `segment`, `slider` (G4), `agent-row` (a tool row of the agent view's Blocks, 30 high as the mockup draws it), `editor-bar-item` (an item of the code editor's bar, 24 high: the minimum hit box, where the editor mockup draws 22), `card-button` (the server card's icon button, 24 high as the Servers mockup draws it, decided 2026-12-17) | the app's own |
| `label` | text, empty when none | the app's own |
| `box` | painted outer box | bounds of an element laid out without a border of its own around the control: `canvas` prepaint bounds (`elements/canvas.rs:10`), already snapped by `LayoutEngine::layout_bounds` (`taffy.rs:630`); multiply by `Window::scale_factor` (`window.rs:3001`) |
| `hit` | box the pointer hits | `Hitbox.bounds` (`window.rs:971`) from `Window::insert_hitbox` (`window.rs:5558`), rounded to device pixels as `Hitbox::contains_at_scale` does (`window.rs:995`) |
| `state` | `rest`, `hover`, `pressed`, `focus` or `disabled` | disabled: the app; pressed: mouse-down listener on the control (`elements/div.rs:142`, `:226`) while the pointer is over it; focus: `FocusHandle::is_focused` (`window.rs:521`) together with `keyboard`; hover: `Hitbox::is_hovered` (`window.rs:1029`) |
| `enabled` | false for a disabled control | the app |
| `tab` | true when Tab reaches the control (equal to `enabled`) | `FocusHandle::tab_stop` (`elements/div.rs:980`); order from `tab_stop.rs` |
| `group` | name of the group the arrow keys move within, or null | the app |
| `axis` | `vertical` or `horizontal` when `group` is set, else null | the app |
| `checked` | tab: active; switch: on; segment: selected; menu item or list row: the selected row of a list whose keyboard stays in its field or popover (drawn in `accent`); else null | the app |
| `primary` | true for the primary button of a dialog | the app |
| `danger` | true for a button that ends something (End N shells), drawn in the theme's `err` colour in every state; absent otherwise | the app |
| `label_box` | box of the label's text, or null | a measuring child, as `control`'s box is |
| `icon` | box of the icon, or null | a measuring child |

## Other lines

- Activation: `{"record":"activate","screen":NAME,"id":ID,"label":TEXT,"via":"release"|"key"}`, written each time a
  control fires, from its `on_click` (`elements/div.rs:677`) with the click's kind (`interactive.rs:290`): a mouse click
  is `release`, a keyboard click is `key`. Nothing is written on press.
- Landmark: `{"record":"landmark","name":NAME,"index":N,"box":[x,y,w,h]}`, written when it changes (`index` is 0 unless a name repeats), for the parts the design
  gate measures that are not controls. Names: `title-bar` (the whole bar), `window-frame` (the whole window, only where
  the desktop draws no window frame and Boltty draws its own; `maximized`, and `left` and `right`: the window buttons
  on each side of the title bar, "minimize", "maximize" and "close" in the order drawn), `status-line` (the whole line, its top line
  included), `pane` (one line per pane, `index` counting from 0 in reading order, the pane's outer box; its field `focused` is
  true on the pane whose terminal has the keyboard, false on the others and while the keyboard is anywhere else), `status-count` (the box of the single digit that counts
  tabs in the status line, on its own text element), `meta-text` (the block meta row's text; the gate's meta cap-height check needs a finished block on screen and fails when
  the landmark is absent), `pane-text` (the first row of a pane's text, for the selection drag; its field `row_tops`
  lists every grid row's top in device pixels below the first row's, as drawn, since space between command blocks
  makes the rows unevenly spaced), `sticky-line` (index 0: the sticky line at the top of a pane, written by the
  focused pane, with `"text"` the command it names; `""` and `[0,0,0,0]` while none shows). With `block_style` cards
  the focused pane writes no `meta-text` or `sticky-line` but `block-card` (`index` in reading order: the card's
  frame, with the fields `"command"`, `"exit"` (`"✓ 0"` for exit code 0, `"✕ N"` otherwise, `""` while it runs) and
  `"duration"` (the duration label, `""` while it runs)), and `block-card-header`, `block-card-exit` and
  `block-card-duration` (the header band's, exit badge's and duration's boxes, the same `index`); a card no longer
  shown, and a running card's badge and duration, are written absent. While a block's actions show (the pointer on
  the block, or Ctrl+Shift+F6), landmark `block-actions` has the bar's box, and the `main-window` screen lists one
  `icon-button` per action in group `block-actions`: `Copy output`, `Copy command`, `Run again`, `Ask agent` (not in
  Post-AI mode) and `⋯` on quiet blocks, `Copy`, `Rerun` and `Ask agent` on cards; written only on the pane that last
  had the keyboard. While the Editor command input shows, landmark `command-input` (index 0, on the pane that last
  had the keyboard) has the input's box and the fields `"takes_keys"` (true while the input takes the keys),
  `"aside"` (null while it takes them, else `"running"`, `"full-screen"`, `"no-marks"`, `"secret"` or
  `"shell-search"`), `"aside_text"` (the words drawn in its place then, else null), `"text"` (the
  input's text, lines joined with `\n`), `"ghost"` (the grey ghost text after the caret, `""` when there is none),
  `"saved"` (how many commands of the saved history the inputs know) and `"saved_reads"` (how many reads of it have ended,
  also those that failed or found nothing new);
  `scripts/repl-input/gate_repl_input.py` reads it. The input's fact chips are landmarks `input-chip`
  (index the pane's reading-order place x 4, plus 0 folder, 1 branch, 2 shell) with the fields `"kind"` (`folder`,
  `branch`, `shell`), `"text"` (the whole label) and `"shown"` (the label as drawn, with `…` where it is cut); a chip
  that is not drawn has an all-zero box. `scripts/terminal-pane/gate_minor.py` N15 reads them. Landmark `agent-strip`, one per pane that shows a strip over
  a running agent tool (index the pane's reading-order index, written for every such pane, focused or not), has
  the strip's box and `"text"` the tool's name; written absent when the strip goes. Landmark `agent-question`
  (index 0) has the question bar's box and `"text"` the question while a bar shows, absent otherwise; the
  `main-window` screen then lists one `button` per option in group `agent-question`, in the hook's order, labelled
  with the option's first letter in capitals (`Yes`, `No`). `scripts/agent-view/gate_agent_fallback.py` reads
  them. Landmark `close-notice` (index 0) has the box and `"text"` of the notice under the title bar while unsaved
  editor files hold a close (`Save or discard first: ...`), with a `main-window` button `Show`; absent otherwise.
  Landmark `close-question` (index 0) has the box of the close question's card while it shows, with `"title"`,
  `"text"` (the paragraph under the rows, empty for none) and `"rows"` (one string per thing that would end,
  `name \u00b7 state`); the `main-window` screen then lists exactly two buttons in group `close-question`,
  `Keep it` (primary, and where the keyboard starts) and `Close pane`, `Close tab` or `Close window`; absent
  otherwise. `scripts/editor/gate_close_unsaved.py` and `scripts/terminal-pane/gate_close_confirm.py` read them.
  For panes whose agent the session server runs (Agent Client Protocol), `side-tab-row` gives `state` and
  `state_label` waiting / `needs you` while a permission request waits, working / `working` while a turn runs,
  done / `done` after a turn ended, failed / `exit N` once the agent stopped with exit code N other than 0, with
  `agent` true and `mark` the tool's; `unread` is true from a turn's end in a tab that was not active until it
  is. Landmark `status-agents` (index 0) has `"text"` `Agents: ` and the non-zero parts of `1 needs you` (`N need
  you` for more than one) and
  `N working` joined with ` · `, absent while there are none and in Post-AI mode. In the tools panel's Agents
  tool, landmark `agent-pane-info` (index 0) has `"agent"` and `"state"` for the focused pane's agent, and
  `agent-change` one line per edit, index in list order, with `"file"`, `"added"`, `"removed"` and `"text"`
  `<file> +<added> −<removed>`; both absent otherwise. `scripts/agent-view/gate_agent_tabs.py` reads them. On the `settings` screen's Agents page, landmark
  `agent-tool-row` (index the tool's place in the config's agents list) has the tool's row box, `"agent"` its name
  (not `"name"`, which is the landmark's own), `"mode"` `blocks` or `terminal` and `"hint"` the adapter text (`""`
  in Blocks), absent when not shown; the tool's `field` control is in group `row:agents.N.acp_command`.
  `scripts/agent-view/gate_agent_settings.py` reads them. The find bar adds `find-match` (the current match's
  first run of cells in its pane; `[0,0,0,0]` while there is none or the bar is closed) and `find-count` (the count at
  the field's right end, with `"text"`: `""`, `No matches`, `1 match` or `N matches`; `[0,0,0,0]` while closed).
  Landmark `window-notice` (index 0) has the box of the window's notice line as drawn and `"text"` its text; it is
  written absent while no notice shows. After the stop key (Ctrl+Shift+Escape) or the palette's "Stop agents" row the
  text is `Agent access revoked; pending waits cancelled`; after the palette's "Resume agents" row it is
  `New agents allowed; grant pane permissions separately`. `scripts/agent-view/gate_agent_stop.py` reads it.
- Frame: `{"record":"frame","n":N}` is allowed and ignored.

## Agent cards (`scripts/agent-view/gate_agent_cards.py`)

- Cards show only for agents whose pane is not the focused pane of the active tab; a card goes when its pane becomes
  focused.
- `event-card`, one per card drawn, `index` its place from the corner (0 nearest it), with the fields `kind`
  (`needs_you`, `done` or `stopped`), `title` ("claude needs you", "pi is done", "codex stopped, exit code 1"),
  `text` (the request's title, the turn's last line or the exit reason, masked), `agent`, `project`, `pane` (the tab
  id), `event` (the agent_events id) and `remaining_ms` (the time left before it leaves; null for needs_you).
- Each card's buttons on the `main-window` screen, kind `button`, group `event-card:<event>`: the request's options as
  the Blocks card and the question bar label them, then "Open" and "Dismiss", and "Restart" on a stopped card whose
  event says `restartable` (an ACP agent the server can start again with `agent_restart`).
- `event-cards-more`: the "+N more" pill, `text` "+N more"; absent while three or fewer cards wait.

## Side panels (`scripts/side-tabs/gate_side_panels.py`)

`side-tabs` and `tools-panel` are the panels' boxes wherever they sit (`tools-panel` absent while it is put away or
gives way). The title bar's `icon-button` toggles sit on their panel's side: "Side tabs" (id 2) with side tabs, and
"Tools panel" (id 6 with side tabs, id 2 with top tabs). Settings > General's Layout group has the rows
`row:tab_style`, `row:side_tabs_side` (segments Left, Right), `row:tools_panel_side` (a menu button; its popover is
the `model-menu` screen with the menu items "Auto (right with side tabs, left with top tabs)", "Left" and "Right"),
`row:side_panel_order` (segments "Tabs at the edge" and "Tools at the edge", enabled false while the panels sit on
different sides) and `row:tab_groups`.

## Grouping per project (`scripts/side-tabs/gate_projects.py`)

A project is the git work tree of a tab's focused pane's folder, keyed by its top folder's path
(`boltty_state::project`). Groups come in the order of their first tab, `Other` (tabs in no project) last.

- `side-tab-group` (one per project header, `index` in that order) has `"text"` and `"project"` (the project's
  label, escaped, `Other` outside any), `"folded"` (the header's fold state: set by a click on the header or kept
  from the last run; a tab change folds or opens no project), `"terminals"` and `"editors"` (the project's tab and
  editor tab counts) and `"needs_you"` (how many of its tabs need you). Written for every project, folded or not;
  none with `tab_groups` none. Folding follows the side tabs hierarchy (`scripts/side-tabs/gate_hierarchy_side.py`).
- `side-tab-row` is drawn for every tab of an open project and for the tabs that need you in a folded one (every
  tab with `tab_groups` none); a folded project's other rows are written with box `[0,0,0,0]` and all their fields,
  `"group"` the project's label.
- The project switcher: a `button` in group `project-switcher` in the title bar, labelled with the active project's
  label; absent with `tab_groups` none or top tabs. Ctrl+Alt+P or a click opens the popover screen
  `project-switcher`: a `field` (the filter) and one `menu-item` per project, labelled with its label, in group
  order, with landmark `project-switcher-row` (index in that order) and the fields `"project"`, `"tabs"`,
  `"needs_you"` and `"detail"` (the words at the row's right end: the tab count, then ` · 1 needs you` for one
  tab that needs you or ` · N need you` for more). Choosing a project focuses its last-focused tab.
- `files-root` (index 0, on the tools panel's Files title) has `"text"` the tree's root as shown (`~/...`): the
  active project's top folder, or with `tab_groups` none (or in Other) the focused pane's folder; absent while
  Files shows nothing.
- `editor-tab` and the other editor pane landmarks are drawn only for editors beside a pane of the active tab (an
  editor belongs to the pane it opened beside, so to that pane's tab and project, whatever the file's own
  repository); the others are written with box `[0,0,0,0]`.

## Hierarchy lines (`scripts/side-tabs/gate_hierarchy_files.py`, `gate_hierarchy_side.py`)

- **`input-notice` landmark**: the line that says why the input under a pane did not do something, index the pane's place;
  `"text"` is the whole line, its box what is drawn of it. Absent while there is none.
- `files-tree-node`: one landmark per row of the Files tree, `index` in list order, its box the row's. Fields `"id"`
  and `"path"` (the path below the tree's root, "/"-joined), `"parent"` (the holding folder's path, null at the top),
  `"level"` (the depth, 0 at the top), `"folder"` (bool), `"open"` (folders), `"anchor"` (the box a guide starts
  under or a line ends at: a folder's chevron, a file's name) and `"row"`. Rows no longer drawn are written absent.
- `files-tree-lines` (index 0): `"style"`, the lines drawn now (`graph`, `quiet`, `trace` or `off`).
- The tree's rows are `list-row` controls in group `files`, labelled with the name. A click on a folder's row opens
  or closes it and gives that row the keyboard.
- The line style picker is the popover screen `line-style`, with the screen field `"list"` (`side-tabs` or `files`).
  Its rows are `menu-item` controls labelled with the style's name, `checked` on the style in use; the default style's
  row has `"detail": "default"` (a menu item's muted word at its right end). The Files tab's button is the
  `icon-button` `Files line style` on the main window.

## Checked by the gates

`whole-pixels` fails when a box has a fractional number. `hit-box` fails when `hit` differs from `box`, or is smaller
than 24 logical px either way. A record line that is not valid JSON, a control with a `kind` outside the list, or a
missing field is a failure of the record, named in the gate's output.

## Cursor shapes

The pointer follows common practice (Marc, 2026-11-27). The gates read the shape on show, from the Xvfb through
XFixes, and match it against the Adwaita theme's images at size 24 (`cursor_shape.py`); the names are gpui's
`CursorStyle`s.

| Under the pointer | Shape |
|---|---|
| a control of kind `field`; the command input; terminal text while the program does not capture the mouse; an editor pane's text | `IBeam` |
| a control of any other kind: buttons, icon buttons, chips, tabs, switches, segments, sliders, menu items, list rows, palette rows, agent rows | `PointingHand` |
| a disabled control, of any kind | `OperationNotAllowed` |
| the divider of a split right (panes side by side) | `ResizeLeftRight` |
| the divider of a split down (panes one over the other) | `ResizeUpDown` |
| a tab being dragged (pressed and moved past the drag threshold, the button held) | `ClosedHand` |
| terminal text while the program captures the mouse (nvim with `mouse=a`, htop) | `Arrow` |

A panel edge that can be dragged takes the resize shape of its axis; none can be dragged yet, so none is checked.
Checked by `gate-controls.py` (check `cursor`, every control it visits) and `gate-cursor.py` (the rest).

## G4 contract: the Settings window

The Settings window writes the screen `settings` (one line per change, like every screen) while it is open. It has
the approved mockup's layout (Y26): its section list is a column of `list-row` controls (group `settings-pages`, axis
`vertical`, `label` the page's name, `checked` on the open page, each with its 16 px icon measured as `icon`); the open
page's rows follow as controls. Everything below is new for G4 unless marked Y26.

- **Screen line**: `settings` adds `"page": NAME` (`General`, `Appearance`, `Terminal`, `Editor`, `Agents`, `History`
  or `Keys`) and `"scroll": {"top": N, "max": M}` (device px the body is scrolled, and the most it can scroll).
  `popover` is null; Settings is a window of its own over the main window.
- **A control per setting**, on a row with the setting's title and description:
  `switch` (`checked`), `segment` per option (group `row:KEY`, axis `horizontal`, `checked` on the chosen one, `label`
  the option's text), `field` and `slider`. The control's `label` is the setting's title (a segment's is its option),
  so a gate finds a row by its words; the row's config key is not in the record, the gate has it from `rows.json`.
  Y26 adds: the Terminal font row's `button` (group `row:font_family`, `label` the family in use), which opens the
  popover screen `font-menu` (its `menu-item` controls the families, `checked` on the one in use); the Font size row's
  stepper, two `button`s labelled `−` (U+2212) and `+` (group `row:font_size`), each with `value` the size shown between
  them as a number (and `min` and `max`, the stepper's range); theme lists, colour tokens, theme file
  buttons and colour schemes as in the themes contract (`scripts/settings/gate_themes.py`).
- **Y26 title bar and footer controls**: `icon-button` `Close` in the title bar; `button` `Open settings file` in the
  footer.
- **`field_text`** (kind `field` only): the text in the field now, as typed, before it is committed. Enter commits,
  Escape puts the saved text back.
- **`keys`** (any control that shows a shortcut beside its label: the palette's rows, the title bar's search box): the
  shortcut as the key table spells it (`Ctrl+Shift+F`, `Ctrl+,`); left out when the control shows none.
- **kind `theme-card`** (Appearance, groups `theme-dark`, `theme-light` and `row:theme-omarchy`): `label` and
  `tooltip` the theme's name, `checked` while the card wears the ring (the chosen theme, or the one the arrows
  preview), `check` the box of the check beside the name (`[0,0,0,0]` for none), `saved` true while that check is the
  faint one of a saved theme while the window follows Omarchy. `box` is the card with the 4 px round it that the focus
  plate fills, so the 79 x 40 preview starts 4 px in from its left and top.
- **kind `slider`** (Opacity): `value`, `min`, `max` (numbers) next to the usual fields. `box` is the whole control; a
  click at a fraction of its width sets `min + fraction x (max - min)`, arrows move it by a step.
- **`visible`** (every control of the `settings` screen): true when the control's whole box is inside the body (below
  the header, above the panel's bottom edge). A control scrolled out still has its line, with the box it would have,
  and `visible: false`; Tab to it scrolls it into view. A gate scrolls with the wheel (X buttons 4 and 5) and reads again.
- **`popover-input` landmark**: the line typed into in the palette, the host picker and the agent picker; its `"text"` is
  what was typed, empty while the placeholder shows.
- **`error-banner` landmark**: `{"record":"landmark","name":"error-banner","index":0,"box":[x,y,w,h],"text":TEXT}`;
  the box is `[0,0,0,0]` and `text` empty when no banner is shown. `text` is the words on screen, such as
  `config.xml line 4: unexpected end of element`. Landmarks may carry `text` from now on.
- **Landmarks for the design gate** (Y26): `settings-panel` (outer box of the Settings window), `settings-scrim` (the
  dim layer over the whole window; `[0,0,0,0]` while Settings is closed), `settings-nav` (the section list's column),
  `settings-nav-heading` (with `text` "Settings"), `settings-header` (the title bar over the page, its bottom divider
  included), `settings-title` (the page's name in it, with `text`), `settings-group-label` (the label's text line box,
  `index` in reading order), `settings-row` (each setting's row, `index` in reading order on the open page),
  `settings-row-title` and `settings-row-description` (the row's title line box and its description's box, which
  wraps; `index` as its row; the description's landmark has `text`, the description as drawn, which
  `scripts/settings/gate_post_ai_live.py` reads for the AI features row), `settings-divider` (each hairline between two rows of a group, `index` in reading order)
  and `settings-footer` (with `text` "Changes apply and save as you go."). Rows scrolled out of the body keep their
  landmarks with the boxes they would have. The card landmarks (`settings-card*`, `settings-tab-pill`) are gone.
- **Checked by the gates**: `settings-*` rows of `gate-design-tokens.py`, every page in `gate-controls.py`, the
  config round trip `config-roundtrip` (`gate-controls.py`, `scripts/settings/rows.json`), and the layout in
  `scripts/settings/gate_settings_layout.py`.

## Reset in Settings

Every setting has Boltty's default, and a row that differs from it can go back (Marc, 2026-11-27).

- **`settings-row` fields**: `key` (the row's config key, `""` for a row without one), `value` (what the row shows as
  text: `on` or `off` for a switch, the number, the chosen option's or the menu's words; `""` for a secret),
  `changed` (true while the row differs from its default) and `default` (the key's entry in the one table of
  defaults, `config::DEFAULTS` in boltty-state, as the settings file stores it: the value `boltty
  --print-defaults` prints for the key; null for a key the table does not list, and for `terminal_colors`, whose
  default is to be left out of the file). Rows of the user's own data (agent tools, AI help's models and model
  choices, a model's key, colour tokens) have no default. The theme lists' keys are `theme_dark` and `theme_light`,
  and Follow the system's options hold the file's words (`system`, or the mode shown).
- **Every control of a setting's row** is in group `row:KEY`: switches and fields as well as segments, menus and
  steppers. A field with a group of its own (an agent tool's `row:agents.N.acp_command`, the model editor's
  `ai-model-editor`) keeps it.
- **Reset to default**: a changed row holds a `button-small` `Reset to default` in group `row:KEY`, with the field
  `tooltip` `Reset to default: <default as the row shows it>`. A row at its default has neither it nor the dot before
  its title. It takes the row's keys out of the settings file (JSON and XML), so a later default reaches the user.
- **`tooltip`** (any control with one): the words shown under the pointer.
- **Reset page to defaults**: a `button-small` in group `settings-page` in the title bar, shown only while some row of
  the page is changed. It opens the popover screen `reset-confirm`: one landmark `reset-confirm-line` per changed row
  (`index` in page order) with the fields `row` (the row's title), `value` and `default` (both as the row shows them),
  and the buttons `Cancel` and `Reset page` (primary, group `reset-confirm-buttons`). Cancel, Escape or a press outside
  change nothing; Reset page takes every setting of the page out of the file and leaves the user's own data alone.
- **AI help**: the page between Agents and History, absent in Post-AI mode. Its model choices are `button`s (groups
  `row:ai_default`, `row:ai_ask_model`, `row:ai_panel_model`) that open the popover screen `model-menu`, whose
  `menu-item`s are the choices (`Same as default` first for Ask and the panel). Each model has landmark `ai-model-row`
  (index its place in `ai_models`, field `model` its name, not `name`, which is the landmark's own) and a `button`
  `Edit` in group `ai-model:<name>`; `Add model` is a `button` in group `ai-models`. The model editor opens in place
  below its model and scrolls into view; its controls are in group `ai-model-editor`: `field`s `Name`, `Endpoint` and
  `Model id`, 280 wide, `Change`, which shows the masked `field` `Key` (its `field_text` is bullets; Enter puts the key
  in the system keyring as item `boltty-ai:<name>@<endpoint>`, user name `<name>`), `Test connection` and `Done`.
  Landmark `ai-key-state` (index 0) has `text` `in keyring` or `None`; `ai-test-result` (index 0) has `text` the
  result (`Answered in N ms`, or what failed and how to fix it) and `ai-model-ids` (index 0) the field `ids`, the
  model ids the server listed. `scripts/ai-help/gate_ai_settings.py` reads them.

## The editor pane (`scripts/editor/gate_pane.py`)

Landmarks keyed by the editor pane's slot, boxes and pixel fields in device px:

- `editor-pane`, `editor-tabs` (the 40 px strip), `editor-tab` (index slot*100+tab, text the file's name; fields
  `path`, `unsaved`, `preview`, `active`), `editor-unsaved` (the active tab's 8 px dot, 0 x 0 while saved),
  `editor-breadcrumb`, `editor-gutter` (fields `git_bar`, `numbers`, `fold`: widths; `git_bars`: each bar drawn, `kind`
  and `line` as in `git`, `top` in device px below the landmark's own top, and `height`), `editor-marks`, `editor-bar`
  (text, and fields `position`, `indent`, `encoding`, `eol`, `language`, `notice`), `editor-find`, `editor-goto` (Go
  to line, Ctrl+G).
- `editor-text`: fields `first`, `line_height`, `lines` (as drawn), `row_tops` (each row's top in device px below the
  landmark's own top), `left` (device px in the window), `advance`, `cursors` ([line, column], the primary last),
  `selections`, `marked` (the input method's text), `spans` ([line, start, end, token], the plain runs between
  coloured ones included as `plain`), `frame` (+1 per paint) and `keys` (+1 per key or committed text the pane takes,
  so a gate can find the first frame drawn after a key reached the pane).
- `editor-notice`: a notice instead of a pane, text; index 1,000,000 for a file that was not opened (binary, over
  1 GiB). A closed pane's landmarks are written absent.

Controls: each tab is a `tab` control (group `editor-tabs`) labelled with the file's name; a saved tab's end is the
`icon-button` "Close <shown path>", 24 high (the in-row height), an unsaved tab's the dot instead.

Plain code text is `CODE_TEXT_MIX` (0.94) of the way from the window's background to its foreground, the editor
mockup's `--term`; comments and line numbers have their own shares (Y70 B).

## Bundled fonts loaded (`scripts/terminal-pane/gate_lazy_fonts.py`)

The `main-window` screen line has the field `fonts_loaded`: the family names of the bundled fonts the window has
given gpui's text system so far, sorted, each family once (all its faces count as one). At start, with the default
config, it is `["Inter", "JetBrains Mono", "Symbols Nerd Font Mono"]`; a font chosen later (Settings, the config file)
joins it when it is loaded, and a per-character fallback never adds a bundled coding font.

## AI features first-start card (`scripts/settings/gate_ai_first_start.py`)

- `ai-first-start` is a landmark, index 0: the card's box, with the fields `title` (empty: the card has no title line)
  and `text` (the body) as drawn. It is absent while no card shows.
- The card's buttons are controls of the `main-window` screen in group `ai-first-start`: a `button` "Keep them on"
  (`primary` true) and a `button` "Turn off", in that order.
- While the card shows, the `main-window` screen's `focus` is null until Tab moves it to one of the buttons.

## Motion (`scripts/motion/gate_motion.py`, `scripts/scroll/gate_smooth_scroll.py`)

### Test clock

- `BOLTTY_TEST_CLOCK=<file>` is honoured only by a build with the `control-faults` feature; a release build ignores
  it. The file holds one whole number of milliseconds. A missing or unreadable file keeps the last value read (at
  start: 0).
- While it is set, motion time is that number, never the monotonic clock. Motion time drives every motion of the
  window, the hover fade, the caret's blink and glide, and smooth scrolling. Other timers (agent cards, notices,
  settings polling, double clicks) stay on real time.
- An input that starts a motion starts it at the clock's current value, and the frame drawn for that input is drawn
  at that value, so the motion's first line has `progress` 0 and `clock_ms` equal to the press's time.
- The window reads the file every 25 ms (a read is not a frame). When the value changed and something moves, it
  draws one frame at the new value. It never draws a frame because real time passed while the number stood still,
  and a step while nothing moves draws no frame.
- Every frame drawn under the test clock writes `{"record": "frame", "n": N, "clock_ms": T}` after every other line
  of that frame: N counts frames from 1, T is the motion time the frame was drawn at.

### Motion lines

`{"record": "motion", "name": NAME, "key": KEY, "clock_ms": T, "progress": P, "done": B, "animated": A, ...fields}`

- Written the first time the element is drawn (at rest: `progress` 1, `done` true), then in every frame in which
  any of its fields changed; the motion time alone is not a change. With the test clock off, `clock_ms` is the
  motion time in ms since the window started.
- `progress` is the linear share of the current motion's duration that has passed: 0 in the press's frame, 1 at the
  end and at rest. The drawn values carry the curve, cubic-bezier(0.16, 1, 0.3, 1); `progress` never does.
- `done` is true at rest and on the last line of a motion, which holds the exact final values. `animated` is false
  when the change was drawn final in one frame without a motion (Animations off, a window without the focus).
- A press during a motion starts a new motion (`progress` 0) from the values drawn at that moment to the new target,
  with the full duration and the same curve.
- Positions and sizes are device px as floats, not rounded; colours are `[r, g, b, a]`, 0 to 255, as painted.
- `switch`: key `row:<config key>` for a Settings row's switch, else `id:<control id>`; fields `knob_x` (the knob's
  left edge) and `track` (the track's colour); 160 ms on the curve.
- `segment`: key the segments' control `group`; fields `plate_x`, `plate_w` (the selected plate's box, its edge
  included); 160 ms on the curve.
- `field-ring`: key `id:<control id>` of a field; field `ring_opacity` (focus ring and border together); 160 ms on
  the curve, both ways.
- `check-mark`: key `theme:<card label>`; field `opacity` (the check beside a theme card's name); 160 ms on the curve,
  both ways.
- `caret`: key `command-input:<pane's place>` or `editor:<slot>`; fields `x`, `y` (the caret's top left) and
  `opacity`. A jump glides 120 ms on the curve; a move to the next or previous place on the line does not. The
  command input's blink, from its restart (a key, the focus gained) with blink time B: 1 to 0.45 B, falling to 0 by
  0.60 B, 0 to 0.90 B, back to 1 by B, easing in and out within each fade; after the blink timeout it rests at 1.
  `done` is true once it neither glides nor blinks.
- `popover`: key the popover's screen; fields `opacity`, `offset` (logical px back toward where it opens from: 4 at
  the start of an opening, 0 open) and `scale` (always 1); opening 160 ms on the curve, closing 100 ms linear.
- `dialog`: key `settings` or `close-question`; fields `panel_opacity`, `scrim_opacity` (equal), `rise` (logical px
  below its place) and `scale` (1); opening 240 ms on the curve, closing 160 ms linear (the close question closes at
  once).
- `fold`: key `side-tab-group:<project label>` or `files:<path below the tree's root>`; fields `height` (the rows'
  clip height now), `full` (their full height) and `chevron` (degrees, 90 open, 0 shut); 240 ms on the curve (a
  Files folder shuts at once). The rows keep their height while clipped.
- `card`: key `ai-first-start` or `window-notice`; fields `opacity`, `offset` (logical px below its place, 8 at the
  start of an entrance, 0 while leaving) and `scale` (1); in 240 ms on the curve, out 160 ms linear (a notice goes at
  once).
- `panel`: key `tools-panel` or `help-panel`; fields `width` (drawn now) and `full`; 240 ms on the curve both ways (the
  help panel closes at once). The `pane` landmark keeps its box through the slide and takes its new one in the frame
  the slide ends.
- A closing `popover`, `dialog` or `card` is gone in the frame drawn at the end of its closing motion: that frame
  writes the motion's done line, the screen's line with no controls and the element's landmark absent, and draws
  nothing of it.
- `hover`: key `id:<control id>` of a control with a hover fill (buttons, list rows, tabs); field `fill` (the hover
  fill's share, 0 away from the pointer); 160 ms on the curve as the pointer comes over it.
- `scroll`: one line per scrolled view, with `offset` (device px the view is scrolled as drawn) and `target` (where
  it is heading); at rest the two are equal. Keys: `settings` (the Settings body), `side-tabs`, `editor:<slot>`, and
  `terminal:<pane id>`, whose `offset` counts back from the newest row and which adds `line_px` (one terminal line in
  device px). A wheel notch or a Page key glides 160 ms on the curve to where the same input jumps without smooth
  scrolling; a touchpad's pixels and any other move are written final in their own frame. With `smooth_scrolling`
  or `animations` false every scroll is written final (`animated` false). The terminal rests on a whole line:
  `offset` is the server's `display_offset` times `line_px`.
- `BOLTTY_TEST_WHEEL_PIXELS=<px>` (a build with `control-faults` only): each wheel notch over Settings, the editor and
  the terminal reaches them as a touchpad's scroll of that many logical px.
