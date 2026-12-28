# Configuration

Every setting has a row in Settings (Ctrl+, or the gear in the title bar; see
[Settings](settings.md)), and each change is saved at once. You can still edit the file.
Boltty checks it every 500 ms and applies a good edit live.

Boltty reads its settings from `$XDG_CONFIG_HOME/boltty/config.xml`, or
`~/.config/boltty/config.xml` when `XDG_CONFIG_HOME` is unset or empty.
The window is `boltty`. `boltty --config FILE` selects another file. A missing
default file means the defaults. A missing file named with `--config` is an error.
`boltty-cli` and `boltty-server` also take `--config PATH`.

`boltty` is the window. `boltty-cli` holds the commands. `boltty-server` is the
session server. When no server is running, the window starts `boltty-server`
from beside its own program. The Arch packages install a systemd user unit,
`boltty-server.service`, switched off. `systemctl --user enable --now boltty-server`
turns it on.

The defaults in the tables are what the window uses, and what Settings shows, when the
file leaves the key out. Reset to default removes the key, so a later change of the
default reaches you. A few keys are the window's own defaults, over the values the
parser would use on its own: terminal font JetBrains Mono at 16 px, interface font
Inter, line height 1.2, and the Graphite themes. Those are the values below.

The file is XML: one root element `<boltty version="1">` and one element per setting,
named exactly as the key, the value as its text. Booleans are `true` or `false`.
Integers are decimal. Numbers are decimal without an exponent (`0.85`, `1.2`, `16`).
Strings are text (`&amp;`, `&lt;` and `&gt;` for `&`, `<` and `>`). Lists and objects
have their own elements, as in the example. Comments, blank lines and the XML
declaration are allowed. A setting that is left out has its default.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<boltty version="1">
  <font_size>16</font_size>
  <font_family>JetBrains Mono</font_family>
  <theme>system</theme>
  <tools>
    <tool>files</tool>
    <tool>changes</tool>
  </tools>
