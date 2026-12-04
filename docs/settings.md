# Settings

Open Settings from the gear at the right of the title bar, the Boltty icon's menu at its left, **Ctrl+,**, or "Settings"
in the command palette (Ctrl+Shift+P). It opens on General. Escape closes it;
inside a field or a colour dialog, Escape cancels that edit first. Every setting of the
[config file](config.md) has a row here, and each change is saved to `config.xml` at once, so the file
never needs editing by hand. Rows say so when a change applies later ("Applies to new windows").

Controls: a **switch** flips a boolean (a click anywhere on its row works too); **segments** pick one
of a few words; a **field** shows the value as the file writes it: click it, type (Ctrl+A selects all),
Enter saves, Escape cancels, and a click elsewhere keeps what was typed. A value out of range is refused:
the field is marked, the row says why in its own words ("Font size must be between 8 and 32."), and the
file is not changed.

When `config.xml` is malformed or holds a bad value, the window still opens with the last good settings
and Settings shows the problem with its line in a banner above every page (`config.xml line 4: ...`); the
page scrolls below the banner. The file is left alone until you change something here; that change writes a
well-formed file.

Settings fits the window: 780 by 600 when there is room, shorter in a short window (the page scrolls), and
scaled down as a whole in a window narrower than that, so its header, groups, controls and footer stay in
view below the title bar. A thin thumb at the right of a long page shows how far down you are.

## Pages

