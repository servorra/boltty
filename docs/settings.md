# Settings

Open Settings from the title bar's Settings button (the last one), Settings in the
app menu, **Ctrl+,**, or "Settings" in the command palette (Ctrl+Shift+P). It opens on General.
Escape closes it. Inside a field or a colour dialog, Escape cancels that edit first.

The settings of the [config file](config.md) have rows here, and each change is
saved to `config.xml` at once. The footer says "Changes apply and save as you go."
**Open settings file** opens that file in an editor pane. **Reset page to defaults**
sits in the title bar and asks first.

Without a row are the legacy `font_size_pt` and `rails`, and `ai_features_asked`,
which the first-start card writes. Shortcuts are listed on Keys and are not settings.
Rows say so when a change applies later ("Applies to new windows").

Controls: a **switch** flips a boolean (a click anywhere on its row works too).
**Segments** pick one of a few words. A **field** shows the value as the file writes
it: click it, type (Ctrl+A selects all), Enter saves, Escape cancels, and a click
elsewhere keeps what was typed. A **menu** opens a list. A **stepper** changes a
number. A **slider** drags across a range. A value out of range is refused: the
field is marked, the row says why, and the file is not changed.

When `config.xml` is malformed or holds a bad value, the window still opens with
the last good settings; the status line and Settings show the problem with its line. The file is
left alone until you change something here. That change writes a well-formed file.

Settings fits the window: 780 wide and at most 600 high when there is room, shrinking
to keep a 12 px margin in a smaller window (keeping the 200 px section list width, with
the page scrolling). A thin thumb at the right of a long page shows how far down you are.

**Reset to default** shows on a row whose value is not Boltty's default. It removes
the key from the file. It does not write the default back. **Reset page to defaults**
lists each changed row and, after you confirm, removes those keys. It leaves your
own data alone: agent tools, models and model choices, language-server entries you
added, and the compose word list.

## Pages