</boltty>
```

**Migration from config.json.** An old `config.json` kept the settings in JSON. On the
first start with that old file and no `config.xml` beside it, Boltty writes
`config.xml` with the same values and renames the old file to `config.json.migrated`.
Migration turns `font_size_pt` P into `font_size` P × 4/3, and `rails` into
`tools_panel` (`on` or `off`), unless the modern key is also there (it wins). With
both files present nothing is migrated. An explicit file never migrates:
`boltty --config FILE`, `boltty-cli --config PATH` or `boltty-server --config PATH`.
An explicit path
ending in `.json` is still read and written in the old JSON format. Apart from that
migration, Boltty does not write JSON.

**An unknown key is not an error.** A top-level key Boltty does not read is ignored,
and the rest of the file applies. The status line and the error output name it, for
example `Unknown setting "frobnicate" (line 5) in the config file is ignored; remove
it or check its spelling`. The first three of several are named, then how many more.
A long name is cut, and control characters in it are not shown. Saving from Settings
keeps an unknown element as you wrote it. A field Boltty does not read inside an
`agents` entry is ignored the same way, and named as `agents.<tool>.<field>`
(`Unknown setting "agents.Alpha.prompt_flag" (line 9) ...`); the tool still applies.
Inside an entry of `ai_models` or `language_servers` it is still an error.

**Only you should be able to change the file.** It names commands that Boltty runs. When
others can write to `config.xml` or its folder, a notice on the status line says so with
the command that fixes it (`chmod go-w <path>`), at the start and while the window is
open. The settings stay in use.

**A bad file does not stop Boltty.** When `config.xml` is not well-formed, or a
setting holds a bad value, the window opens with the last good settings (the defaults
at a cold start). A notice on the status line says so at once, also when the file
changes while the window is open, and names the line (`config.xml line 4: ...`). For a
file that ends in the middle, as one does whose writing was broken off, it says that
the file is not complete and which setting could be read last. The file is left as it
is until you change something in Settings. That change writes a well-formed file from
the last good settings plus the change.

A few keys fall back on their own when their value is bad, and the rest of the file is
kept (the notice says that too): `new_window_panes`, `tab_groups`, `tools_panel_side`,
every `editor_*` key, every `lsp_*` key, and `language_servers`. `corner_roundness` is
different: a value that is not one of the four is not an error. The window uses
`default`, keeps the other settings, and names the value in a notice
(`corner_roundness: unknown value "huge", using Default (square, subtle, default or round)`).
`editor_project_servers` is not a setting. The file names it in an error of its own
(`editor_project_servers is not a setting: Boltty never takes server commands from a
project folder`) and the rest of the file still applies.

`columns` and `rows` size new windows, and `new_window_panes` sets their panes.
Ctrl and + or - change the font size for that window (Settings > Appearance, Font size).

## General

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `new_window_panes` | integer | `1` | New windows open with | `1` or `2`: one pane, or two (one above the other). Applies to the next new window. A restored layout keeps its own panes. A bad value falls back to 1 and is named with its line |
| `keep_shells_on_upgrade` | boolean | `true` | Keep shells across a server upgrade | With this off, `boltty-cli update-server` is refused unless `--end-shells` is given. The refusal says how many shells would end |
| `restore_layout` | boolean | `true` | Restore layout | Settings > Sessions, first row of After a restart. The switch says "Bring back tabs, splits, names and folders." With it off, the other rows in that group cannot change. An existing server's state wins. Restore state is kept by the session server under `$XDG_STATE_HOME/boltty/restore/` (see Other settings below) |
| `post_ai` | boolean | `false` | AI features | `true` turns AI features off. The switch shows the opposite: on while this is false. Not set means AI features are on, and the window shows the first-start card once. `boltty --post-ai` keeps them off. If no server is running, the window starts `boltty-server` with `--post-ai`. A server already holding them off keeps every window that way until it restarts. The locked switch says to run `boltty-cli server restart`, which starts a new server without `--post-ai`. `boltty-server` and `boltty-cli mcp` also take `--post-ai`. See [AI features](ai-features.md) |
| `ai_features_asked` | boolean | `false` | none | `true` once the first-start card has been answered, so it does not ask again. The card writes it, with `post_ai`. Reset of AI features takes `post_ai` out and leaves this |
| `animations` | boolean | `true` | Animations | Motion in the window |
| `smooth_scrolling` | boolean | `true` | Smooth scrolling | A wheel notch or a Page key glides lists (Settings, the side tabs, the editor) and the terminal's history to where it would jump, in 160 ms. A touchpad scrolls by its own pixels, and the terminal settles on a whole line when it stops. Output arriving at the bottom never glides. No effect while `animations` is `false` |
| `first_start_logo` | boolean | `true` | Logo at first start | Boltty's logo above the first prompt in the first tab, once, the first time Boltty runs. A file `first-start-logo` in the state folder (`$XDG_STATE_HOME/boltty`, or `~/.local/state/boltty`) records that it was shown |
| `notify_after_seconds` | integer | `10` | Notify after | A nonnegative whole number of seconds. `0` disables the notice. A command that runs longer, and whose terminal was not focused when it ended, gets a desktop notice and a `Finished in <pane>, exit N` line in the status line |
| `columns` | integer | `80` | Columns | 1 to 1000. Width of a new window, in characters |
| `rows` | integer | `24` | Rows | 1 to 1000. Height of a new window, in lines. `columns` times `rows` must not exceed 250,000 |

## General, Layout

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `tab_style` | string | `horizontal` | Tabs | `horizontal` (Top) or `vertical` (Side) |
| `side_tabs_side` | string | `left` | Side tabs | `left` or `right`. The edge the side tabs sit on, with `tab_style` `vertical` |
| `tools_panel_side` | string | `auto` | Tools panel | `auto`, `left` or `right`. `auto` is right with side tabs and left with top tabs. Another value is reported (`tools_panel_side must be "left", "right" or "auto"`) and the panel stays where `auto` puts it |
| `side_panel_order` | string | `tabs-outside` | On the same side | `tabs-outside` (Tabs at the edge) or `tools-outside` (Tools at the edge), when the side tabs and the tools panel share a side. The row is disabled while they sit on different sides |
| `tab_groups` | string | `project` | Group by project | `project` or `none`. `project` groups tabs by the git work tree of the focused pane's folder. Which project headers are open is kept in `side-folds.json` in the state folder. Another value is reported (`tab_groups must be "project" or "none"`) and falls back on its own |
| `change_counts` | boolean | `true` | Change counts | Lines added and removed in a folder's git work tree, on the side tabs and in the command input |
| `window_buttons` | string | `all` | Window buttons | `all` (minimize, maximize and close, at the right of the title bar) or `desktop` (the buttons the desktop is set to show, on the sides it is set to). Used only where the desktop draws no window frame, as GNOME on Wayland |

## Appearance

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `tools_panel` | string | `on` | Tools panel | `on` or `off`. Ctrl+Shift+B shows or hides it for the session. The side is `tools_panel_side` |
| `tools` | list | `files`, `changes`, `recent`, `agents` | Files, Changes, Recent, Agents | Distinct ids from those four. Written in that order, not the order you click. An empty list is allowed. With AI features off there is no Agents switch, and the list keeps what it already says about Agents. Reset of the first switch, and Reset page to defaults, turn all four on (the key is removed) |
| `command_input` | string | `editor` | Command input | `editor` or `classic`. An editor under each pane, or the shell's own prompt; the mode new panes start in, and a change switches every open pane. A single pane is switched with its Classic switch, which never writes this key |
| `block_style` | string | `quiet` | Blocks | `quiet` or `cards` |
| `status_line` | string | `show` | Status line | `show` or `hide` |
| `side_tab_lines` | string | `graph` | Side tab lines | `graph` (Git graph), `quiet`, `trace`, `cards` or `off`. L and Shift+L step through them while the side tabs have the keyboard. Another value is an error (`side_tab_lines must be "graph", "quiet", "trace", "cards" or "off"`) |
| `files_tree_lines` | string | `graph` | Files tree lines | `graph`, `quiet`, `trace` or `off`. No `cards`. L and Shift+L step through them while the Files tree has the keyboard |
| `corner_roundness` | string | `default` | Corner roundness | `square` (factor 0), `subtle` (0.5), `default` (1) or `round` (1.5). Buttons, fields, tabs, chips, menus, popovers, dialogs, cards and the compose box follow it. Switches and sliders stay pills. Terminal cells, hairlines, tree lines, dots and the window frame do not change |
| `font_size` | number | `16` | Font size | Finite, 8 to 32 logical pixels. Ctrl and + or - change it for one window and do not write the file |
| `font_size_pt` | number | none | none | Legacy. Finite, 6 to 48 points. Read only when `font_size` is absent: the size in pixels is the points times 4/3. When `font_size` is set, it wins, and the points value is that size times 0.75. Reset of Font size removes both keys |
| `font_family` | string | `JetBrains Mono` | Terminal font | Nonempty, at most 256 UTF-8 bytes, no control characters. With no key, the window uses the bundled JetBrains Mono, not the system's monospace. A family that is not installed gives way to that bundled font, and the status line says so. A character the family lacks is drawn from the bundled Symbols Nerd Font Mono, then from other installed symbol faces. Bundled families you can name: Geist Mono, JetBrains Mono, Fira Code, Cascadia Code, Monaspace Neon, Maple Mono, IBM Plex Mono, Iosevka |
| `font_ligatures` | boolean | `false` | Ligatures | Programming ligatures (`->`, `!=` as one glyph) in fonts that have them. Each character keeps its own cell |
| `ui_font_family` | string | `Inter` | Interface font | Same limits as `font_family`. Menus, tabs and Settings. Inter is bundled with the window |
| `cell_width_scale` | number | `1.0` | Cell width | 1.0 to 2.0. Multiplies the cell width |
| `cell_height_scale` | number | `1.2` | Line height | 1.0 to 2.0. Multiplies the cell height |
| `opacity` | number | `1.0` | Opacity | Finite, 0.5 to 1.0. Window background alpha |
| `theme` | string | `system` | Follow the system | `system`, `dark`, `light` or `omarchy`. `system` follows the desktop's colour scheme (the desktop portal's `color-scheme`): light when the desktop is light, dark otherwise, switching as the desktop does. `omarchy` follows Omarchy's current theme while its `colors.toml` exists. On Omarchy, Reset of Follow the system writes `omarchy` while that file is there. Choosing a theme card while following Omarchy leaves it and writes `dark` or `light` |
| `theme_dark` | string | `graphite-dark` | Dark theme | A dark built-in id, or a safe `user:<slug>` id. The file's parser, before the window applies its own default, would use `stone-dark` |
| `theme_light` | string | `graphite-light` | Light theme | A light built-in id, or a safe `user:<slug>` id. The file's parser, before the window applies its own default, would use `stone-light` |
| `rails` | boolean | none | none | Legacy. Read as `tools_panel` (`true` is `on`, `false` is `off`) when `tools_panel` is absent. `tools_panel` wins when both are present |
| `colors` | object | none | one row per token, under Window colours | Overrides of the active theme's tokens, `#rrggbb` or `#rrggbbaa`. A token the window no longer uses is ignored and named in the unknown-settings notice. The older look tokens (`window`, `rail`, `panel`, `line`, `ink`, `dim`, `accent`, `violet`, `teal`, `ok`, `err`, `focus`, `ok_ink`, `err_ink`) are still accepted by the file. The window's colour rows and theme overlay use the 18 tokens below. Any other unknown token is an error |