- **General:** **AI features**, on by default, with a card about them once at first start ([AI features](ai-features.md);
  "Agents, Ask and the help panel. Off gives a plain terminal with tabs
  and splits."; the switch shows the opposite of `post_ai`, and turning it off applies the server policy and hides
  agent UI at once; its Reset to default, shown while AI features are on, takes `post_ai` out of the file and keeps
  `ai_features_asked`; a server started with `--post-ai` keeps them off and the switch says "Restart the server
  without --post-ai to turn AI features on."),
  Restore layout, New windows open with (One pane | Two panes, `new_window_panes`, default One
  pane; it applies to the next new window, and a restored layout keeps its own panes),
  Animations, Notify after (seconds), and the Columns and Rows of a
  new window.
- **General, Layout:** **Tabs** Top | Side (`tab_style` `horizontal` or `vertical`), **Side tabs** Left | Right
  (`side_tabs_side`), **Tools panel** a menu of Auto (right with side tabs, left with top tabs), Left and Right
  (`tools_panel_side`), **On the same side** Tabs at the edge | Tools at the edge (`side_panel_order`; dimmed and
  disabled while the panels sit on different sides), **Group by project** On | Off (`tab_groups` `project` or
  `none`) and **Change counts** On | Off (`change_counts`: the lines changed in a folder's git work tree, on the side
  tabs and in the input). Each takes effect at once.
- **Appearance:** the groups **Panels**, **Text**, **Window**, then **Theme**, **Corners** and last **Window colours**
  (the longest group).
  - Panels: **Tools panel** On | Off with the tool chips
    Files, Changes, Recent and Agents (`tools_panel`, `tools`), **Command input** Editor | Classic (`command_input`; Classic gives the pane its rows back and the shell its own prompt at its next prompt),
    and **Status line** Show | Hide (`status_line`). A click saves at
    once and the window changes at once, without a restart. A default value is removed from the file.
  - Theme: on Omarchy, first an **Omarchy** card ("Follow the Omarchy theme, live.") showing Omarchy's current theme
    in miniature, there only while its `colors.toml` exists and ringed while the window follows it; choosing it
    writes `theme` `omarchy` ([Omarchy](themes.md#omarchy)). While the window follows Omarchy, Follow the system shows
    Off, Off or a theme card leaves Omarchy for that mode, and the saved dark and light themes keep a faint check.
  - Theme: **Follow the system** On | Off, then **Dark theme** and **Light theme**: one card per theme, six across
    (four in a narrow window), each the theme in miniature (its sidebar, text and agent colour) with its name. The
    chosen theme's card (Graphite while the file names none) has a ring and a check. Choosing a card saves its slot
    (`theme_dark`, `theme_light`); with Follow the system off it also sets `theme` to its appearance.
  - Keys on the theme cards: Tab goes to a set's chosen card. **Left** and **Right** move by one card, **Up** and
    **Down** by one row, **Home** and **End** to the first and last, and each previews its theme in the window behind
    Settings without saving. **Enter** saves the previewed theme; **Escape** puts the saved one back (a second Escape
    closes Settings). A click on a card saves it.
  - Corners: **Corner roundness** Square | Subtle | Default | Round (`corner_roundness`, Default checked when the
    file has no key). It scales the corners of buttons, fields, tabs, chips, menus, popovers, dialogs, cards and
    the compose box: Square draws them square, Subtle at half, Round at one and a half times Default's radius, on
    whole device pixels. Switches and sliders stay pills, and terminal cells, lines, dots and the window frame never
    change. Reset to default and Reset page to defaults take the key out.
  - Text: **Font size** (`font_size`, pixels), **Terminal font** (type a family, or pick one of the
    installed monospace families from the menu beside it), **Interface font**, **Cell width** and
    **Line height** (1 to 2). Window: **Opacity** (its value, 0.5 to 1, and a slider across the page under it).
  - Window colours (under Opacity): one swatch per colour token of the theme in use, in two columns
    (`colors`), accents and signals first, then surfaces, text and lines; each named
    after its key (`muted_foreground` is "Muted foreground") with its value; a changed colour keeps its value
    and adds **Reset**. Save as new theme, Import and Export follow.
- **Terminal:** **Cursor blink** System | On | Off, **Blink cycle** (ms), **Stop blinking after** (s),
  **Clipboard writes** and **Clipboard reads** (OSC 52), then the terminal's own colours
  (`terminal_colors`): background, foreground, cursor, selection and the 16 ANSI colours (normal 0–7, bright 8–15),
  then the **Colour scheme** group: a search field, **Import…**, **Follow the window theme**, the
  schemes you imported and 40 built-in ones, with a sample terminal in the highlighted scheme's
  colours (Down and Up preview one in the terminal, Enter or a click keeps it, Escape puts the saved
  colours back). See [colour schemes](terminal.md#colour-schemes).
- **Editor:** the compose editor's spelling **Dictionary**, **Dictionary folder**, and **Enter after send**.
- **Agents:** **New agent panes** Read + run | Off (`agent_pane_access`); **Notifications** (not with AI features off): **Needs you**, **Done** and **Stopped** each a menu of Card and desktop, Card, Desktop and Nothing (`notify_needs_you`, `notify_done`, `notify_stopped`), **Card stays for** seconds (`notify_card_seconds`) and **Cards in** Bottom right | Top right (`notify_corner`); the agent tools (`agents`), one row
  each with **Remove**, and **Add agent** (type the name, Tab, the command, Enter); then masking status,
  stop/resume actions and named per-pane access switches. Resume permits new agents but does not restore
  revoked pane permissions.
  In the gpui-ce window the Agents page shows **New agent panes** and one row per agent tool: it says whether the
  tool starts in Blocks or shows its own screen, and its field sets or clears the tool's `acp_command` (Enter saves,
  Escape puts the saved text back, an emptied field takes the command out). A tool without one names the adapter to
  install; nothing on the page installs anything. The change applies to the open window at once. With AI features
  off the tool rows are hidden.
- **History:** **Save history**, **Keep for** (days, 0 keeps everything) and **Output per command** (KiB).
- **Keys:** current shortcuts as right-aligned key chips; unavailable screens are omitted.

Every page scrolls with the wheel or Page Up/Down. With AI features off the Agents page keeps the agent settings (they apply once they are on again) without the access
rows, and the agent shortcuts are hidden. A window
started with `--post-ai` shows the mode switch without effect and explains that the server must restart to
turn it off. The old Settings modal is never used as a fallback. Ctrl+Shift+Escape still revokes agents.

## Colours and themes

Click a swatch to open its colour picker. Its title names the colour (`Red · ANSI 1`, `Card`), the hex
field has the focus, and the current and new colours show side by side as you type. Below are colours to
start from: shades and hues of this colour, and the theme's own terminal colours (for terminal colours) or
window colours (for window colours). Enter or Apply saves; Escape or Cancel leaves it. Reset appears only for
a changed value. Invalid values keep the previous file/display.
The theme's ANSI 1–6, background and muted text colours also colour code in editor panes
(see [editor colours](config.md#editor-colours)); the Terminal page's colours do not.

**Save as new theme** asks for a display name and a safe file-name stem. It copies
the edited theme through `ThemeStore`, selects that copy and clears the baked-in
semantic config overrides. Built-ins are never overwritten.

**Export** writes the selected theme to a new file. Save modified colours as a new
theme first. **Import** asks for a source file and a new file-name stem, preserves
its bytes and selects it for its light/dark appearance. Existing destinations are
refused, not replaced. These buttons handle themes, not whole-settings imports.

Text fields accept typing, Backspace/Delete, arrows, Home/End, Ctrl+A and Ctrl+V.
Enter applies; Escape cancels. Tab moves focus. Sliders support left/right arrows.
Page Up/Down and the mouse wheel scroll long pages.
The footer's **Open settings file** uses the desktop's file association.

Hand edits are checked every 500 ms. Invalid files retain the last-good settings;
user-theme errors retain their last-good theme. Panel writes preserve the order of
the settings, but rewrite the file's whitespace and comments. A saved font-size change resets window-local zoom.
