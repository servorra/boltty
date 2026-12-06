# Settings

Open Settings from the gear at the right of the title bar, the Boltty icon's menu at its left, **Ctrl+,**, or "Settings"
in the command palette (Ctrl+Shift+P). It opens on General. Escape closes it;
inside a field or a colour dialog, Escape cancels that edit first. The settings of the
[config file](config.md) have rows here, and each change is saved to `config.xml` at once. Without a row are the
legacy `font_size_pt` and `rails`, and `ai_features_asked`, which the first-start card writes; a language
server's command and options are set in the file, which its row opens. Rows say so when a change applies later
("Applies to new windows").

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
  without --post-ai to turn AI features on: run boltty-cli server restart."),
  New windows open with (One pane | Two panes, `new_window_panes`, default One
  pane; it applies to the next new window, and a restored layout keeps its own panes),
  Animations, Logo at first start (`first_start_logo`, default on: Boltty's logo above the first prompt in the
  first tab, once, the first time Boltty runs), Notify after (seconds), and the Columns and Rows of a
  new window.
- **General, Layout:** **Tabs** Top | Side (`tab_style` `horizontal` or `vertical`), **Side tabs** Left | Right
  (`side_tabs_side`), **Tools panel** a menu of Auto (right with side tabs, left with top tabs), Left and Right
  (`tools_panel_side`), **On the same side** Tabs at the edge | Tools at the edge (`side_panel_order`; dimmed and
  disabled while the panels sit on different sides), **Group by project** On | Off (`tab_groups` `project` or
  `none`) and **Change counts** On | Off (`change_counts`: the lines changed in a folder's git work tree, on the side
  tabs and in the input). Each takes effect at once.