The 18 window colour tokens, in the order Settings lists them. Each row is named
from the key (`muted_foreground` is "Muted foreground"):

`sidebar`, `background`, `card`, `muted`, `foreground`, `muted_foreground`,
`accent`, `pressed`, `border`, `input`, `ring`, `primary`, `primary_foreground`,
`sidebar_accent`, `ok`, `err`, `agent`, `primary_pressed`.

Built-in themes, in the order the cards show them. Dark: Graphite, Neutral, Zinc,
Ink, Stone, Paper, Catppuccin Mocha, Catppuccin Macchiato, Catppuccin Frappe,
AI Bedazzled, Unicorn Vomit. Light: Graphite, Neutral, Zinc, Stone, Paper,
Catppuccin Latte, Unicorn Tears. Your own themes follow, in the themes folder
beside the settings file.

## Terminal

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `cursor_blink` | string | `system` | Cursor blink | `system`, `on` or `off`. `system` follows GNOME's `cursor-blink`, `cursor-blink-time` and `cursor-blink-timeout` when `gsettings` can read them. When it cannot, blinking is on and the two keys below apply |
| `cursor_blink_time_ms` | integer | `1200` | Blink cycle | 100 to 10000. One full on-and-off cycle, in milliseconds |
| `cursor_blink_timeout_s` | integer | `10` | Stop blinking after | 1 to 2147483. Seconds after the last key that blinking stops, with the cursor shown |
| `scrollback_lines` | integer | `10000` | History lines | 0 to 100000. Lines kept above the screen. New terminals take a change; open ones keep theirs. Another value is a config error: `scrollback_lines must be an integer between 0 and 100000` |
| `copy_keys` | string | `vi` | Copy mode keys | `vi` or `emacs` (see [copy mode](terminal.md#copy-mode)). It applies the next time copy mode opens; an attached terminal reads it when it attaches. Another value is a config error: `copy_keys must be "vi" or "emacs"` |
| `window_copy_mode` | boolean | `true` | Keyboard copy mode | Copy mode in the window: Ctrl+Shift+X and the palette's Copy mode. Off: the key reaches the program and the palette does not offer it; an attached terminal keeps its copy mode |
| `extended_keys` | boolean | `true` | Extended keys | A program in a pane may ask for Kitty's keyboard protocol (flags 1 and 8) and xterm's modifyOtherKeys, so it can tell Shift+Enter, Ctrl+Enter and Esc apart (see [extended keys](terminal.md#extended-keys)). New terminals take a change; open ones keep theirs. Another value is a config error: `extended_keys must be a boolean` |
| `osc52_write` | boolean | `true` | Clipboard writes | Programs may write the clipboard (OSC 52). A store is bounded at 1 MiB decoded |
| `osc52_read` | boolean | `false` | Clipboard reads | Programs may read the clipboard. A reply is capped at 64 KiB |
| `ask_before_closing` | boolean | `true` | Ask before closing | Ask before a close that would end a running program, an agent or an unsent draft. Unsaved editor files stop a close whatever this says |
| `close_without_asking` | list of program names | `less`, `man`, `more`, `top`, `htop`, `btop` | Close without asking | Names as `ps -o comm` shows them: 1 to 15 characters, no slash, space or control character. A pane running only these closes without a question. Settings shows them separated by spaces |
| `history_ctrl_r` | string | `panel_unless_bound` | Ctrl+R | `panel_unless_bound` (Panel unless the shell binds it), `panel` (Always the panel) or `shell` (Always the shell) |
| `line_input_programs` | string | empty | Line editor programs | Program names separated by spaces, as `ps -o comm` shows them (at most 15 characters, no slash or control character). Duplicates are dropped. These are added to Boltty's own list: `python`, `python3`, `ipython`, `ipython3`, `node`, `deno`, `bun`, `psql`, `mysql`, `mariadb`, `sqlite3`, `irb`, `ghci`, `lua`, `R`, `bc`, `bash`, `sh`, `dash`, `zsh`, `fish`. An emptied field takes the key out |
| `worktree_folder` | string | `{repository}.worktrees/{branch}` | Worktree folder | A folder template that holds `{branch}`. `{repository}` is the repository's main folder. `{branch}` is the branch with `/` made `-`. No control characters. Empty is refused |
| `terminal_colors` | object | none | Background, Foreground, Cursor, Selection, the 16 ANSI rows, Colour scheme | `background`, `foreground`, `cursor` and `selection` (`#rrggbb`, opaque), and `ansi` (exactly 16 `#rrggbb` colours). An unknown field is an error. Unset colours follow the window theme. Follow the window theme takes the key out. A colour scheme sets all of them. There are 40 built-in schemes. `boltty-cli import-colors [--config PATH] FILE` writes a scheme from another terminal's colour file (iTerm2, Windows Terminal, Alacritty, Kitty, Ghostty, WezTerm, Konsole, Xresources, Ptyxis). The window has no such command. While the window follows Omarchy, a terminal colour changes only itself |

ANSI row names, in order: Black, Red, Green, Yellow, Blue, Magenta, Cyan, White,
Bright black, Bright red, Bright green, Bright yellow, Bright blue, Bright magenta,
Bright cyan, Bright white. The file holds them as one `ansi` list, so the first
change writes the theme's sixteen with yours in its place. A Reset that leaves the
theme's sixteen takes the list out.

## Sessions

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `session_names` | string | `title` | Session names | `title`, `plain` or `title_and_handle`. The menu says Title: any name, unique, Plain: letters, digits, - _ ., and Title and a unique handle. Changing it renames nothing |
| `session_list` | string | `named` | Session lists show | `named` (Named) or `all` (Every tab). In boltty-cli ls and the pickers |
| `shared_pane_size` | string | `latest` | Size with several clients | `latest` (Last typed), `smallest` (Smallest) or `largest` (Largest). Which client sets a pane's size |
| `max_terminals` | integer | `128` | Terminals at most | 8 to 256. Lowering it closes nothing. The terminal after the limit is refused with `max_terminals is N; close a terminal or raise max_terminals` |
| `detached_window` | string | `cover` | Detached windows | `cover` or `never`. `cover`: Detach other clients covers the session in the other windows with "Detached" and Show here. `never`: nobody is detached and the menu entry is greyed out |
| `pane_commands` | string | `verbs_and_ask` | Commands typed in a pane | `verbs_and_ask` (Basic actions; ask for more), `verbs` (Basic actions only), `ask_every_time` (Ask every time) or `off` (Nothing). The basic actions are list, rename this tab, create, switch and detach. Never your full rights. With Nothing, such a command counts as an agent |
| `session_menu_entries` | boolean | `true` | Session entries in a tab's menu | Copy attach command and Detach other clients |
| `attach_prefix` | string | `ctrl+space` | Prefix in an attached terminal | The prefix of a terminal attached with `boltty-cli attach`: Ctrl with a letter, `space` or `\` (`ctrl+b`, `ctrl+\`), or `none`. `ctrl+i` and `ctrl+m` are refused, since a terminal sends them as Tab and Enter. Applies from the next attach. Another value is a config error: `attach_prefix must be a Ctrl chord (ctrl+ with a letter, space or \) or "none"; ctrl+i and ctrl+m are Tab and Enter` |
| `attach_detach_key` | string | `ctrl+\` | Detach key without a prefix | The key that detaches an attached terminal while `attach_prefix` is `none`. A Ctrl chord as above. With a prefix set it does nothing. Another value is a config error: `attach_detach_key must be a Ctrl chord (ctrl+ with a letter, space or \); ctrl+i and ctrl+m are Tab and Enter` |
| `attach_split_pane` | string | `focused` | Attaching to splits shows | `focused` (Last focused pane) or `picker` (Picker first). What attaching to a session with splits shows. Another value is a config error: `attach_split_pane must be "focused" or "picker"` |
| `attach_status_line` | string | `top` | Status line | `top` or `bottom`. Where an attached terminal shows its status line |
| `attach_prefix_keys` | string | `tmux` | Keys after the prefix | `tmux` (the prefix again, `d`, `s`, `o`, the arrows and `?`) or `minimal` (the prefix again, `d`, `s` and `[`) |
| `attach_forward_clipboard` | boolean | `false` | Pass copies to the outer terminal | A program's copy (OSC 52) in an attached terminal reaches the clipboard of the terminal you attached from. A request to read that clipboard is never passed on. Turning it on in the file waits for a yes in the window, as a looser `pane_commands` does. Turning it off applies at once. Another value is a config error: `attach_forward_clipboard must be a boolean` |
| `shell_output_mib` | integer | `1` | Shell output | 1 to 8 MiB. How much of what your shell prints the session server keeps for scripts and agents in each pane, beside the scrollback, once as printed and once masked. More reads further back and takes more memory. While the system keyring has not answered yet it keeps 8 MiB. A change reaches open panes at once: a smaller size gives memory back, a larger one holds for the output from then on. Settings > Sessions, Kept output. Another value is a config error: `shell_output_mib must be an integer between 1 and 8` |
| `finished_output_mib` | integer | `64` | Finished commands' output | `0` (no limit) or 16 to 4096 MiB for each pane. How much output of the finished commands that scripts and agents started in a pane is kept, as printed and masked together. Past it the oldest output goes and can no longer be read; exit codes stay. A running command does not count, and runs of `boltty-cli run` have no such limit. A change reaches open panes at once. Settings > Sessions, Kept output. Another value is a config error: `finished_output_mib must be 0 (no limit) or an integer between 16 and 4096` |
| `restore_scrollback_lines` | integer | `2000` | Saved lines per pane | 0 to 10000 (at most 1 MiB a pane). `0` saves no output and removes what was saved. Known secrets are masked before saving. A secret Boltty does not recognise is saved as printed. Settings > Sessions, After a restart. With Restore layout off, the row cannot change |
| `restore_save_seconds` | integer | `30` | Save every | 5 to 600 seconds. Also saved when you leave and when the server stops. Settings > Sessions, After a restart. With Restore layout off, the row cannot change |
| `restore_programs` | list of commands | empty | Programs to start again | At most 32 commands. Each is 1 to 256 bytes, trimmed, with no control characters. A pane running exactly one of these gets it typed at its new prompt. None means a restored pane starts nothing. Settings shows one field per command, with Remove, then Add a program. An emptied field removes that command. With Restore layout off, the rows cannot change |
| `restore_agents` | string | `typed` | Bring back coding agents | Which coding agents come back after a restart, each through its own `resume_command`: `off` (none), `boltty` (only those started from Boltty) or `typed` (also those you typed into a shell). With AI features off none comes back. A pane that ran an agent follows this setting, not `restore_programs` |
| `restore_when` | string | `connect` | Start programs and agents | `connect` (When you first connect) or `start` (As the server starts). Typed into the new shells. Settings > Sessions, After a restart. With Restore layout off, the row cannot change |
| `window_tabs` | string | `own` | Windows show | `own` (Own tabs) or `all` (Every tab). Settings > Sessions, Windows. Another value is a config error: `window_tabs must be "own" or "all"` |
| `instances` | list | empty | Settings > Servers, one card per instance | The session server instances other than `main`, at most 15, each an `<instance>` with its name, profile and the few settings it sets apart; see [Server instances](#server-instances). Reset page to defaults on Settings > Servers keeps the list |
| `profile` | string | `full` | Profile (Settings > Servers, main's card) | `full` or `light`: `main`'s own profile (see [Full and Light](sessions.md#full-and-light)). Another instance has its own `profile` in its `<instance>`. `boltty-cli instance profile main light` writes it and switches a running server at once. Another value is a config error: `profile must be "full" or "light" (main's profile)` |
| `log` | string | `off` | Logs (Settings > Servers, per server) | `off` (Off), `commands` (Commands: each command's line and exit status) or `commands_and_output` (Commands and output: their output too, and `raw/`). `main`'s own; an instance sets its own in its `<instance>`, and without one a Light instance logs commands and output and a Full one nothing. See [Logs](sessions.md#logs). Another value is a config error: `log must be "off", "commands" or "commands_and_output" (each command with its output)` |
| `log_folder` | path | `$XDG_STATE_HOME/boltty/logs` | Log folder | An absolute folder; each instance logs in its own folder under it. Another value is a config error: `log_folder must be an absolute path, such as /srv/boltty-logs` |
| `log_file_mib` | integer | `64` | Log file size | 1 to 4096 MiB. A log file that reaches it moves aside as `.1`, `.2` and so on; nothing is deleted |
| `log_keep_days` | integer | `0` | Keep logs for | 0 to 36500 days. `0` keeps every log. Otherwise session folders older than that are removed when the server starts |
| `reopen_windows` | boolean | `true` | Reopen windows at start | Starting Boltty with no window open reopens every window that closed together at the end of the last session; off, only the last one. Settings > Sessions, Windows |

### Server instances

`main` is the session server the top-level settings belong to. Every other instance is listed under `<instances>`, at most 15 of them, each with only what it sets apart. Every other setting is shared: an instance reads the top-level value. `boltty-cli instance new NAME` and Settings > Servers write this list; see [Command line](cli.md#instance).

```xml
<instances>
  <instance name="agents" profile="light">
    <max_terminals>64</max_terminals>
    <driven_from><instance>main</instance></driven_from>
  </instance>
</instances>
```

| Part | What it holds |
| --- | --- |
| `name` attribute | 1 to 32 lower-case letters, digits and `-`, starting with a letter. Not `main`, and each name once |
| `profile` attribute | `full` or `light`. Light when left out |
| `<driven_from>` | `<instance>` names whose panes may drive this one with session rights. Never the instance itself |
| `log`, `log_folder`, `log_file_mib`, `max_terminals`, `restore_layout`, `restore_scrollback_lines`, `keep_shells_on_upgrade` | This instance's own value of the top-level setting of that name, checked the same way |

A bad entry is a config error that names it, for example `instance agents: max_terminals must be an integer between 8 and 256`, `instance agents is listed twice` or `at most 16 instances: main and 15 more`. An element inside `<instance>` that is none of these is ignored.

## Editor

The compose box, then the code editor, then language servers. Each editor key has a
row. A language server's command is set from its row, which opens the file.

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `compose_spell_check` | boolean | `true` | Check spelling | Mark misspelled words in the compose box. Text over a shell's prompt is never checked |
| `compose_dictionary` | string | `en_US` | Dictionary | 1 to 64 ASCII letters, digits, `_` or `-`. Hunspell dictionary basename |
| `compose_dictionary_dir` | string | `/usr/share/hunspell` | Dictionary folder | An absolute directory of `NAME.aff` and `NAME.dic` |
| `compose_send_enter` | boolean | `false` | Enter after sending | After a compose send, press Enter. Never in an agent's own screen |
| `editor_font_family` | string or null | null | Font | A font name of 1 to 256 bytes, or null (Same as terminal) |
| `editor_font_size` | number or null | null | Size | 6 to 72 px, or null (the terminal's size) |
| `editor_soft_wrap` | boolean | `false` | Soft wrap | |
| `editor_line_numbers` | string | `on` | Line numbers | `on`, `relative` or `off` |
| `editor_tab_size` | integer | `4` | Tab size | 1 to 16 |
| `editor_insert_spaces` | boolean | `true` | Indent with | `true` is Spaces, `false` is Tabs |
| `editor_detect_indentation` | boolean | `true` | Detect from the file | |
| `editor_auto_close` | boolean | `true` | Close brackets and quotes | |
| `editor_undo_group_ms` | integer | `1000` | Undo groups typing within | 200 to 5000 |
| `editor_format_on_save` | boolean | `true` | Format on save | |
| `editor_format_timeout_ms` | integer | `2000` | Formatting may take | 500 to 10000. A slower server is skipped and the file is saved as it is |
| `editor_trim_trailing_spaces` | boolean | `true` | Trim trailing spaces | |
| `editor_final_newline` | boolean | `true` | End with a newline | |
| `editor_non_utf8` | string | `read-only` | Files that are not UTF-8 | `read-only` (Open read-only) or `refuse` (Don't open) |
| `editor_syntax_limit_mib` | integer | `8` | Colours up to | 1 to 64. Larger files open without colours |
| `editor_long_line_bytes` | integer | `20000` | Colours on lines up to | 1000 to 200000. Longer lines are drawn without colours |
| `editor_git_marks` | boolean | `true` | Marks in the gutter | Added, changed and removed lines against the last commit |
| `lsp_restarts` | integer | `5` | Restart a crashed server | 0 to 20 |
| `lsp_restart_minutes` | integer | `3` | Restarts counted within | 1 to 30. A crashed server is started again `lsp_restarts` times within this many minutes, then left stopped |
| `lsp_completion_delay_ms` | integer | `50` | Completions after typing | 0 to 1000 |
| `lsp_hover_delay_ms` | integer | `500` | Hover after | 100 to 3000 |
| `lsp_idle_stop_s` | integer | `60` | Stop a server with no files | 5 to 3600 |
| `language_servers` | object | Boltty's servers, below | one row per language | One entry per language. An entry replaces the default for that language. An empty `<command></command>` turns that language's server off. A language name is 1 to 32 lower-case letters, digits, `-` or `_`. An unknown field inside an entry is an error. Boltty never installs a server, and never reads server commands from a project folder |

`language_servers` in the file:

```xml
<language_servers>
  <rust><command><arg>rust-analyzer</arg></command><root_markers><marker>Cargo.toml</marker></root_markers></rust>
</language_servers>
```

`command` is a list of words, never one string. Boltty starts the program directly,
with no shell. An entry with an empty `<command></command>` turns that language's server off. `root_markers` are file names whose folder is the project root.
`initialization_options` and `settings` are JSON text: the first is passed when the
server starts, the second is the answer to `workspace/configuration`.

Boltty's default servers (command, then root markers). A command not on `PATH`
leaves that language without a server:

| Language | Command | Root markers |
| --- | --- | --- |
| bash | `bash-language-server start` | |
| c | `clangd` | `compile_commands.json`, `CMakeLists.txt` |
| cpp | `clangd` | `compile_commands.json`, `CMakeLists.txt` |
| csharp | `csharp-ls` | `global.json` |
| css | `vscode-css-language-server --stdio` | `package.json` |
| go | `gopls` | `go.mod` |
| html | `vscode-html-language-server --stdio` | `package.json` |
| java | `jdtls` | `pom.xml`, `build.gradle`, `build.gradle.kts` |
| javascript | `typescript-language-server --stdio` | `package.json`, `jsconfig.json` |
| kotlin | `kotlin-lsp --stdio` | `build.gradle.kts`, `settings.gradle.kts` |
| lua | `lua-language-server` | `.luarc.json` |
| markdown | `marksman server` | |
| php | `intelephense --stdio` | `composer.json` |
| python | `pyright-langserver --stdio` | `pyproject.toml`, `setup.py`, `requirements.txt` |
| ruby | `ruby-lsp` | `Gemfile` |
| rust | `rust-analyzer` | `Cargo.toml` |
| swift | `sourcekit-lsp` | `Package.swift` |
| toml | `taplo lsp stdio` | |
| typescript | `typescript-language-server --stdio` | `tsconfig.json`, `package.json` |
| yaml | `yaml-language-server --stdio` | |
| zig | `zls` | `build.zig` |

Personal spelling words go in `compose-words.txt` beside the selected config file.
The file is created only when you add a word. That path is not a config key.

## Agents

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `agent_pane_access` | string | `read+run` | New agent panes | `read+run` or `off` |
| `notify_needs_you` | string | `card-and-desktop` | Needs you | `card-and-desktop`, `card`, `desktop` or `nothing`. A desktop notification goes out only while the window is not focused, without actions. With AI features off, neither a card nor a desktop notice shows |
| `notify_done` | string | `card-and-desktop` | Done | The same values |
| `notify_stopped` | string | `card-and-desktop` | Stopped | The same values |
| `notify_card_seconds` | integer | `8` | Card stays for | 2 to 60. How long a done or stopped card stays. The pointer on it holds it. A needs-you card stays until it is answered |
| `notify_corner` | string | `bottom-right` | Cards in | `bottom-right` or `top-right` |
| `agents` | list | Claude Code `claude`, Codex `codex`, Pi `pi` | one row per tool, plus Add agent | Up to 32 tools. Each needs `name` and `command` (nonempty, at most 256 bytes, no controls) and may have `acp_command` (at most 4096 bytes). With `acp_command` the tool starts in Blocks. The command is split into words as a shell splits them (quotes and backslashes, nothing expanded). An entry may also have a `resume_command` (at most 256 bytes): after a restart it is typed in a pane that ran the tool, for example `claude --continue`; without one the pane comes back as a shell, and Boltty never guesses one. Settings shows it as **Resume command** under the tool. `resume_conversation_command`, shown as **Resume this pane's conversation**, (at most 256 bytes, `{conversation}` in it once, as a word of its own) is typed instead when Boltty knows which conversation the pane had open, for example `claude --resume {conversation}`. `conversation_file` (absolute or from `~/`, with `{pid}` in it) and `conversation_field` go together and say where the tool names its conversation; for the command `claude` Boltty knows both. An unknown field on an entry is ignored and named as `agents.<tool>.<field>` in the unknown-settings notice. Reset page to defaults leaves the list alone. With AI features off the tool rows and Add agent are hidden |

## AI help

A model's key is never in this file. An entry that holds a secret, in a field named
key, api_key or token, is refused. Settings > Accounts & models keeps keys in the system keyring, and writes
these entries as you switch models on. Without a keyring, cloud models are off and local ones work.

```xml
<ai_models>
  <ai_model>
    <name>local/qwen3-coder-30b-a3b</name>
    <kind>local</kind>
    <server>lmstudio</server>
    <protocol>openai</protocol>
    <url>http://localhost:1234/v1</url>
    <model>qwen3-coder-30b-a3b</model>
  </ai_model>
</ai_models>
<ai_default>local/qwen3-coder-30b-a3b</ai_default>
```

An entry needs `name` (at most 320 bytes), `kind` (`local` or `cloud`), `protocol`
(`openai`, `anthropic`, or `responses`: the Responses API, used by ChatGPT and xAI
sign-ins), `url` (http or https, at most 2048 bytes) and `model` (at most 256 bytes).
`server` and `provider` are optional, at most 64 bytes. Names must be unique. At most 32 models. Optional too:

- `auth`: the sign-in the model is reached through, with no key: `chatgpt` (protocol `responses`), `anthropic`
  (protocol `anthropic`) or `xai` (protocol `responses`). Left out, the model uses its provider's key.
- `tools`: `true` or `false`, whether Ask and the panel may use Boltty's read-only tools with this model. Left out, on
  for a cloud model and off for a local one.
- `context_window`: the model's context window in tokens, a whole number from 4096 to 10000000. Left out, the window
  the provider reports applies (detected when you press Test), else 256,000 for a cloud model and 32,768 for a local
  one.
- `prompt` and `prompt_mode`: the model's own prompt level, below.

### Model names

Boltty names a model `[auth]/provider/model`: `key/anthropic/<model>` through a key,
`signin/anthropic/<model>` or `signin/xai/<model>` through a sign-in, `signin/openai/<model>` through a ChatGPT
plan, and `local/<model>` for a local model, which has no auth word (`local/qwen/qwen3-coder`: the model may hold
slashes). The providers are `anthropic`, `openai`, `xai`, `google` and `local`; Google has no sign-in. A name in
this form must match its entry's fields, or the file is refused naming the entry. A name with no slash is your own
and stays as you wrote it.

`ai_default`, `ai_ask_model` and `ai_panel_model` may also leave the auth word out (`anthropic/<model>`): the
model's key row is used when the list has it, else its sign-in row.

Names Boltty wrote before this form (the model's id, or the id with its provider in brackets) are rewritten to it
once, in the file, when Boltty starts; the model choices that named them follow.

### System prompts

Ask and the help panel send the model a system text built from levels, each separated from the next by a blank
line: Boltty's default prompt, then your global, provider, model and feature prompts together in one `<addendum>`
block, then a locked part holding the tools and the answer form, which no setting changes. A level in `replace`
mode drops Boltty's default prompt and every level above it; `add`, the default, keeps them. Coding agents in panes
never receive any of this.

Each prompt holds at most 4,000 characters, with line breaks and no other control characters; an empty prompt is
the same as none.

```xml
<ai_system_prompt>Answer in British English.</ai_system_prompt>
<ai_provider_prompts>
  <anthropic><prompt>Keep answers short.</prompt><mode>add</mode></anthropic>
</ai_provider_prompts>
```

`ai_provider_prompts` holds one element per provider (`anthropic`, `openai`, `xai`, `google`, `local`), each with
`prompt` and `mode`. A model's own level is `prompt` and `prompt_mode` in its `ai_models` entry. Reset page to
defaults leaves the provider, model, Ask and panel prompts alone.

`ai_endpoints` lists the local endpoints Accounts & models keeps, at most 16, each
`<ai_endpoint><kind>LM Studio</kind><url>http://localhost:1234/v1</url></ai_endpoint>`
with `kind` LM Studio, Ollama or Other and an http or https `url`. `ai_default`, `ai_ask_model` and `ai_panel_model`
must name a model in the list, or be left out (null). Not set means no model for
`ai_default`, and Same as default for the other two.

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `ai_models` | list | empty | Accounts & models, the model switches | As above. No Reset. Reset page to defaults leaves the list and the model choices alone |
| `ai_endpoints` | list | empty | Accounts & models, Local endpoints | As above. No Reset |
| `ai_default` | string or null | not set | Default model | The name of one model, or not set (None) |
| `ai_ask_model` | string or null | not set | Ask in the input | The name of one model, or not set (Same as default) |
| `ai_panel_model` | string or null | not set | Help panel | The name of one model, or not set (Same as default) |
| `ai_send_shell_folder` | boolean | `true` | Shell and folder | Send the shell's name, the current folder and its git branch |
| `ai_context_lines` | integer | `50` | Recent output | 0 to 2000. `0` sends none. Secrets are masked before anything is sent. That is not a setting |
| `ai_block_lines` | integer | `400` | Attached block | 10 to 5000 |
| `ai_connect_timeout_s` | integer | `5` | Connect | 1 to 60 |
| `ai_first_word_timeout_s` | integer | `60` | First word | 5 to 600 |
| `ai_idle_timeout_s` | integer | `30` | Between words | 5 to 600 |
| `ai_answer_timeout_s` | integer | `300` | Whole answer | 30 to 3600 |
| `ai_answer_kib` | integer | `64` | Longest answer | 4 to 1024 |
| `ai_max_tokens` | integer | `4096` | Most tokens asked for | 256 to 65536 |
| `ai_default_prompt` | string | Boltty's default prompt | Boltty's default prompt | Up to 4,000 characters. Reset to default removes the key, so a later release's wording applies |
| `ai_system_prompt` | string | empty | Global prompt | Up to 4,000 characters |
| `ai_system_prompt_mode` | string | `add` | Global prompt | `add` or `replace` |
| `ai_ask_prompt` | string | empty | Ask in the input | Up to 4,000 characters. Reset page to defaults leaves it alone |
| `ai_ask_prompt_mode` | string | `add` | Ask in the input | `add` or `replace` |
| `ai_panel_prompt` | string | empty | Help panel | Up to 4,000 characters. Reset page to defaults leaves it alone |
| `ai_panel_prompt_mode` | string | `add` | Help panel | `add` or `replace` |
| `ai_provider_prompts` | map | empty | In the provider's card | As above. Reset page to defaults leaves it alone |
| `ai_tool_turns` | integer | `4` | Tool turns | 0 to 10. `0` offers no tools |
| `ai_auto_compact` | boolean | `true` | Auto-compact | Summarise earlier messages when a conversation nears its context window. Off, nothing is summarised or cut |
| `ai_compact_at` | integer | `80` | Compact at | 50 to 95, percent of the context window |
| `ai_compact_keep_tokens` | integer | `8000` | Keep the latest | 1000 to 100000 tokens kept word for word, never more than a quarter of the window |
| `ai_compact_idle_minutes` | integer | `5` | Compact after idle | 0 to 240. `0` turns it off |
| `ai_compact_idle_share` | integer | `50` | Idle needs at least | 10 to 95, percent of the context window |
| `ai_retry_max` | integer | `4` | Retries | 0 to 8 |
| `ai_conversation_days` | integer | `30` | Keep conversations | 1 to 365 days after a conversation's last use |
| `ai_conversation_mib` | integer | `64` | Conversations size | 8 to 1024 MiB for all saved conversations |

An AI help key Boltty does not read is ignored, like any other unknown key.

## Editor colours

Editor panes colour code with tree-sitter (the languages are in [the editor](editor.md)). The colours come from the
window theme (`theme`, `theme_dark`, `theme_light`), never from `terminal_colors`, so every theme has matching code
colours and a theme switch recolours open files at once:

| Token | Colour |
| --- | --- |
| keyword | ANSI 5 |
| function | ANSI 4 |
| type | ANSI 3 |
| string | ANSI 2 |
| number | 40% ANSI 1 and 60% ANSI 3 |
| constant, macro | ANSI 6 |
| comment | 51% of the way from `background` to `muted_foreground`, italic (66.4% in a dark theme) |
| everything else | `foreground` |

Line numbers in the gutter are dim, well behind the code. Files over the colour limit stay plain
(`editor_syntax_limit_mib`). There is no setting for the colours themselves.

## Other settings

Personal spelling words go in `compose-words.txt` beside the selected config file, or in the normal Boltty config
directory. The file is created only on Add. `compose_words` is an internal path, not a config key. Missing
dictionaries leave the compose box usable, with a visible spelling error.

What a restore needs is kept by the session server in `$XDG_STATE_HOME/boltty/restore/` (or
`~/.local/state/boltty/restore/`), one folder per socket, even with an explicit config file. It holds the layout, names,
folders, sizes and the command each pane was running, and each pane's saved output, masked. It never holds the
environment or editor drafts. The 2.0 window's `layout.json` is read once by a server on the default socket and then
removed. See [restore after a restart](terminal.md#restore-after-a-restart).

A program in a pane can ask for a notification itself, with OSC 9 (`ESC ] 9 ; body BEL`) or OSC 777
(`ESC ] 777 ; notify ; title ; body BEL`). Boltty shows it as a desktop notice (unless `notify_after_seconds` is 0) and
marks the pane's side tab "needs you" until a key is typed into the pane, as a bell does. Its title and body are
terminal text, so they are masked like the screen, cleaned of control and bidirectional characters and cut to 200
characters. A payload over 1000 bytes, or one that is not UTF-8, is dropped. OSC 9;4 progress reports and OSC 9's other
numbered subcommands are not notifications.

## History

Saved commands live in `$XDG_DATA_HOME/boltty/history.sqlite3` (or under `~/.local/share`
when `XDG_DATA_HOME` is unset).

| Key | Type | Default | Settings row | Allowed values |
| --- | --- | --- | --- | --- |
| `history` | boolean | `true` | Save history | `false` creates no file and writes nothing |
| `history_days` | integer | `90` | Keep for | 0 to 3650. Saved commands older than this are deleted at server start and daily. `0` keeps everything |
| `history_output_kib` | integer | `256` | Output per command | 1 to 65536. Masked output stored per command, cut on a UTF-8 boundary |

## Reset

Reset to default removes that setting's key (and `font_size_pt` with `font_size`).
It does not write the default back, so a later change of the default reaches you.
Reset page to defaults asks first, then removes every changed setting on that page.
It leaves your own data alone: agent tools, AI help's models and model choices,
language-server entries you added, and the compose word list. Window colour
overrides (`colors`) and terminal colours go with their page's reset.

Shortcuts are not settings. The Keys page lists them and does not write the file.

<!-- sources: crates/boltty-state/src/instances.rs, crates/boltty-state/src/config.rs (Config, DEFAULTS, window_defaults, read_json, CLOSE_WITHOUT_ASKING, PROJECT_SERVERS_KEY), crates/boltty-state/src/config_xml.rs (load_soft, is_soft, migrate, modernize), crates/boltty-state/src/unknown_keys.rs, crates/boltty-state/src/platform.rs (settings_path, state_folder, gnome_cursor_blink), crates/boltty-state/src/editor_config.rs (NUMBERS, BOOLS, DEFAULT_SERVERS), crates/boltty-state/src/ai_config.rs (NUMBERS, FIELDS, MODELS_MAX), crates/boltty-state/src/themes.rs (COLOR_TOKENS, is_retired_color, default_id, BUILTINS), crates/boltty-state/src/retired.rs, crates/boltty-state/src/restore.rs, crates/boltty-state/src/accounts.rs, crates/boltty-state/src/prompt_stack.rs, crates/boltty-state/src/look.rs (COLOR_TOKENS), crates/boltty-state/src/pane_input.rs (LINE_EDITORS), crates/boltty-state/src/cursor_blink.rs, crates/boltty-state/src/layout_store.rs, crates/boltty-state/src/terminal_schemes.rs, crates/boltty/src/main.rs (with_window_defaults, usage: boltty --config FILE, --post-ai), crates/boltty-cli/src/main.rs (usage, import-colors), crates/boltty-cli/src/colours.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-cli/src/update_command.rs, crates/boltty/src/settings/pages/sessions.rs, crates/boltty/src/main_window/sessions.rs, crates/boltty-server/src/main.rs, crates/boltty-client/src/programs.rs, packaging/linux/boltty-server.service, packaging/arch/PKGBUILD, packaging/arch-git/PKGBUILD, crates/boltty/src/tokens.rs (TERMINAL_FONT_SIZE, TERMINAL_FONT_FAMILY, TERMINAL_LINE_HEIGHT, SETTINGS_POLL_MS), crates/boltty/src/controls.rs (DEFAULT_INTERFACE_FONT), crates/boltty/src/window_theme.rs (PICKER_DARK, PICKER_LIGHT), crates/boltty/src/fonts.rs (BUNDLED), crates/boltty/src/settings.rs (Page, page_reset), crates/boltty/src/settings/pages/general.rs, crates/boltty/src/settings/pages/accounts.rs, crates/boltty/src/settings/pages/appearance.rs, crates/boltty/src/settings/pages/terminal.rs, crates/boltty/src/settings/pages/editor.rs, crates/boltty/src/settings/pages/agents.rs, crates/boltty/src/settings/pages/ai_help.rs, crates/boltty/src/settings/pages/history.rs, crates/boltty/src/settings/pages/keys.rs, crates/boltty/src/settings/pages/themes.rs, crates/boltty/src/settings/pages/language_servers.rs, crates/boltty/src/editor_pane.rs (syntax_colors), assets/terminal-schemes/schemes.json (40 schemes), crates/boltty-core/src/terminal.rs (64 KiB clipboard reply), crates/boltty-vt/FORK.md (OSC 52 1 MiB), crates/boltty-core/src/platform/linux.rs (history.sqlite3) -->
