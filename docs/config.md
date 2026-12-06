# Configuration

Every setting has a row in Settings (Ctrl+, or the gear in the title bar; see
[Settings](settings.md)), and each change is saved at once, so the file below never needs
editing by hand. It stays readable and may be edited: Boltty checks it every 500 ms and applies
a good edit live.

Boltty reads its settings from `$XDG_CONFIG_HOME/boltty/config.xml`, or
`$HOME/.config/boltty/config.xml` if XDG_CONFIG_HOME is unset or empty.
`boltty --config PATH` selects another file. A missing default file means the defaults; a
missing explicit file is an error.

The file is XML: one root element `<boltty version="1">` and one element per setting, named
exactly as the key in the table below, the value as its text. Booleans are `true` or `false`;
integers are written in decimal; numbers in decimal without an exponent (`0.85`, `1.25`, `18`);
strings as text (`&amp;`, `&lt;` and `&gt;` for `&`, `<` and `>`). Lists and objects have their
own elements, as in the example. Comments, blank lines and the XML declaration are allowed. A
setting that is left out has its default.

**Migration from config.json.** Boltty 1.6 and older kept the settings in JSON. On the first
start with that old file and no `config.xml` beside it, Boltty migrates it: it writes
`config.xml` with the same values and renames the old file to `config.json.migrated`, unchanged.
Migration turns the legacy `font_size_pt` P into `font_size` P × 4/3 and `rails` into
`tools_panel` (`on` / `off`), unless the modern key is also there (it wins). With both files
present nothing is migrated. `--config` never migrates; an explicit path ending in `.json` is
still read and written in the old JSON format (migration aside, Boltty never writes JSON).

**An unknown key is not an error.** A top-level key Boltty does not read, such as a misspelt one or one from
another version, is ignored and the rest of the file applies. The status line and the error output name it with its
line, for example `Unknown setting "frobnicate" (line 5) in the config file is ignored; remove it or check its
spelling` (the first three of several, then how many more; a long name is cut, and control characters in it are
not shown). Saving from Settings keeps the element as you wrote it. A field Boltty does not read inside an entry of
`agents`, `ai_models` or `language_servers` is still an error.

**A setting Boltty removed goes quietly.** If the file still holds a setting that an earlier Boltty had and removed,
nothing is said about it: when Boltty next loads its settings, at a start, it takes that element or key out of the file
and leaves every other byte as it was (comments, order, spacing). A file that is read-only or a symbolic link, or that
does not load for another reason, is left as it is. Names Boltty never had, such as misspelt ones, are still named and
stay in the file. A colour Boltty removed that one of your own [theme files](themes.md) still holds goes the same way.

**A bad file never stops Boltty.** When `config.xml` is not well-formed, or a setting holds a bad
value, the window opens with the last good settings (the defaults at a cold start) and Settings
shows the problem with its line (`config.xml line 4: ...`). The file is left as it is until
you change something in Settings; that change writes a well-formed file from the last good
settings plus the change. A file you may not read is treated the same way: Boltty starts with the defaults.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<boltty version="1">
  <post_ai>false</post_ai>
  <restore_layout>true</restore_layout>
  <restore_scrollback_lines>2000</restore_scrollback_lines>
  <restore_save_seconds>30</restore_save_seconds>
  <restore_programs><program>cargo watch -x check</program></restore_programs>
  <restore_when>connect</restore_when>
  <new_window_panes>1</new_window_panes>
  <animations>true</animations>
  <notify_after_seconds>10</notify_after_seconds>
  <columns>80</columns>
  <rows>24</rows>
  <theme>system</theme>
  <theme_dark>graphite-dark</theme_dark>
  <theme_light>graphite-light</theme_light>
  <tab_style>horizontal</tab_style>
  <tab_groups>project</tab_groups>
  <side_tabs_side>left</side_tabs_side>
  <tools_panel_side>auto</tools_panel_side>
  <side_panel_order>tabs-outside</side_panel_order>
  <tools_panel>on</tools_panel>
  <tools><tool>files</tool><tool>changes</tool><tool>recent</tool><tool>agents</tool></tools>
  <command_input>editor</command_input>
  <block_style>quiet</block_style>
  <status_line>show</status_line>
  <side_tab_lines>graph</side_tab_lines>
  <files_tree_lines>graph</files_tree_lines>
  <corner_roundness>default</corner_roundness>
  <font_size>13</font_size>
  <font_family>Geist Mono</font_family>
  <ui_font_family>Geist</ui_font_family>
  <cell_width_scale>1</cell_width_scale>
  <cell_height_scale>1.25</cell_height_scale>
  <opacity>1</opacity>
  <colors>
    <accent>#3a7bd5</accent>
  </colors>
  <cursor_blink>system</cursor_blink>
  <cursor_blink_time_ms>1200</cursor_blink_time_ms>
  <cursor_blink_timeout_s>10</cursor_blink_timeout_s>
  <osc52_write>true</osc52_write>
  <osc52_read>false</osc52_read>
  <ask_before_closing>true</ask_before_closing>
  <close_without_asking><program>less</program><program>man</program><program>more</program><program>top</program><program>htop</program><program>btop</program></close_without_asking>
  <change_counts>true</change_counts>
  <terminal_colors>
    <background>#111111</background>
    <foreground>#fafafa</foreground>
    <cursor>#fafafa</cursor>
    <ansi>
      <color>#2b2b2b</color>
      <color>#f0716a</color>
      <color>#4ec27a</color>
      <color>#e2b64f</color>
      <color>#5e9cf0</color>
      <color>#c586e8</color>
      <color>#3fc4c0</color>
      <color>#cccccc</color>
      <color>#7a7a7a</color>
      <color>#ff8d86</color>
      <color>#6fd894</color>
      <color>#f0cd6e</color>
      <color>#82b4ff</color>
      <color>#d8a2f5</color>
      <color>#62d6d2</color>
      <color>#f5f5f5</color>
    </ansi>
  </terminal_colors>
  <compose_dictionary>en_US</compose_dictionary>
  <compose_dictionary_dir>/usr/share/hunspell</compose_dictionary_dir>
  <compose_spell_check>true</compose_spell_check>
  <compose_send_enter>false</compose_send_enter>
  <agent_pane_access>read+run</agent_pane_access>
  <notify_needs_you>card-and-desktop</notify_needs_you>
  <notify_done>card-and-desktop</notify_done>
  <notify_stopped>card-and-desktop</notify_stopped>
  <notify_card_seconds>8</notify_card_seconds>
  <notify_corner>bottom-right</notify_corner>
  <agents>
    <agent><name>Claude Code</name><command>claude</command></agent>
    <agent><name>Codex</name><command>codex</command></agent>
    <agent><name>Pi</name><command>pi</command></agent>
  </agents>
  <history>true</history>
  <history_days>90</history_days>
  <history_output_kib>256</history_output_kib>