- **Appearance:** the groups **Panels**, **Text**, **Window**, then **Theme**, **Corners** and last **Window colours**
  (the longest group).
  - Panels: **Tools panel** On | Off (`tools_panel`), under it a switch each for **Files**, **Changes**, **Recent**
    and **Agents** (`tools`: what the panel offers, at once; **Reset to default** on the first switch and **Reset
    page to defaults** turn all four on again, and with AI features off there is no Agents switch), **Command input** Editor | Classic (`command_input`; Classic gives the pane its rows back and the shell its own prompt at its next prompt),
    and **Status line** Show | Hide (`status_line`). A click saves at
    once and the window changes at once, without a restart. A default value is removed from the file.
  - Theme: on Omarchy, first an **Omarchy** card ("Follow the Omarchy theme, live.") showing Omarchy's current theme
    in miniature, there only while its `colors.toml` exists and ringed while the window follows it; choosing it
    writes `theme` `omarchy` ([Omarchy](themes.md#omarchy)). While the window follows Omarchy, Follow the system shows
    Off, Off or a theme card leaves Omarchy for that mode, and the saved dark and light themes keep a faint check. On
    Omarchy, following is the Follow the system row's default: its **Reset to default** shows only while the window
    does not follow, and leads back to following.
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
    and adds **Reset**. **Reset page to defaults** takes every override out. While the window follows Omarchy, a
    window colour changes only itself ([Omarchy](themes.md#omarchy)). Save as new theme, Import and Export follow.
- **Terminal:** **Cursor blink** System | On | Off, **Blink cycle** (ms), **Stop blinking after** (s),
  **History lines** (`scrollback_lines`, 0 to 100000, default 10000: lines kept above the screen; new terminals take a
  change, open ones keep theirs),
  **Clipboard writes** and **Clipboard reads** (OSC 52), then the terminal's own colours
  (`terminal_colors`): background, foreground, cursor, selection and the 16 ANSI colours (normal 0–7, bright 8–15),
  then the **Colour scheme** group: a search field, **Import…**, **Follow the window theme**, the
  schemes you imported and 40 built-in ones, with a sample terminal in the highlighted scheme's
  colours (Down and Up preview one in the terminal, Enter or a click keeps it, Escape puts the saved
  colours back). See [colour schemes](terminal.md#colour-schemes).
  In the gpui-ce window the Terminal page has, besides the cursor and clipboard rows:
  - **Ask before closing** and **Close without asking** (`ask_before_closing`, `close_without_asking`).
  - **Terminal colours:** **Background**, **Foreground**, **Cursor** and **Selection** (the keys of
    `terminal_colors`), each a swatch and a field taking `#rrggbb` or `rrggbb`. A row shows what the terminal
    draws: your colour, or the theme's while the key is unset (the cursor then takes the text colour if the theme
    names none, the selection the theme's accent). **Reset** shows while your colour differs from that, and takes
    the key out; the last one takes `terminal_colors` out. Under them the sixteen ANSI colours, **Black** to
    **Bright white**, in the same shape: the file holds them as one list (`ansi`), so the first change writes the
    theme's sixteen with yours in its place, and a **Reset** that leaves the theme's sixteen takes the list out.
    While the window follows Omarchy, a terminal colour changes only itself
    and the rest keeps following ([Omarchy](themes.md#omarchy)).
  - **Colour scheme:** **Follow the window theme** (takes `terminal_colors` out) and the built-in schemes. A scheme
    sets every colour; changing one afterwards keeps the others and marks no scheme.
  - **Ctrl+R** (`history_ctrl_r`) and, under it, **Line editor programs** (`line_input_programs`): names as `ps`
    shows them, separated by spaces. Enter saves, a name over 15 characters or with a slash is refused, an emptied
    field takes the key out, and open panes follow at once.
  - **Worktree folder** (`worktree_folder`).
- **Sessions:** **Session names** a menu of Title: any name, unique | Title and a unique handle | Plain: letters,
  digits, - _ . (`session_names`; changing it renames nothing), **Session lists show** Named | Every tab
  (`session_list`), **Size with several clients** Last typed | Smallest | Largest (`shared_pane_size`), **Terminals at
  most** (`max_terminals`, 8 to 256, default 128; lowering it closes nothing), **Detached windows** Cover | Never
  (`detached_window`), **Commands typed in a pane** a menu of Basic actions; ask for more | Basic actions only | Ask every
  time | Nothing (`pane_commands`; a value chosen here applies at once, while a looser value written into the file waits
  for a yes in the window) and **Session entries in a tab's menu** (`session_menu_entries`: Copy attach command and
  Detach other clients); under Attached terminals **Prefix in an attached terminal** (`attach_prefix`), **Detach key
  without a prefix** (`attach_detach_key`, used only while the prefix is none, greyed out otherwise), **Attaching to
  splits shows** Last focused pane | Picker first (`attach_split_pane`), **Status line** Top | Bottom
  (`attach_status_line`), **Keys after the prefix** tmux's | Fewer (`attach_prefix_keys`) and **Pass copies to the
  outer terminal** (`attach_forward_clipboard`; turning it on in the file waits for a yes in the window); under Session
  server **Keep shells across a server upgrade** (`keep_shells_on_upgrade`). See [sessions](terminal.md#sessions).
  Then the group **After a restart**: **Restore layout** (`restore_layout`, moved here from General), **Saved lines
  per pane** (`restore_scrollback_lines`, 0 to 10,000, default 2,000; 0 saves no output), **Save every**
  (`restore_save_seconds`, 5 to 600 seconds, default 30), **Programs to start again** (`restore_programs`: one row
  per program, its text editable, an emptied row or **Remove** takes it out, and a field under them adds one; the
  text must match a pane's command exactly) and **Start programs and agents** When you first connect | As the server
  starts (`restore_when`). See [restore after a restart](terminal.md#restore-after-a-restart).
- **Editor:** the compose editor's spelling **Dictionary**, **Dictionary folder**, and **Enter after send**.
- **Agents:** **New agent panes** Read + run | Off (`agent_pane_access`); **Notifications** (not with AI features off): **Needs you**, **Done** and **Stopped** each a menu of Card and desktop, Card, Desktop and Nothing (`notify_needs_you`, `notify_done`, `notify_stopped`), **Card stays for** seconds (`notify_card_seconds`) and **Cards in** Bottom right | Top right (`notify_corner`); the agent tools (`agents`), one row
  each with **Remove**, and **Add agent** (type the name, Tab, the command, Enter); then masking status,
  stop/resume actions and named per-pane access switches. Resume permits new agents but does not restore
  revoked pane permissions.
  In the gpui-ce window the Agents page shows **New agent panes** and one row per agent tool: it says whether the
  tool starts in Blocks or shows its own screen, and its field sets or clears the tool's `acp_command` (Enter saves,
  Escape puts the saved text back, an emptied field takes the command out). A tool without one names the adapter to
  install; nothing on the page installs anything. Under each tool, **Resume command** sets or clears its
  `resume_command`: what is typed in a pane that ran the tool, after a restart ("Typed in a pane that ran it, after a
  restart. Empty: a shell. Boltty never guesses one."). Each tool's row has **Remove**, which takes it out of `agents`
  at once. **Add agent**, under the tools, opens **Name** and **Command** in place: Enter or **Done** adds the tool at
  the end of the list, Escape adds nothing, and both fields are needed (256 bytes at most each). The list holds 32
  tools, after which Add agent is gone; to rename a tool, remove it and add it again. "Reset page to defaults" leaves
  the tools alone. The change applies to the open window at once, in the agent picker too. With AI features
  off the tool rows and Add agent are hidden.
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