The section list, in order: General, Accounts & models, Appearance, Terminal, Sessions,
Servers, Editor, Agents, AI help, History, Keys. With AI features off, Accounts & models and AI
help are left out. A window on a Light server keeps both: AI help stays editable and says its changes apply to Full
servers, and Agents is greyed (see [A window on a Light server](terminal.md#a-window-on-a-light-server)).

### General

Layout, then Startup.

**Layout**

| Row | Key | Control |
| --- | --- | --- |
| Tabs | `tab_style` | Top (`horizontal`) or Side (`vertical`). "At the top of the window or down the side." |
| Side tabs | `side_tabs_side` | Left or Right |
| Tools panel | `tools_panel_side` | A menu: Auto (right with side tabs, left with top tabs), Left, Right |
| On the same side | `side_panel_order` | Tabs at the edge (`tabs-outside`) or Tools at the edge (`tools-outside`). Disabled, and the description says so, while the panels sit on different sides |
| Group by project | `tab_groups` | On (`project`) or Off (`none`) |
| Change counts | `change_counts` | Switch. "How many lines a folder's git work tree has changed, on the side tabs and in the input." |
| Window buttons | `window_buttons` | All three (`all`) or As the desktop (`desktop`). "Where the desktop draws no window frame, as in GNOME: all three, or the ones it is set to show." |

**Startup**

| Row | Key | Control |
| --- | --- | --- |
| AI features | `post_ai` | An inverted switch: on while `post_ai` is false. "Agents, Ask and the help panel. Off gives a plain terminal with tabs and splits." On is the default, so Reset shows only while they are off, and Reset takes `post_ai` out and keeps `ai_features_asked`. A server started with `--post-ai` shows the switch off and locked: "Restart the server without --post-ai to turn AI features on: run boltty-cli server restart." |
| New windows open with | `new_window_panes` | One pane (`1`) or Two panes (`2`). "Applies to the next new window. A restored layout keeps its own panes." |
| Animations | `animations` | Switch. "Motion in the window." |
| Smooth scrolling | `smooth_scrolling` | Switch. "The wheel glides lists and the terminal's history. Needs Animations on." |
| Logo at first start | `first_start_logo` | Switch. "Shows Boltty's logo above the prompt in the first tab." |
| Notify after | `notify_after_seconds` | Field, seconds. "A notice when a command runs this long, in seconds." |
| Columns | `columns` | Field. "Width of a new window in characters. Applies to new windows." |
| Rows | `rows` | Field. "Height of a new window in lines. Applies to new windows." |

With Animations on, the window moves gently, on one easing curve and never longer than 320 ms:

- Switches: the knob slides and the track's colour blends from off to on, in 160 ms.
- Segmented switchers (Shell, Agent, Ask; Settings' choices; the tools): the selected plate slides to the new
  segment in 160 ms.
- Theme cards: the check beside the chosen theme fades in, and the old one's fades out, in 160 ms.
- Text fields: the focus ring and border fade in, in 160 ms, when the field takes the keyboard, by a click or a key.
- The caret of the command input and of the editor glides to its new place in 120 ms after a click or a jump (Home,
  End, Ctrl+End); a typed character or an arrow moves it at once. The input's caret blink fades out and back in
  instead of cutting.
- Menus, the palette and other popovers fade in from 4 px toward where they open in 160 ms, and fade out in 100 ms.
- Settings and the close question fade in with the dimmed window behind them in 240 ms, the panel rising 4 px;
  Settings fades out in 160 ms.
- Side tabs projects and Files folders: the rows slide open and shut in 240 ms, clipped, while the chevron turns (a
  Files folder shuts at once).
- The AI features card and the status line's notices slide up 8 px as they fade in, in 240 ms; the card fades out
  where it is in 160 ms.
- The tools panel and the help panel slide in over the panes in 240 ms (the tools panel slides out too); the panes
  take their new room once, when the slide ends.
- Hover on buttons, list rows and tabs: the hover fill fades in, in 160 ms.

A setting changes at once, when you click; only the drawing eases, and a click during a motion turns it from where it
is drawn. Nothing that holds text is ever scaled. With Animations off, or while the window does not have the focus,
every change is drawn in its final place at once and the caret's blink cuts on and off as before. Nothing moves, and
no frames are drawn, once a motion has ended.

With Smooth scrolling on, a wheel notch over Settings, the side tabs or the editor glides the list in 160 ms to the
place it used to jump to, and Page Up and Page Down glide the editor. Another notch during a glide carries on from
where the list is drawn. Over the terminal a notch still moves the history three lines, gliding by pixels and coming
to rest on a whole line, so a selection, a link or a copy takes the same rows as without smooth scrolling. A
touchpad moves the view by its own pixels at once; in the terminal the view settles on the nearest whole line when
the touchpad rests. New output arriving while the view is at the bottom never glides. Smooth scrolling does nothing
while Animations is off, and a window without the focus does not glide.

### Accounts & models

Hidden while AI features are off; also "Accounts & models…" in the palette and the app
menu. Nothing on it is a setting with a default, so it has no Reset page to defaults.
Opening it sends nothing. See [AI features](ai-features.md).

| Card | What it holds |
| --- | --- |
| Anthropic, OpenAI, xAI, Google | **Set up** or **Manage**. The key field, masked, under its description at the card's full width, with **Show** and **Save key** at its end; once stored, "In the system keyring. Boltty cannot show it again." with **Test**, **Replace** and **Remove** (which asks first and takes the provider's models out). A model whose key was set up before this page shows as **Own key** with **Test** and **Replace**. The models a Test listed, each with a switch for Boltty's lists (`ai_models`, at most 32); each switched-on model also shows its **Context window** (in tokens, with Reset when set by you) and its own **Prompt**. Each card ends with the provider's own prompt (`ai_provider_prompts`) |
| Anthropic, xAI | Also a sign-in row (**Sign in with Claude** in your browser, or **Sign in with xAI** with a code entered on xAI's page) with **Sign in** and **Sign out**, and the sign-in's models |
| OpenAI | Also **Continue with ChatGPT** (asks first, then signs in through the browser), the signed-in account with **Sign out**, and the ChatGPT plan's models |
| Local endpoints | **Add endpoint**: Server (LM Studio, Ollama, Other), Address, Token (optional). Each endpoint with **Test** and **Remove**, its models with their switches, **Context window** and **Prompt**, a token field when the server asks for one, and a prompt for local models. Kept in `ai_endpoints` |

The chevron at the right end of a card's header folds the card ("Fold Anthropic") and
unfolds it again ("Unfold Anthropic"), as the side tabs' headers fold. A folded card
keeps **Set up** or **Manage** in its header. A system prompt box starts four lines high
with a placeholder that says what goes there, and grows a line at a time with its text
up to six lines, then scrolls.

Without a system keyring the four provider cards are off. In a window for another
machine the page is greyed.

### Appearance

Panels, then Text, Window, Theme, Corners, Window colours, and Your own themes.

**Panels**

| Row | Key | Control |
| --- | --- | --- |
| Tools panel | `tools_panel` | On or Off. "A panel beside the panes. Ctrl+Shift+B shows it or puts it away; General says which side it is on." |
| Files | `tools` | Switch. Writes the `tools` list. The first of these four carries Reset for the whole list |
| Changes | `tools` | Switch |
| Recent | `tools` | Switch |
| Agents | `tools` | Switch. Hidden while AI features are off. The list keeps what it already says about Agents |
| Command input | `command_input` | Editor or Classic. Sets the mode new panes start in and switches open panes; a single pane can be switched with its own Classic switch under the pane without changing this setting |
| Blocks | `block_style` | Quiet or Cards. "Quiet lines between commands, or each command framed as a card." |
| Status line | `status_line` | Show or Hide. "Session, server and masking, in one row at the bottom." |
| Side tab lines | `side_tab_lines` | Git graph, Quiet, Trace, Cards, Off |
| Files tree lines | `files_tree_lines` | Git graph, Quiet, Trace, Off |

**Text**

| Row | Key | Control |
| --- | --- | --- |
| Font size | `font_size` | Stepper, 8 to 32. "Ctrl + and Ctrl - change it for one window." Reset also removes `font_size_pt` |
| Terminal font | `font_family` | Menu of installed monospace families, plus the bundled ones. "Used in every terminal pane." |
| Ligatures | `font_ligatures` | Switch. "Draw pairs such as -> and != as one glyph, in fonts that have them. Each character keeps its own cell." |
| Interface font | `ui_font_family` | Field. "Used for menus, tabs and Settings." |
| Cell width | `cell_width_scale` | Field, 1 to 2. "Wider cells space the letters out, as in Ptyxis." |
| Line height | `cell_height_scale` | Field, 1 to 2. "Taller rows space the lines out, as in Ptyxis." |

**Window**

| Row | Key | Control |
| --- | --- | --- |
| Opacity | `opacity` | Slider, 0.5 to 1, step 0.01. "How much of the desktop shows through." |

**Theme**

On Omarchy, while `colors.toml` of the current theme is there, an **Omarchy theme** row
with an **Omarchy** card is first: "Follow the Omarchy theme, live." Choosing it writes `theme` `omarchy`
and nothing else. It is ringed while the window follows it.

| Row | Key | Control |
| --- | --- | --- |
| Follow the system | `theme` | On (`system`) or Off (`dark` or `light`, the mode the window shows now). "Use one theme in dark mode and another in light mode." While the window follows Omarchy, this row shows Off. On Omarchy, Reset writes `omarchy` again while that theme file is there, and does not remove `theme_dark` or `theme_light` |
| Dark theme | `theme_dark` | Cards, the built-ins in picker order, then your own dark themes. Arrows preview a theme in the window behind Settings without saving. Enter keeps it. Escape puts the saved one back. A click saves it. While following Omarchy, the saved theme keeps a faint check |
| Light theme | `theme_light` | The same, for light themes |

**Corners**

| Row | Key | Control |
| --- | --- | --- |
| Corner roundness | `corner_roundness` | Square, Subtle, Default, Round. "How round buttons, fields, menus, cards and dialogs are. Terminal text and lines stay as they are." Default is checked when the file has no key |

**Window colours**

One row per colour token of the theme in use, in the token order of
[the config file](config.md#appearance): a swatch and a hex field. The label is the
token in words (`muted_foreground` is "Muted foreground"). Reset shows while the
file overrides that token, and takes that token out. Reset page to defaults takes
every override out (`colors`). While the window follows Omarchy, a window colour
changes only itself.

Click a swatch to open its colour picker. Enter or Apply saves. Escape or Cancel
leaves it.

**Your own themes**

| Row | Writes | What it does |
| --- | --- | --- |
| Save as new theme | a theme file, then `theme_dark` or `theme_light` | Asks for a display name and a file name (letters, digits, `-` and `_`). Copies the edited theme. Built-ins are never overwritten |
| Import | a theme file, then the matching theme key | Asks for a source file and a new file name. Copies the bytes. An existing destination is refused |
| Export | a new file | Writes the theme in use. An existing destination is refused |

These buttons handle themes, not the whole settings file.

### Terminal

**Cursor**

| Row | Key | Control |
| --- | --- | --- |
| Cursor blink | `cursor_blink` | System, On, Off. "System follows the GNOME setting." |
| Blink cycle | `cursor_blink_time_ms` | Field, milliseconds. "One full blink, shown and hidden, in milliseconds." |
| Stop blinking after | `cursor_blink_timeout_s` | Field, seconds. "Seconds after the last key press." |

**History**

| Row | Key | Control |
| --- | --- | --- |
| History lines | `scrollback_lines` | Field, 0 to 100000. "Lines kept above the screen, 0 to 100000. New terminals take a change; open ones keep theirs." |

**Copy mode**

| Row | Key | Control |
| --- | --- | --- |
| Keyboard copy mode | `window_copy_mode` | Switch. "Ctrl+Shift+X moves a cursor over a pane's output to select and copy. Off, the keys reach the program." |
| Copy mode keys | `copy_keys` | vi, emacs. "The keys copy mode takes here and in an attached terminal." |

**Keys**

| Row | Key | Control |
| --- | --- | --- |
| Extended keys | `extended_keys` | Switch. "Programs that ask can tell Shift+Enter, Ctrl+Enter and Esc apart. New terminals take a change." |

**Clipboard**

| Row | Key | Control |
| --- | --- | --- |
| Clipboard writes | `osc52_write` | Switch. "Programs in the terminal may copy text (OSC 52)." |
| Clipboard reads | `osc52_read` | Switch. "Programs in the terminal may read what you copied." |

**Closing**

| Row | Key | Control |
| --- | --- | --- |
| Ask before closing | `ask_before_closing` | Switch. "Ask before a close that would end a running program, an agent or a draft." |
| Close without asking | `close_without_asking` | Field, names separated by spaces. "Programs whose end loses nothing." |

**Terminal colours**

| Row | Key | Control |
| --- | --- | --- |
| Background | `terminal_colors` `background` | Swatch and hex field (`#rrggbb` or `rrggbb`). "Behind the terminal's text; the theme's until changed here." |
| Foreground | `terminal_colors` `foreground` | "Text a program gives no colour of its own." |
| Cursor | `terminal_colors` `cursor` | "The cursor; the theme's, or the text colour, until changed here." |
| Selection | `terminal_colors` `selection` | "Behind selected cells." |
| Black to Bright white | `terminal_colors` `ansi` | Sixteen rows, in ANSI order. "One of the terminal's sixteen colours." The file holds them as one list |

A row shows what the terminal draws: your colour, or the theme's while the key is
unset. Reset shows while your colour differs from that, and takes that colour out.
The last one takes `terminal_colors` out. While the window follows Omarchy, a
terminal colour changes only itself.

**Colours**

| Row | Key | Control |
| --- | --- | --- |
| Colour scheme | `terminal_colors` | A list: Follow the window theme (takes `terminal_colors` out), then the 40 built-in schemes. A scheme sets every colour. Changing one afterwards keeps the others and marks no scheme |

**History search**

| Row | Key | Control |
| --- | --- | --- |
| Ctrl+R | `history_ctrl_r` | Panel unless the shell binds it, Always the panel, or Always the shell |
| Line editor programs | `line_input_programs` | Field. "Programs the command input also edits lines for, besides the ones Boltty knows. Names as ps shows them, separated by spaces." Enter saves. A name over 15 characters or with a slash is refused. An emptied field takes the key out |

**Worktrees**

| Row | Key | Control |
| --- | --- | --- |
| Worktree folder | `worktree_folder` | Field. "Where a new worktree goes: {repository} is the repository's folder, {branch} the branch." It must hold `{branch}` |

### Sessions

**Sessions**

| Row | Key | Control |
| --- | --- | --- |
| Session names | `session_names` | Menu. "What a name may be. Changing it renames nothing." Title: any name, unique (`title`), Title and a unique handle (`title_and_handle`), or Plain: letters, digits, - _ . (`plain`). With a handle, the row also says how many sessions have none ("1 session has no handle: only its id finds it."): those whose name does not fit a handle. Renaming one to letters, digits, - _ . gives it one |
| Session lists show | `session_list` | Named or Every tab. "In boltty-cli ls and the pickers." |
| Size with several clients | `shared_pane_size` | Last typed, Smallest or Largest. "Which client sets a pane's size." |
| Terminals at most | `max_terminals` | Field, 8 to 256. "8 to 256. Lowering it closes nothing." |
| Detached windows | `detached_window` | Cover or Never. "When another client detaches this window from a session: cover it with Show here, or never detach." |

**From inside a pane**

| Row | Key | Control |
| --- | --- | --- |
| Commands typed in a pane | `pane_commands` | Menu. "The basic actions: list, rename this tab, create, switch, detach. Never your full rights. With Nothing, such a command counts as an agent." Basic actions; ask for more, Basic actions only, Ask every time, or Nothing |
| Session entries in a tab's menu | `session_menu_entries` | Switch. "Copy attach command and Detach other clients." |

**Attached terminals**

How `boltty-cli attach` behaves in a terminal (see [attaching from another terminal](terminal.md#attaching-from-another-terminal)).
Each applies from the next attach.

| Row | Key | Control |
| --- | --- | --- |
| Prefix in an attached terminal | `attach_prefix` | Field. "A Ctrl chord, or none. From the next attach." Ctrl with a letter, Space or `\`, or `none`. For Ctrl+I or Ctrl+M the field says "A terminal sends Ctrl+I as Tab. Choose another." (Enter for Ctrl+M). Another text says "Takes Ctrl with a letter, Space or \, or none." |
| Detach key without a prefix | `attach_detach_key` | Field. "Used only when the prefix is none." Locked while a prefix is set. Says "Takes Ctrl with a letter, Space or \." for a bad chord |
| Attaching to splits shows | `attach_split_pane` | Last focused pane or Picker first. "An attached terminal draws one pane at a time." |
| Status line | `attach_status_line` | Top or Bottom. "Where an attached terminal shows the session, its flags and the computer's name." |
| Keys after the prefix | `attach_prefix_keys` | tmux's or Fewer. "tmux's adds o and the arrows for the session's other panes, and ? for the keys." |
| Pass copies to the outer terminal | `attach_forward_clipboard` | Switch. "Lets a program's copy reach the clipboard of the terminal you attached from. Reading it is never passed on." Turning it on in the file waits for a yes in the window |

**Session server**

| Row | Key | Control |
| --- | --- | --- |
| Keep shells across a server upgrade | `keep_shells_on_upgrade` | Switch. "Off: an update ends every shell, after a warning." |

**Windows**

Each applies when a window starts (see [Windows](terminal.md#windows)).

| Row | Key | Control |
| --- | --- | --- |
| Windows show | `window_tabs` | Own tabs or Every tab. "Own tabs: each window its own, as GNOME Terminal does. Every tab: every window shows all of them." With Every tab the move, merge and reopen entries are left out and closing a window keeps no closed window |
| Reopen windows at start | `reopen_windows` | Switch. "Starting Boltty with no window open brings back the windows that were open when the last one closed." Off: only the one closed last |

**Logs**

What every server's logs share. Whether a server logs, and what, is its own **Logs** row on [Servers](#servers).

| Row | Key | Control |
| --- | --- | --- |
| Log folder | `log_folder` | Field. "Each server logs in a folder of its own under it. Empty: the state folder's boltty/logs." An absolute folder, or "Log folder takes an absolute folder, such as /srv/boltty-logs."; emptying it removes the key |
| Log file size | `log_file_mib` | Field, 1 to 4096. "MiB. A file that reaches it moves aside as .1, .2 and so on; nothing is deleted." |
| Keep logs for | `log_keep_days` | Field, 0 to 36500. "Days. 0 keeps every log; otherwise older session folders go when the server starts." |

**Kept output**

What the session server keeps in memory of what programs print, for scripts and agents to read (see
[the agent API](agent-api.md)). It is not the pane's scrollback. A change reaches open panes at once.

| Row | Key | Control |
| --- | --- | --- |
| Shell output | `shell_output_mib` | Field, 1 to 8. "MiB, 1 to 8, for each pane with your shell. More lets scripts and agents read further back and takes more memory. Your scrollback is not part of it." Another number: "Shell output takes a number from 1 to 8." |
| Finished commands' output | `finished_output_mib` | Field, 0 or 16 to 4096. "MiB for each pane, 16 to 4096; 0 is no limit. For commands scripts and agents start in a pane: past it the oldest output goes and can no longer be read, exit codes stay." Another number: "Finished commands' output takes 0 (no limit) or a number from 16 to 4096." |

**After a restart**

With Restore layout off, the other rows in this group cannot change.

| Row | Key | Control |
| --- | --- | --- |
| Restore layout | `restore_layout` | Switch, first in this group. "Bring back tabs, splits, names and folders." |
| Saved lines per pane | `restore_scrollback_lines` | Field, 0 to 10000. "0 to 10,000; 0 saves no output. Known secrets are masked before saving; one Boltty does not recognise is saved as printed." |
| Save every | `restore_save_seconds` | Field, 5 to 600 seconds. "Seconds, 5 to 600. Also when you leave and when the server stops." |
| Bring back coding agents | `restore_agents` | Menu: Off, Only those started from Boltty, or Also those I typed (the default). "Each comes back through its Resume command." Under it, one line for each agent that has neither command: "NAME · No Resume command: comes back as a shell", with **Set in Agents**, which opens Settings > Agents with the keyboard in that agent's Resume command. No lines with Off |
| Programs to start again | `restore_programs` | One field per command, with Remove, then Add a program. At most 32. Each is trimmed, at most 256 bytes, with no control characters. An emptied field removes it. With none: "None. A restored pane starts nothing. Exactly as typed, e.g. cargo watch -x check." With some: "A pane running exactly one of these gets it typed at its new prompt. A pane's menu adds to this list." Add a program says "Exactly as typed, e.g. cargo watch -x check." |
| Start programs and agents | `restore_when` | When you first connect or As the server starts. "Typed into the new shells." |

### Servers

The session server instances (see [More than one server](sessions.md#more-than-one-server)): one card per server, `main`
first and then the others by name, at most 16. Also **Servers…** in the app menu and the command palette, with no
shortcut. Above the cards: "Restart keeps the shells running. Reset… ends them and starts afresh. Stopping a server
ends its shells too."

A card's head shows the name, the profile (Full or Light), the state in words with a dot (`Running 2.5.0 · pid 1234 ·
up 5 h 12 min`, `Stopped`, or `Another build: 2.4.0 runs, 2.5.0 is installed`) and the pane count, then its buttons:

| State | Buttons, left to right |
| --- | --- |
| Running | **Open window** (main button), Stop, Restart, and the menu |
| Another build runs | **Update** (main button), Open window, Stop, Restart, and the menu |
| Stopped | **Start** (main button), Open window (it starts the server), and the menu |

The menu holds **Reset…** and **Remove…**. Reset… is greyed while the server is stopped ("Nothing to reset: it is
stopped."). Remove… is greyed for `main` ("main cannot be removed.") and while the server has panes ("Stop it first:
boltty-cli --instance NAME server stop"). Restart asks nothing and keeps the shells; the card then says
`Session server restarted (version V). N shells kept running.` Stop, Reset… and Remove… ask first and start on
**Keep it**; Remove deletes the server's entry, its saved layout and its saved conversations, and keeps its logs.

The chevron opens the card's rows:

| Row | Key | Control |
| --- | --- | --- |
| Profile | `profile` (`main`), or the instance's `profile` | Full or Light. Full to Light on a server where agents run in Blocks view asks first ("Make NAME a Light server?", starting on **Keep Full**); the switch applies to a running server at once |
| Start with login | none: the server's systemd user unit | Switch. Shows what `systemctl --user is-enabled` says about `boltty-server.service` (`main`) or `boltty-server@NAME.service`, and enables or disables it |
| Logs | `log` (`main`), or the instance's `log` | Off, Commands, or Commands and output. Default: Off on a Full server, Commands and output on a Light one |
| Terminals at most | `max_terminals` (`main`), or the instance's | Field, 8 to 256. Out of range the row says "Terminals at most takes a number from 8 to 256." |
| Driven from | the instance's `driven_from` | One switch per other server: "OTHER may drive NAME" |
| Windows | none | While the server runs: Reopen closed window… for the window's own server |

**Add a server…** under the cards asks a name and a profile, Light selected first. The field says what is wrong while
you type ("An instance name has 1 to 32 lower-case letters, digits and '-', and starts with a letter." or "There is
already a server named NAME."), and Add server stays off until the name is good. The new server is stopped until you
press Start or Open window. At 16 servers it is greyed: "At most 16 instances." **Reset page to defaults** puts each
server's Logs and Terminals at most back and leaves the list, the profiles, Start with login and Driven from alone.

### Editor

Text, Indentation, Editing, Saving, Files, Language servers, Git, then Compose.

| Row | Key | Control |
| --- | --- | --- |
| Font | `editor_font_family` | Menu. "The editor's font; by default the terminal's." Shows "Same as terminal" while unset |
| Size | `editor_font_size` | Stepper, 6 to 72. "The editor's text size; by default the terminal's." |
| Soft wrap | `editor_soft_wrap` | Off or On |
| Line numbers | `editor_line_numbers` | On, Relative, Off. "Relative counts from the cursor's line." |
| Tab size | `editor_tab_size` | Stepper, 1 to 16. "Columns per indentation step." |
| Indent with | `editor_insert_spaces` | Spaces or Tabs. "What Tab and auto-indent put in." |
| Detect from the file | `editor_detect_indentation` | Switch. "A file indented another way keeps its own indentation." |
| Close brackets and quotes | `editor_auto_close` | Switch. "Typing an opening bracket or quote adds its closing one." |
| Undo groups typing within | `editor_undo_group_ms` | Field, 200 to 5000. "Letters typed this close together, in milliseconds, undo as one step." |
| Format on save | `editor_format_on_save` | Switch. "The language server formats the file as it is saved." |
| Formatting may take | `editor_format_timeout_ms` | Field, 500 to 10000. "After this long, in milliseconds, the file is saved as it is." |
| Trim trailing spaces | `editor_trim_trailing_spaces` | Switch |
| End with a newline | `editor_final_newline` | Switch. "A saved file ends with a line break." |
| Files that are not UTF-8 | `editor_non_utf8` | Open read-only or Don't open |
| Colours up to | `editor_syntax_limit_mib` | Field, 1 to 64. "Larger files open without colours, in MiB." |
| Colours on lines up to | `editor_long_line_bytes` | Field, 1000 to 200000. "Longer lines are drawn without colours, in bytes." |

**Language servers**

| Row | Key | Control |
| --- | --- | --- |
| Restart a crashed server | `lsp_restarts` | Field, 0 to 20 |
| Restarts counted within | `lsp_restart_minutes` | Field, 1 to 30 |
| Completions after typing | `lsp_completion_delay_ms` | Field, 0 to 1000 |
| Hover after | `lsp_hover_delay_ms` | Field, 100 to 3000 |
| Stop a server with no files | `lsp_idle_stop_s` | Field, 5 to 3600 |

Then one row per language, named as people write it (C++, C#, JavaScript, and so
on). The row shows the command Boltty would start, whether `PATH` finds it, and
Edit or Set command. The button opens the settings file. The page only looks the
program up. It never starts a server, and Boltty never installs one. Reset on a
language takes that language out of `language_servers`, so Boltty's default comes
back. Reset page to defaults leaves entries you added.

**Git**

| Row | Key | Control |
| --- | --- | --- |
| Marks in the gutter | `editor_git_marks` | Switch. "Added, changed and removed lines against the last commit." |

**Compose**

| Row | Key | Control |
| --- | --- | --- |
| Check spelling | `compose_spell_check` | Switch. "Mark misspelled words in the compose box. Text over a shell's prompt is never checked." |
| Dictionary | `compose_dictionary` | Field. "The spelling language of the compose box, as its dictionary files are named." |
| Dictionary folder | `compose_dictionary_dir` | Field. "Where the spelling dictionaries are (NAME.aff and NAME.dic)." |
| Enter after sending | `compose_send_enter` | Switch. "Press Enter after the draft is sent to a program, or run it from the input. Never in an agent's own screen." |

### Agents

With AI features off, the page keeps **New agent panes** and hides Notifications,
the tool rows and Add agent.

**New panes**

| Row | Key | Control |
| --- | --- | --- |
| New agent panes | `agent_pane_access` | Read + run or Off. "What an agent started in a new pane may do." |

**Notifications**

A desktop notification goes out only while the window is not focused.

| Row | Key | Control |
| --- | --- | --- |
| Needs you | `notify_needs_you` | Menu: Card and desktop, Card, Desktop, Nothing. "When an agent asks for a permission or a hook question waits." |
| Done | `notify_done` | The same menu. "When an agent's turn ends." |
| Stopped | `notify_stopped` | The same menu. "When an agent exits with an error or is stopped." |
| Card stays for | `notify_card_seconds` | Field, 2 to 60. "Seconds a done or stopped card stays, 2 to 60; the pointer on it holds it." |
| Cards in | `notify_corner` | Bottom right or Top right |

**Agent tools**

One row per tool in `agents`. The row's title is the tool's name. The field sets or
clears `acp_command`. Enter saves. Escape puts the saved text back. An emptied field
takes `acp_command` out. A tool with one "Starts in Blocks: Boltty draws its turns.
Empty the field to show its own screen instead." A tool without one names the
adapter to install. Nothing on the page installs anything. Under each tool,
**Resume command** (`resume_command` of the tool) sets or clears what is typed in a pane that ran it, after a restart:
"Typed in a pane that ran it, after a restart. Empty: a shell. Boltty never guesses one." For example
`claude --continue`. **Resume this pane's conversation** (`resume_conversation_command`) is used instead when Boltty
knows which conversation the pane had open; it must hold `{conversation}` once, as a word of its own ("Write
{conversation} where the conversation's id goes."), for example `claude --resume {conversation}`. Codex and Antigravity
cannot say which conversation they have open, so their row says "NAME does not tell its conversation yet." While one of
these two fields is empty and the tool's command is just `claude`, `codex` or `pi` (with a path if you gave one), a
button beside it, such as **Use claude --continue**, writes the command it names into that field. Boltty writes none by
itself. **Remove** takes that
tool out of `agents` at once. There is no Reset on a tool: the list is your own
data.

**Add agent**, under the tools, opens Name and Command in place. Enter or Done adds
the tool at the end of the list. Escape adds nothing. Both fields are needed (256
bytes at most each). The list holds 32 tools, after which Add agent is gone. To
rename a tool, remove it and add it again. Reset page to defaults leaves the tools
alone. With AI features off, the tool rows and Add agent are hidden.

### AI help

Hidden while AI features are off. The model choices are your own data: no Reset, and
Reset page to defaults leaves them alone.

**Which model answers**

| Row | Key | Control |
| --- | --- | --- |
| Default model | `ai_default` | Menu of your models. Shows None while unset. "Used wherever no other model is chosen below." |
| Ask in the input | `ai_ask_model` | Menu. Shows Same as default while unset. "Proposes a command into the input." |
| Help panel | `ai_panel_model` | Menu. Shows Same as default while unset. "Explains and answers beside the pane." |

**Add or change models** (`ai_accounts`): the **Accounts & models** button opens that
page, where models, keys and sign-ins are added. The menus above list the models
switched on there.

**System prompts**

Each level has a prompt box and a **Preview** button that shows the exact system text the
session server sends for Ask or the help panel (with locked parts marked and replaced
levels struck through). Reset page to defaults leaves the Ask and Help panel prompts alone.

| Row | Key | Control |
| --- | --- | --- |
| Boltty's default prompt | `ai_default_prompt` | Prompt box. "What every answer starts from: where the assistant is and a few rules. The tools and the answer form are added after it and cannot be edited away." |
| Global prompt | `ai_system_prompt`, `ai_system_prompt_mode` | Prompt box with Add or Replace. "Added for every model, after Boltty's default prompt." |
| Ask in the input | `ai_ask_prompt`, `ai_ask_prompt_mode` | Prompt box with Add or Replace. "Added only when Ask answers." |
| Help panel | `ai_panel_prompt`, `ai_panel_prompt_mode` | Prompt box with Add or Replace. "Added only when the help panel answers." |

**What the model is sent**

| Row | Key | Control |
| --- | --- | --- |
| Shell and folder | `ai_send_shell_folder` | Switch. "The shell's name, the current folder and its git branch." |
| Recent output | `ai_context_lines` | Stepper, 0 to 2000, step 10. "The last lines of the pane, sent with each question. 0 sends none. Secrets are always hidden first." |
| Attached block | `ai_block_lines` | Field, 10 to 5000 |

**Waiting**

| Row | Key | Control |
| --- | --- | --- |
| Connect | `ai_connect_timeout_s` | Field, 1 to 60 |
| First word | `ai_first_word_timeout_s` | Field, 5 to 600. "A local model may load first." |
| Between words | `ai_idle_timeout_s` | Field, 5 to 600 |
| Whole answer | `ai_answer_timeout_s` | Field, 30 to 3600 |

**Answers**

| Row | Key | Control |
| --- | --- | --- |
| Longest answer | `ai_answer_kib` | Field, 4 to 1024 |
| Most tokens asked for | `ai_max_tokens` | Field, 256 to 65536 |
| Retries | `ai_retry_max` | Field, 0 to 8. "How many times a rate-limited question is tried again, waiting as the provider asks." |

**Tools**

| Row | Key | Control |
| --- | --- | --- |
| Tool turns | `ai_tool_turns` | Field, 0 to 10. "The most rounds of reading the pane's screen, blocks and folder before a model must answer. 0 turns the reading off; proposing a command still works." |

**Compaction**

| Row | Key | Control |
| --- | --- | --- |
| Auto-compact | `ai_auto_compact` | Switch. "Summarise a long conversation instead of cutting it. Off: nothing is compacted or trimmed, and a full window stops the question until you press Compact now." |
| Compact at | `ai_compact_at` | Field, 50 to 95, percent of the context window |
| Keep the latest | `ai_compact_keep_tokens` | Field, 1000 to 100000, tokens |
| Compact after idle | `ai_compact_idle_minutes` | Field, 0 to 240, minutes. 0 turns it off |
| Idle needs at least | `ai_compact_idle_share` | Field, 10 to 95, percent of the context window |

**Saved conversations**

| Row | Key | Control |
| --- | --- | --- |
| Keep conversations | `ai_conversation_days` | Field, 1 to 365, days |
| Conversations size | `ai_conversation_mib` | Field, 8 to 1024, MiB |

### History

| Row | Key | Control |
| --- | --- | --- |
| Save history | `history` | Switch. "Keep commands and their output on this computer." |
| Keep for | `history_days` | Field. "Days of saved history. Zero keeps everything." |
| Output per command | `history_output_kib` | Field. "The output saved with each command, in KiB." |

### Keys

Read only. One card per shortcut, the key on the right. The keys come from the
window's own key table. There is no config key, and nothing here is saved. With AI
features off, the agent shortcuts are left out. Escape is listed last, as Close
Settings, because it is Settings' own key.

| Row | What it does |
| --- | --- |
| Settings | Open or close this panel |
| Command palette | Find any command by name |
| New tab | Start a shell in a new session |
| Next session | Switch to the next session |
| Switch project | Pick a project; its last tab comes forward |
| Move tab up | Move the tab, or the project whose header has the keyboard, up the side tabs |
| Move tab down | Move the tab, or the project whose header has the keyboard, down the side tabs |
| Split columns | Put a new pane beside the current one |
| Split rows | Put a new pane below the current one |
| Close pane | Close the current pane |
| Pane to the left | Move to the pane beside the current one |
| Pane to the right | Move to the pane beside the current one |
| Pane above | Move to the pane over the current one |
| Pane below | Move to the pane under the current one |
| Copy | Copy the selected text |
| Paste | Paste into the focused pane |
| Copy mode | Move through the focused pane's output with the keyboard, to select and copy. Hidden while Keyboard copy mode is off |
| Find | Search the focused pane's output |
| Open file | Open a file in the editor |
| Compose | Write a long prompt, then send it to the pane |
| Tools panel | Show or hide the tools panel |
| Larger text | Increase text size for this window |
| Smaller text | Decrease text size for this window |
| Reset zoom | Return to the saved text size |
| Block cards | Move the keyboard between the focused pane's commands |
| Window controls | Move the keyboard from the pane to the window's buttons |
| Start an agent | Pick an agent to run in a pane. Hidden with AI features off |
| Ask for a command | Switch the focused pane's input to Ask and back. Hidden with AI features off |
| Help panel | Open or close the help panel beside the panes. Hidden with AI features off |
| Pane agent access | Toggle agent access for the focused pane. Hidden with AI features off |
| Stop agents | Revoke agent access and cancel pending waits. Hidden with AI features off |
| Close Settings | Cancel an edit first, or close this panel. Escape |

An action with two chords shows both, joined with " or ".

Every page scrolls with the wheel or Page Up and Page Down. Hand edits of the file
are checked every 500 ms.

<!-- sources: crates/boltty/src/settings.rs (Page, page_reset, reset_row, panel_place), crates/boltty/src/settings/pages/general.rs, crates/boltty/src/settings/pages/accounts.rs, crates/boltty/src/settings/pages/appearance.rs, crates/boltty/src/settings/pages/terminal.rs, crates/boltty/src/settings/pages/sessions.rs, crates/boltty/src/settings/pages/editor.rs, crates/boltty/src/settings/pages/agents.rs, crates/boltty/src/settings/pages/ai_help.rs, crates/boltty/src/settings/pages/history.rs, crates/boltty/src/settings/pages/keys.rs, crates/boltty/src/settings/pages/themes.rs, crates/boltty/src/settings/pages/language_servers.rs, crates/boltty/src/motion.rs, crates/boltty/src/tokens.rs (SETTINGS_PANEL_WIDTH, SETTINGS_PANEL_MAX_HEIGHT, SETTINGS_FOOTER_TEXT, SETTINGS_POLL_MS, MOTION_FAST_MS, MOTION_MEDIUM_MS, MOTION_SLOW_MS), crates/boltty/src/window_theme.rs (token_label, chosen_id, PICKER_DARK, PICKER_LIGHT), crates/boltty-state/src/config.rs (DEFAULTS, Roundness, NotifyWay, TOOLS, LineStyle), crates/boltty-state/src/editor_config.rs, crates/boltty-state/src/ai_config.rs, crates/boltty-cli/src/server_command.rs -->