</boltty>
```

| Key | Type | Default | Allowed values / effect |
| --- | --- | --- | --- |
| `font_size` | number | 14.67 (11 pt) | Finite, 8–32 logical pixels inclusive |
| `font_size_pt` | number | 11 | Legacy: finite, 6–48 points inclusive; font_size wins when both exist |
| `theme` | string | `system` | `dark`, `light`, `system` or `omarchy`; system follows desktop changes live, falling back to dark; omarchy follows Omarchy's current theme. Without any of `theme`, `theme_dark`, `theme_light`, `terminal_colors` and `colors`, the window follows Omarchy while its `colors.toml` exists ([Omarchy](themes.md#omarchy)) |
| `theme_dark` | string | `graphite-dark` | Dark built-in ID or safe `user:<slug>` ID |
| `theme_light` | string | `graphite-light` | Light built-in ID or safe `user:<slug>` ID |
| `post_ai` | boolean | not set | true turns AI features off (Settings > General > "AI features" shows its opposite): a plain terminal, agents refused, `boltty-cli mcp` exits 2. Not set means false: AI features are on, and the window shows the first-start card once. See [AI features](ai-features.md) |
| `ai_features_asked` | boolean | false | true once the first-start card has been answered, so it does not ask again; the card writes it, with `post_ai` |
| `colors` | object | none | Overrides the active theme's named tokens (below) with `#rrggbb` or `#rrggbbaa` strings, one element per token |
| `columns` | integer | 80 | 1–1000 inclusive |
| `rows` | integer | 24 | 1–1000 inclusive; columns × rows must not exceed 250,000 |
| `compose_dictionary` | string | `en_US` | 1–64 ASCII letters, digits, `_` or `-`; Hunspell dictionary basename |
| `compose_dictionary_dir` | string | `/usr/share/hunspell` | Absolute directory containing the language's `.aff` and `.dic` files |
| `compose_spell_check` | boolean | true | Mark misspelled words in the compose box (never over a shell's prompt). Settings > Editor, "Check spelling" |
| `compose_send_enter` | boolean | false | After a compose send, press Enter: one CR after the paste to a program, or run the text from the input over a shell. Never in an agent's own screen. Settings > Editor, "Enter after sending" |
| `osc52_write` | boolean | true | Allow programs to write up to 1 MiB of UTF-8 clipboard text |
| `osc52_read` | boolean | false | Explicitly allow clipboard reads, capped at 64 KiB |
| `ask_before_closing` | boolean | true | Ask before a close that would end a running program, an agent or an unsent draft. Unsaved editor files stop a close whatever this says |
| `close_without_asking` | list of program names | `less`, `man`, `more`, `top`, `htop`, `btop` | Programs, as `ps -o comm` shows them (1 to 15 characters), whose end loses nothing: a pane running only these closes without a question. Settings shows them separated by spaces |
| `change_counts` | boolean | true | Show the lines added and removed in each tab's git work tree on its side tab, and the file and line counts in the command input. The Changes tool works either way. Settings > General, "Change counts". See [Changes](terminal.md#changes) |
| `notify_after_seconds` | integer | 10 | Nonnegative u64 seconds; 0 disables command-finished notifications. A command that runs longer gets a desktop notice and a "Finished in <pane>, exit N" line in the status line |
| `restore_layout` | boolean | true | The session server keeps its tabs, splits, names and each pane's folder, and a server that starts with nothing open brings them back with new shells. A server that took over a running one (a restart that keeps the shells) restores nothing, since nothing was lost. Off removes the saved files. Settings > Sessions, "Restore layout". See [restore after a restart](terminal.md#restore-after-a-restart) |
| `restore_scrollback_lines` | integer | 2000 | 0 to 10,000: the last lines of each pane's output kept for a restore, masked before they are written (at most 1 MiB a pane). 0 saves no output and removes what was saved. Settings > Sessions, "Saved lines per pane" |
| `restore_save_seconds` | integer | 30 | 5 to 600: how often the output of panes with new output is saved. It is also saved when the last window or terminal leaves and when the server stops; the layout is saved a second after it changes. Settings > Sessions, "Save every" |
| `restore_programs` | list of commands | empty | Up to 32 `<program>` elements, each 1 to 256 bytes without control characters. After a restart, a pane whose running command was exactly one of them gets that entry typed at its new shell's first prompt, in its own folder. Nothing that is not on the list is run. Settings > Sessions, "Programs to start again" |
| `restore_when` | string | `connect` | `connect`: listed programs and agents' resume commands start when the first window connects after a restart (a script's connection that names no client does not count); `start`: as the server starts, with no client. Settings > Sessions, "Start programs and agents" |
| `keep_shells_on_upgrade` | boolean | true | `boltty-cli update-server` moves the session server to the installed build and keeps its shells. Off, an update that would end shells is refused unless `--end-shells` is given, and says how many would end |
| `new_window_panes` | integer | 1 | `1` or `2`: a new window opens with one pane, or two (one above the other); applies to the next new window, and a restored layout keeps its own panes. A bad value falls back to 1, keeps the other settings, and Settings shows the error with its line |
| `opacity` | number | 1.0 | Finite, 0.5–1.0; window background alpha |
| `animations` | boolean | true | Enable M11 cursor, panel and scroll motion |
| `first_start_logo` | boolean | true | Boltty's logo above the first prompt in the first tab, once, the first time Boltty runs on a new install (a file `first-start-logo` in Boltty's state folder records that it was shown). Settings > General, "Logo at first start" |
| `rails` | boolean | true | Legacy: read as `tools_panel` (`true` on, `false` off) when `tools_panel` is absent; Settings removes it the first time it writes `tools_panel` |
| `tools_panel` | string | `on` | `on` or `off`: the tools panel at start, on the side `tools_panel_side` gives; Ctrl+Shift+B shows or hides it for the session |
| `tools_panel_side` | string | `auto` | `auto`, `left` or `right`: the window edge the tools panel sits on; `auto` is right with side tabs and left with top tabs. Another value is reported (`tools_panel_side must be "left", "right" or "auto"`) and the panel stays where `auto` puts it, the rest of the file kept |
| `side_tabs_side` | string | `left` | `left` or `right`: the window edge the side tabs sit on (with `tab_style` `vertical`) |
| `side_panel_order` | string | `tabs-outside` | `tabs-outside` or `tools-outside`: which panel sits at the window's edge when the side tabs and the tools panel share a side. Each panel keeps its divider on its inner edge, and its toggle in the title bar sits on its side |
| `tools` | list | files, changes, recent, agents | Distinct ids from `files`, `changes`, `recent`, `agents`: the tools the panel offers, written in that order |
| `tab_style` | string | `horizontal` | `horizontal`: tabs in the title bar, with a dot before the title while a command runs, waits for you or has failed; `vertical`: side tabs down the left, one row per tab with its program (an agent's letter, or the shell), its state (working, needs you, done, exit code, new output), its title and its branch or folder, a filter field and a button that folds the column to icons. The command palette's "Switch to side tabs" (or "Switch to top tabs") switches at once and saves this setting |
| `tab_groups` | string | `project` | `project` groups tabs per project: the git work tree of each tab's focused pane's folder, by its repository's main folder (two repositories of one name stay apart; a repository's worktrees are under its header, each tab with its own branch and the worktree mark), with folders outside any under Other. With vertical tabs every project has a header (a chevron, its name, and its tab count, or "1 needs you", "N need you" while it is folded); a click on the header folds or opens it in place without switching project, any number can be open, and which are open is kept in the state folder (side-folds.json) for the next start; a folded project still lists its tabs that need you; a tab with two or more panes lists its panes under it (each by its title), and a click on one goes there; Ctrl+1 to 9 go to the tabs in the list's order, folded ones counted, and their numbers show while Ctrl is held; the filter searches every project (titles, pane titles, branches, project names) and Enter goes to the first match; the title bar's project button and Ctrl+Alt+P switch projects; a tab's row or a project's header can be dragged (or moved with Ctrl+Shift+PageUp and PageDown) to change the order, see [moving tabs and projects](terminal.md#moving-tabs-and-projects); Files shows the active project from its top folder, and the editor shows its files' tabs. `none` keeps one list in tab order |
| `command_input` | string | `editor` | `editor`: a command input at the bottom of each terminal pane, and the shell prints no prompt of its own; `classic`: keys go straight to the shell and it shows its own prompt. Applies at once; the shell changes at its next prompt. See [the terminal](terminal.md#command-input) |
| `history_ctrl_r` | string | `panel_unless_bound` | What Ctrl+R does in the command input at a shell prompt: `panel_unless_bound` opens Boltty's [history panel](terminal.md#history-panel) unless the shell binds Ctrl+R to something of its own (fzf, atuin, a `bind -x`), which then gets the typed line and the key; `panel` always opens the panel; `shell` always gives the key to the shell. Settings > Terminal, "Ctrl+R" |
| `worktree_folder` | string | `{repository}.worktrees/{branch}` | Where the New worktree dialog puts a new worktree's folder: `{repository}` is the repository's main folder, `{branch}` the branch with "/" made "-"; it must hold `{branch}`. See [worktrees](terminal.md#worktrees). Settings > Terminal, "Worktree folder" |
| `line_input_programs` | string | empty | Program names (as `ps -o comm` shows them, at most 15 characters), separated by spaces, that the command input also serves as line editors when they read with the terminal raw, beyond its own list (python3, node, psql, sqlite3 and the rest). See [the terminal](terminal.md#command-input) |
| `block_style` | string | `quiet` | `quiet`: space and a hairline between commands, a meta row above each bold command (with the command input on), one hover bar; `cards`: a card around each command, with its exit badge and duration at the top right. Settings > Appearance, Blocks |
| `status_line` | string | `show` | `show` or `hide`: the status line along the bottom of the window |
| `side_tab_lines` | string | `graph` | How the side tabs draw projects, tabs and panes: `graph` (Git graph: lines in the theme's blue, magenta, cyan and yellow by level, with dots), `quiet` (thin grey lines), `trace` (quiet lines, with the way to the current row drawn in blue), `cards` (the current project's tabs as cards, no lines) or `off`. Settings > Appearance, Side tab lines |
| `files_tree_lines` | string | `graph` | The lines of the tools panel's Files tree: `graph`, `quiet`, `trace` (the way to the file chosen in the tree) or `off`. L and Shift+L step through them while the tree has the keyboard (a click on a folder gives it). The line style button at the top of the Files tab picks one too. Settings > Appearance, Files tree lines |
| `corner_roundness` | string | `default` | How round the corners of controls and cards are: `square`, `subtle` (half), `default` (Boltty's look) or `round` (one and a half times). Buttons, fields, tabs, chips, menus, popovers, dialogs, cards and the compose box follow it; switches and sliders stay pills; terminal cells, hairlines, tree lines, dots and the window frame never change. Any other value draws `default` and is named in a notice, without making the file an error. Settings > Appearance, Corner roundness |
| `font_family` | string | `Geist Mono` | Bundled terminal default; otherwise name an installed family. In the window, with no `font_family` the terminal uses the bundled JetBrains Mono, never the system's monospace (a Nerd Font build of a family can draw digits differently from the font it is named after). A family that is not installed gives way to the bundled JetBrains Mono (a system's fallback face is often proportional, which would break the terminal's cells), and the status line says so and how to fix it. A character the family lacks is drawn from the bundled Symbols Nerd Font Mono (Nerd Font icons, powerline symbols), then from the symbol faces installed and the face fontconfig names for it. Only such a fallback glyph is fitted: made smaller when wider than its cell and kept on the terminal font's baseline (Nerd Font icons are centred in their cell); the terminal font's own glyphs on the same line are drawn as on any other line |
| `font_ligatures` | bool | `false` | Programming ligatures (`->`, `!=` drawn as one glyph) in the terminal, in fonts that have them, such as the bundled Fira Code, Cascadia Code, Monaspace Neon, Maple Mono and Iosevka. Each character keeps its own cell, so the cursor, selection and grid do not move. Settings > Appearance, Ligatures |
| `ui_font_family` | string | `Geist` | Bundled UI default; otherwise name an installed family |
| `history` | boolean | true | Save every command to the [history file](history.md); false creates no file and writes nothing |
| `history_days` | integer | 90 | 0–3650; saved commands older than this are deleted at server start and daily; 0 keeps everything |
| `history_output_kib` | integer | 256 | 1–65536; masked output stored per command, cut on a UTF-8 boundary |
| `cell_width_scale` | number | 1.0 | 1.0–2.0; multiplies the cell width (VTE's cell-width-scale) |
| `cell_height_scale` | number | 1.25 | 1.0–2.0; multiplies the cell height, as Ptyxis's line height (VTE's cell-height-scale) |
| `cursor_blink` | string | `system` | `system` follows GNOME's cursor-blink, cursor-blink-time and cursor-blink-timeout (on, 1200, 10 when unreadable); `on` or `off` |
| `cursor_blink_time_ms` | integer | 1200 | 100–10000; one full on-and-off cycle, for `on` (and `system` without GNOME) |
| `cursor_blink_timeout_s` | integer | 10 | Seconds after the last key that blinking stops, with the cursor shown |
| `terminal_colors` | object | `{}` | `background`, `foreground`, `cursor`, `selection` (`#rrggbb`) and `ansi` (16 colours); the terminal's colours only, unset ones follow the theme; a colour scheme or `boltty-cli import-colors` writes all 20; see [the terminal](terminal.md#colour-schemes) |
| `agents` | list | Claude Code `claude`, Codex `codex`, Pi `pi` | Up to 32 `<agent>` elements, each with a `<name>` and a `<command>`: nonempty text of at most 256 bytes; the tools the [agent picker](agent-pane.md), the input's Agent mode and `boltty-cli agent` can start. An `<agent>` may also have an `<acp_command>` (at most 4096 bytes): the command that starts the tool over the Agent Client Protocol, usually through an adapter you install; with it the tool starts in Blocks, run by the session server, and the command is split into words as a shell splits them (quotes and backslashes, nothing expanded). Boltty never installs or downloads an adapter. An `<agent>` may also have a `<resume_command>` (at most 256 bytes): typed, after a restart, in a pane that was running this tool, so it picks up where it was (for example `claude --continue`). Without one the pane comes back as a shell; Boltty never guesses a resume command. Settings > Agents, "Resume command" |
| `agent_pane_access` | string | `read+run` | `read+run` or `off`: agent access of a pane started for an agent |
| `notify_needs_you` | string | `card-and-desktop` | How the window tells of an agent that needs you (a permission request, a hook question): `card-and-desktop`, `card`, `desktop` or `nothing`. A card shows in the window's corner with the request's own answers, Open and Dismiss (and Restart on a stopped agent that can start again); a desktop notification goes out through `notify-send` only while the window is not focused, without actions, at most one per pane and kind every 10 seconds. With AI features off, neither shows |
| `notify_done` | string | `card-and-desktop` | The same for an agent that is done (its turn ended, or it exited with status 0), with the values of `notify_needs_you` |
| `notify_stopped` | string | `card-and-desktop` | The same for an agent that stopped, with the values of `notify_needs_you` |
| `notify_card_seconds` | integer | `8` | 2 to 60: how long a done or stopped card stays; the pointer on it holds it. A needs-you card stays until the request is answered anywhere |
| `scrollback_lines` | integer | `10000` | 0 to 100000: lines of history a terminal keeps above its screen. A new terminal takes the value; an open one keeps the one it started with. Settings > Terminal, "History lines". Another value is a config error: `scrollback_lines must be an integer between 0 and 100000` |
| `max_terminals` | integer | `128` | 8 to 256: terminals the session server keeps open at once; the next is refused, `max_terminals is N; close a terminal or raise max_terminals`. Lowering it closes nothing. The server takes connections up to four per terminal plus 64, and never fewer than 1024. Settings > Sessions, "Terminals at most" |
| `session_names` | string | `title` | What a session's name may be: `title` (the tab's name, unique on the server), `plain` (the same, only ASCII letters, digits, `-`, `_` and `.`) or `title_and_handle` (a title that need not be unique, and a unique handle of the plain characters that commands find the session by; a name made earlier that fits is its handle). Changing it renames nothing. Settings > Sessions, "Session names" |
| `session_list` | string | `named` | `named` or `all`: whether session lists show only named tabs or every tab (an unnamed one by its id, and to the owner by its automatic title). Settings > Sessions, "Session lists show" |
| `shared_pane_size` | string | `latest` | The size of a pane several windows show: `latest` (the grid of the window that typed in it last), `smallest` or `largest` (the least or most rows and columns of the windows showing it). A window showing it at another size says so under the pane. Settings > Sessions, "Size with several clients" |
| `detached_window` | string | `cover` | `cover`: Detach other clients covers the session in the other windows with "Detached" and Show here; `never`: nobody is detached and the menu entry is greyed out. Settings > Sessions, "Detached windows" |
| `pane_commands` | string | `verbs_and_ask` | What a session command typed inside a pane may do; it is never the owner. `verbs_and_ask`: list, rename its own session, start a session, switch or detach the window whose focus is in the pane, and ask the window for rights over its own session; `verbs`: the same without asking; `ask_every_time`: each of them asked in the window first; `off`: none (the pane's program is an agent, as before). An edit in the file that allows more than before waits for a yes in the window; one that allows less applies at once |
| `session_menu_entries` | boolean | true | A side tab's menu has Copy attach command (`boltty-cli attach NAME`, quoted for your shell) and Detach other clients. Settings > Sessions |
| `attach_prefix` | string | `ctrl+space` | The prefix in a terminal attached with `boltty-cli attach`: Ctrl with a letter, `space` or `\` (`ctrl+b`, `ctrl+\`), or `none`. `ctrl+i` and `ctrl+m` are refused (a terminal sends them as Tab and Enter). From the next attach |
| `attach_detach_key` | string | `ctrl+\` | The key that detaches an attached terminal while `attach_prefix` is `none`; a Ctrl chord as above. With a prefix set it does nothing |
| `attach_split_pane` | string | `focused` | What attaching to a session with splits shows: `focused` its last focused pane, `picker` the picker of its panes first |
| `attach_status_line` | string | `top` | Where an attached terminal's status line goes: `top` or `bottom` |
| `attach_prefix_keys` | string | `tmux` | The keys after the prefix: `tmux` the prefix again, `d`, `s`, `o`, the arrows and `?`; `minimal` the prefix again, `d` and `s` |
| `attach_forward_clipboard` | boolean | false | A program's copy (OSC 52) in an attached terminal reaches that terminal's clipboard. A request to read the clipboard is never passed on. Turning it on in the file waits for a yes in the window; off applies at once |
| `notify_corner` | string | `bottom-right` | `bottom-right` or `top-right`: where the cards stack, at most three, newest nearest the corner, then "+N more" |

Settings load at startup and apply live when the file changes (checked every
500 ms). Invalid edits retain the last good settings and show the error, with its line.
Settings writing a Layout value that is the default removes its element. `columns` and `rows`
size new windows and `new_window_panes` sets their panes; every other setting applies at once in the open window. Zoom changes remain
window-local and do not rewrite the file. Headless terminals use their socket size defaults. Font family names
must be nonempty, at most 256 UTF-8 bytes, and contain no control characters.
The default scene fonts are Geist Mono and Geist. JetBrains Mono and Inter remain
bundled and explicit font settings are preserved. Six coding fonts are bundled too, so `font_family` can name
them on any machine: Fira Code, Cascadia Code, Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka (their
licences are in NOTICE). The window loads a bundled font only when it is used: at start Inter, JetBrains Mono,
Symbols Nerd Font Mono and the bundled families that `ui_font_family`, `font_family` and `editor_font_family` name;
any other one when it is chosen in Settings. A fallback glyph never loads one. Legacy M1/M2 offscreen
fixtures retain DejaVu Sans Mono. Legacy font_size_pt remains accepted without
clamping it to the new key's narrower range; 12 points equals 16 logical pixels.

Colour tokens are the theme's (see [the theme format](theme-format.md)); Settings › Appearance ›
Window colours names each one after its key:

| In Settings | Token | In Settings | Token |
| --- | --- | --- | --- |
| Sidebar | `sidebar` | Input | `input` |
| Background | `background` | Ring | `ring` |
| Card | `card` | Primary | `primary` |
| Muted | `muted` | Primary foreground | `primary_foreground` |
| Foreground | `foreground` | Sidebar accent | `sidebar_accent` |
| Muted foreground | `muted_foreground` | Ok | `ok` |
| Accent | `accent` | Err | `err` |
| Pressed | `pressed` | Agent | `agent` |
| Border | `border` | Primary pressed | `primary_pressed` |

Values are `#rrggbb` or, with an alpha channel, `#rrggbbaa`; some shipped themes give `border` and `input`
an alpha (Graphite's `border` is `#ffffff1a`), and Settings shows those values as they are. The older tokens
`window`, `rail`, `panel`, `line`, `ink`, `dim`, `violet`, `teal`, `focus`, `ok_ink` and `err_ink` are still
read for files written before the themes. A colour Boltty no longer uses is ignored and named in the
unknown-settings notice. Other unknown tokens and other values are errors. Overrides apply after
choosing the light/dark palette; dependent card fills and glows are recomputed.
For example: `<colors><card>#202020</card></colors>`.
Custom overrides can reduce contrast; the shipped palettes are the design defaults.

## Terminal colours

The scene resolves default colours and ANSI indices 0–15 from the active theme at
draw time, including existing cells when the theme switches. Default foreground is
`ink`, and default background shows the `panel`/command-card surface. Indexed colours
16–255 and explicit truecolour remain as supplied by the terminal application.
Legacy rendering and M1/M2 fixture RGB values are unchanged.

The dark 16-colour palette is unchanged. Its historical ANSI 7 foreground uses
`ink`; its indexed backgrounds retain their original values. The former RGB-match
shortcut is gone: truecolour (229,229,229) stays that exact colour, and explicit
truecolour black backgrounds are opaque rather than mistaken for defaults.

| Index | Dark ANSI RGB | Light ANSI RGB | Light contrast on white |
| --- | --- | --- | --- |
| 0 | #000000 | #1a2233 | 15.903:1 |
| 1 | #ff0000 | #c8303f | 5.316:1 |
| 2 | #00cd00 | #1d8048 | 4.960:1 |
| 3 | #cdcd00 | #b54f0b | 5.137:1 |
| 4 | #0000ee | #2f63d6 | 5.417:1 |
| 5 | #cd00cd | #6d4fd8 | 5.585:1 |
| 6 | #00cdcd | #0b7f78 | 4.860:1 |
| 7 | #e5e5e5 | #d6deea | 1.355:1 — white exception |
| 8 | #7f7f7f | #4f5c76 | 6.720:1 |
| 9 | #ff0000 | #a8222f | 7.155:1 |
| 10 | #00ff00 | #166a3b | 6.648:1 |
| 11 | #ffff00 | #994712 | 6.433:1 |
| 12 | #5c5cff | #2b57b9 | 6.632:1 |
| 13 | #ff00ff | #5e47ba | 6.804:1 |
| 14 | #00ffff | #0e6e6c | 6.060:1 |
| 15 | #ffffff | #f3f6fb | 1.083:1 — white exception |

Ratios use WCAG relative luminance: linearize each sRGB channel with the 0.04045
threshold, then L = 0.2126R + 0.7152G + 0.0722B; contrast on white is 1.05/(L+0.05).
White-ish indices 7 and 15 intentionally remain light, for applications choosing
white on a coloured background; they are exempt from the 4.5:1 foreground check.
The minimum among required default light colours is 4.860:1. Light colours derive
from the theme tokens; bright yellow/blue/magenta/cyan mix 18% ink into their normal
token. Custom token overrides can lower contrast.

## Editor colours

Editor panes colour code with tree-sitter for Rust (`.rs`), Python (`.py`, `.pyi`), TypeScript
(`.ts`, `.mts`, `.cts`), TSX (`.tsx`), JavaScript (`.js`, `.mjs`, `.cjs`, `.jsx`), Go (`.go`),
C (`.c`, `.h`), bash (`.sh`, `.bash`, `.bashrc`, `.profile`, or a `#!` line naming bash or sh),
JSON, TOML (and `Cargo.lock`), YAML (`.yaml`, `.yml`) and Markdown (`.md`). Other files stay
plain. The colours come from the window theme (`theme`, `theme_dark`, `theme_light`), never from
`terminal_colors`, so every theme has matching code colours and a theme switch recolours open
files at once:

| Token | Colour |
| --- | --- |
| keyword | ANSI 5 |
| function | ANSI 4 |
| type | ANSI 3 |
| string | ANSI 2 |
| number | 40% ANSI 1 + 60% ANSI 3 |
| constant, macro, attribute | ANSI 6 |
| comment | 51% of the way from `background` to `muted_foreground`, italic |
| everything else | `foreground` |

In Markdown a heading's text is keyword, inline and fenced code are string, and prose is plain.
A font without an italic face (the bundled Geist Mono has none) draws comments slanted from its
upright face. Each keystroke re-parses only what changed, and only the visible lines are
coloured. Files over 2 MiB, or that take longer than 50 ms to parse, stay plain. There is no
setting for this.

## Editor

The code editor's keys. Each has a Settings > Editor row with Boltty's default; a reset removes the key.

| Key | Type | Default | Values |
|---|---|---|---|
| `editor_font_family` | string or null | null | null follows the terminal's font |
| `editor_font_size` | number or null | null | 6 to 72 px; null follows the terminal's size |
| `editor_soft_wrap` | bool | `false` | |
| `editor_line_numbers` | string | `on` | `on`, `relative`, `off` |
| `editor_tab_size` | integer | `4` | 1 to 16 |
| `editor_insert_spaces` | bool | `true` | false indents with tabs |
| `editor_detect_indentation` | bool | `true` | take the indentation from the file |
| `editor_auto_close` | bool | `true` | close brackets and quotes |
| `editor_undo_group_ms` | integer | `1000` | 200 to 5000: typing within this joins one undo step |
| `editor_format_on_save` | bool | `true` | |
| `editor_format_timeout_ms` | integer | `2000` | 500 to 10000: a slower server is skipped and the file saved as it is |
| `editor_trim_trailing_spaces` | bool | `true` | |
| `editor_final_newline` | bool | `true` | |
| `editor_non_utf8` | string | `read-only` | `read-only` opens such a file read-only, `refuse` does not open it |
| `editor_syntax_limit_mib` | integer | `8` | 1 to 64: larger files get no colours |
| `editor_long_line_bytes` | integer | `20000` | 1000 to 200000: longer lines get no colours |
| `editor_git_marks` | bool | `true` | git marks in the gutter |
| `lsp_restarts` | integer | `5` | 0 to 20 restarts of a crashed server ... |
| `lsp_restart_minutes` | integer | `3` | ... within 1 to 30 minutes, then it is left stopped |
| `lsp_completion_delay_ms` | integer | `50` | 0 to 1000 |
| `lsp_hover_delay_ms` | integer | `500` | 100 to 3000 |
| `lsp_idle_stop_s` | integer | `60` | 5 to 3600: a server with no open file stops |
| `language_servers` | object | Boltty's servers | one entry per language, as below |

`language_servers` names each language's server. Boltty's defaults cover bash, c, cpp, csharp, css, go, html, java,
javascript, kotlin, lua, markdown, php, python, ruby, rust, swift, toml, typescript, yaml and zig; an entry replaces
the default for its language, and `"command": []` turns that language's server off:

```json
"language_servers": {
  "rust": {"command": ["rust-analyzer"], "root_markers": ["Cargo.toml"]},
  "nim": {"command": ["nimlangserver"], "root_markers": ["nim.cfg"], "settings": {"nim": {"checkOnSave": true}}}
}
```

`command` is a list of words, never one string: Boltty starts the program directly, with no shell, so nothing in it
is split or expanded. `root_markers` are file names whose folder is the project root for the server.
`initialization_options` (any JSON) is passed to the server when it starts, and `settings` is the answer to its
`workspace/configuration`. In config.xml an entry reads
`<rust><command><arg>rust-analyzer</arg></command><root_markers><marker>Cargo.toml</marker></root_markers></rust>`,
with `initialization_options` and `settings` as JSON text. Boltty never installs a language server and reads these
commands only from its own settings file, never from a project folder.

## AI help

AI help asks a model of your own: Ask in the input proposes a command, and the help panel explains and answers.

```xml
<ai_models>
  <ai_model><name>local-fast</name><kind>local</kind><server>lmstudio</server><protocol>openai</protocol><url>http://localhost:1234/v1</url><model>qwen3-coder-30b-a3b</model></ai_model>
  <ai_model><name>cloud-large</name><kind>cloud</kind><provider>openrouter</provider><protocol>openai</protocol><url>https://openrouter.ai/api/v1</url><model>openai/gpt-oss-120b</model></ai_model>
</ai_models>
<ai_default>local-fast</ai_default>
<ai_panel_model>cloud-large</ai_panel_model>
```

- `ai_models`: at most 32 models, each with a name of its own, `kind` local or cloud, `protocol` openai
  (OpenAI-compatible chat completions: LM Studio, Ollama, OpenRouter and most providers) or anthropic, and an http
  or https `url`. A model's key is never in this file: an entry with `key`, `api_key` or `token` is refused. Settings
  > AI help keeps keys in the system keyring.

| Key | Default | Range |
| --- | --- | --- |
| `ai_models` | empty | a list of at most 32 models, as above |
| `ai_default` | not set | the name of one of `ai_models`: it answers Ask and the help panel unless they have a model of their own; when neither is set, no model answers |
| `ai_ask_model` | not set | the name of one of `ai_models` for Ask; not set is "Same as default" |
| `ai_panel_model` | not set | the name of one of `ai_models` for the help panel; not set is "Same as default" |
| `ai_send_shell_folder` | true | true or false: send the shell's name and the folder |
| `ai_context_lines` | 50 | 0 to 2000 lines of the pane sent with a question |
| `ai_block_lines` | 400 | 10 to 5000 lines of an attached block |
| `ai_history_turns` | 20 | 0 to 200 earlier messages sent |
| `ai_history_kib` | 64 | 4 to 1024 KiB of earlier messages |
| `ai_connect_timeout_s` | 5 | 1 to 60 |
| `ai_first_word_timeout_s` | 60 | 5 to 600 |
| `ai_idle_timeout_s` | 30 | 5 to 600 seconds between words |
| `ai_answer_timeout_s` | 300 | 30 to 3600 seconds for a whole answer |
| `ai_answer_kib` | 64 | 4 to 1024 KiB, the longest answer |
| `ai_max_tokens` | 4096 | 256 to 65536 |

Secrets in the output are always masked before anything is sent; that is not a setting.

## Other settings

Personal spelling words go in `compose-words.txt` beside the selected config file,
or in the normal Boltty config directory. The file is created only on Add.
`compose_words` is an internal path, not a config key. Missing dictionaries leave
compose usable with a visible spelling error. Drafts are memory-only, at most
256 KiB UTF-8; large sends use ordered 64 KiB input pieces around one paste.

What a restore needs is kept by the session server in `$XDG_STATE_HOME/boltty/restore/` (or
`~/.local/state/boltty/restore/`), one folder per socket, even with an explicit config file. It
holds the layout, names, folders, sizes and the command each pane was running, and each pane's
saved output, masked; never the environment or editor drafts. The 2.0 window's `layout.json` is
read once by a server on the default socket and then removed. See
[restore after a restart](terminal.md#restore-after-a-restart).

Notifications need OSC 133 command blocks and a desktop notification helper.
A newly completed block must meet the threshold and have been unfocused at its
completion marker. Retained completions are not replayed on attachment; notices
contain exit status, not command text/output. See [getting started](getting-started.md).

A program in a pane can ask for a notification itself, with OSC 9 (`ESC ] 9 ; body BEL`) or OSC 777
(`ESC ] 777 ; notify ; title ; body BEL`). Boltty shows it as a desktop notice (unless `notify_after_seconds` is 0)
and marks the pane's side tab "needs you" until a key is typed into the pane, as a bell does. Its title and body
are terminal text, so they are masked like the screen, cleaned of control and bidirectional characters and cut
to 200 characters; a payload over 1000 bytes, or one that is not UTF-8, is dropped. OSC 9;4 progress reports and
OSC 9's other numbered subcommands are not notifications.

OSC 52 is handled by attached owner windows using `wl-copy`/`wl-paste` or `xclip`;
headless servers do not touch a desktop clipboard. Only the clipboard selection
is supported. With several windows, the first to drain an event applies its policy.
