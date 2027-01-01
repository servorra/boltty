# The terminal

Each pane is a terminal. Commands the shell marks are drawn as blocks. The session server keeps those shells running after you close the window.

## Fonts and ligatures

The terminal font is JetBrains Mono at 16 px, with a line height of 1.2, when the settings file names none. The interface font is Inter. Settings > Appearance > **Terminal font**, **Font size**, **Interface font**, **Line height** and **Cell width** change them. Font size is 8 to 32 px. Line height and cell width are 1 to 2.

**Ligatures** is off by default (`font_ligatures`). On, a font that has them draws pairs such as `->` and `!=` as one glyph (`liga` and `calt`). Each character still keeps its own cell, and the cursor covers one cell. The editor does not draw ligatures.

These families are bundled, and they appear in the font menu whether or not the system lists them: Geist Mono, JetBrains Mono, Fira Code, Cascadia Code, Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka. Symbols Nerd Font Mono is the first fallback, for icons. You can also type any installed monospace family.

A `font_family` that names no installed or bundled family is replaced by JetBrains Mono. The notice says so and tells you to install that font or pick another in Settings > Appearance. With no `font_family` at all, the terminal uses the bundled JetBrains Mono.

## The cursor

The cursor follows the program (`DECSCUSR`). A block is the usual shape. An underline and a vertical bar are the other two. The bar and the underline are 1.5 logical pixels thick, and at least one device pixel. While the window is not focused, a block cursor is drawn hollow.

There is no cursor-shape setting. Blink is separate: Settings > Terminal > **Cursor blink** is **System**, **On** or **Off** (`cursor_blink`, default `system`). **On** uses **Blink cycle** (`cursor_blink_time_ms`, default 1200) and **Stop blinking after** (`cursor_blink_timeout_s`, default 10). The cursor shows for half the cycle and hides for half, only while the window has focus. Each key restarts it. After the timeout it stays shown.

The cursor colour is the terminal's cursor colour, or the text colour when that is unset. See [Themes](themes.md#terminal-colour-schemes).

## Colours

`terminal_colors` sets the terminal's background, text, cursor, selection and 16 ANSI colours apart
from the window theme; the title bar, tools panel and status line keep the theme. Unset entries follow
the theme. Code in editor panes keeps the window theme's colours too (see
[editor colours](config.md#editor-colours)).

### Colour schemes

Settings > Terminal has colour rows for **Background**, **Foreground**, **Cursor**, **Selection** and the 16 ANSI
colours (**Black** through **Bright white**), followed by **Colour scheme**. **Colour scheme** lists **Follow the
window theme** (the default: no `terminal_colors`) and 40 built-in schemes: the default colours of xterm, GNOME
Terminal (and Ptyxis), Konsole, Windows Terminal (Campbell), macOS Terminal, iTerm2, Alacritty, Kitty, WezTerm and
Ghostty, then Ayu Mirage, Catppuccin Latte and Mocha, Dracula, Everforest Dark and Light, GitHub Dark and Light,
Gruvbox Dark and Light, Kanagawa and Kanagawa Dragon, Material, Monokai, Night Owl, Nord, Oceanic Next, One Dark and
One Light, Rosé Pine, Moon and Dawn, Solarized Dark and Light, Tokyo Night, Storm, Moon and Day, Tomorrow Night and
Zenburned. Each built-in row shows the scheme's name and a swatch of its background colour; picking a scheme writes all
20 of its colours to `terminal_colors`, and **Follow the window theme** clears `terminal_colors`. While the window
follows Omarchy, changing a terminal colour or scheme changes only those terminal colours and everything else keeps
following Omarchy. Where each scheme's colours come from, with its licence, is in
[assets/terminal-schemes/SOURCES.md](https://github.com/servorra/boltty/blob/main/assets/terminal-schemes/SOURCES.md).

### Importing another terminal's colours

From a shell:

```sh
boltty-cli import-colors ~/Downloads/Nord.itermcolors
boltty-cli import-colors --config ~/.config/boltty/config.xml kitty-theme.conf
```

It reads iTerm2 `.itermcolors`, Windows Terminal JSON schemes (a `settings.json` gives its first
scheme), Alacritty TOML and YAML, Kitty `.conf`, Ghostty theme files, WezTerm TOML, Konsole
`.colorscheme`, Xresources and Ptyxis `.palette` files (their `[Dark]` section), telling them apart by
content and extension, and saves the colours in `terminal_colors`; a running window shows them within
a second. A file without a cursor colour draws the cursor in its foreground; one without a selection
colour (Konsole, Xresources, Ptyxis) gets the colour a quarter of the way from its background to its
foreground. A file that is not a colour scheme, or is larger than 1 MiB, is refused (exit 1) and the config file is left alone.

Each import is also saved as `terminal-schemes/<file name>.json` next to the config file.

`boltty-cli terminal-colors import FILE.palette` still prints a Ptyxis palette's `[Dark]` section as
`terminal_colors` JSON.

## Images

Programs can draw images in a pane with the Kitty graphics protocol (`ESC _ G ... ESC \`) or iTerm2's inline
images (`ESC ] 1337 ; File=... : <base64> BEL`, as `imgcat` sends them). An image is drawn at its cells, moves with
the text when it scrolls, shows in the scrollback while its lines are kept, and goes when they are gone or when the
program deletes it. Images on the alternate screen go when the program leaves it.

- Kitty: direct transmission of RGB, RGBA and PNG, in chunks, stored images placed by ID, and deletion; `c` and
  `r` give the size in cells, otherwise the image's own size in the pane's cells. The cursor then moves to the cell
  after the image's last row, unless `C=1`.
- iTerm2: PNG, JPEG and the first frame of a GIF; `width` and `height` in cells, `px`, `%` of the grid or `auto`,
  and `preserveAspectRatio` (kept by default: the image fits the box at its top left). Only `inline=1` is drawn;
  a download (`inline=0`) is ignored and no file is ever written. The cursor then moves to the start of the line
  below the image.
- Limits, for both: at most 4096 pixels per side and 64 MiB of decoded pixels per image, at most 4096 images and
  4096 placements, a Kitty transfer of at most 16 MiB and an iTerm2 image of at most 1 MiB. The size is read
  before an image is decoded; anything over a limit, malformed or cut short draws nothing.
- New panes get `PI_IMAGE_PROTOCOL=kitty` (unless you set it), so programs that read it, such as pi, send Kitty
  images.

## Mouse

When a program asks for the mouse (mc, vim with `mouse=a`, htop), clicks, drags and the
wheel go to it as xterm reports them: modes 1000 (buttons), 1002 (motion with a button held),
1003 (all motion), with the 1006 (SGR) or 1005 (UTF-8) encodings or the original byte form.
Reports carry Shift, Alt and Ctrl, as VTE sends them; each wheel notch is one report. Nothing is
reported while the view is scrolled back into the history. The pointer is an arrow while a program
has the mouse and an I-beam over terminal text otherwise. Hold Shift to select or middle-click
paste anyway; the pointer turns to the I-beam while Shift is held. In an attached terminal
(`boltty-cli attach`), mode 1004 focus reporting is forwarded to the outer terminal.

A program that turns on focus reporting (mode 1004) gets `ESC [I` when its pane gets the keyboard
and `ESC [O` when the pane loses it, to another pane or because another window became active.

Otherwise the mouse selects text, as in Ptyxis: drag for characters (Ctrl+drag for a rectangle),
double-click for a word, triple-click for the line, Shift+click to extend. The selection is drawn
in the theme's selection colour, works over the history, and goes to the PRIMARY selection, so
a middle click pastes it. It stays put as output scrolls and goes away when the text it covers
changes. Ctrl+Shift+C copies it to the clipboard; Ctrl+Shift+V pastes the clipboard.

Pasting follows VTE: control characters become visible symbols (U+2400 and up) instead of
running, line feeds become carriage returns, and the text is wrapped in `ESC [200~` …
`ESC [201~` when the program turned on bracketed paste.

A right-click over an `http` or `https` address offers **Open link** and **Copy link**. **Open link** starts `xdg-open` with that address. Any other address is refused. The menu shows `Ctrl+click` beside **Open link**.

`Ctrl+click` a `path:line` opens that file in the editor. See [the editor](editor.md#opening-a-file).

A right-click opens the pane's menu: copy and paste, links, the command under the pointer (including **Ask about
this**), find, compose, splits, the agent, agent access, Classic mode, start this again after a restart, reset and close (see
[shortcuts](shortcuts.md#mouse-in-a-terminal-pane)). While a program has the mouse, a plain right-click goes to the
program, and Shift+right-click opens the menu. **Reset terminal** turns off
what a crashed program can leave on (mouse reporting, bracketed paste, application keys, the
alternate screen, a scroll region, colours and character sets) and keeps the text, as VTE's reset
does. **Reset and clear** is a full reset: the screen and the history go too.

When the shell in a pane exits (`exit`, Ctrl+D, or killed by a signal), the pane closes, as in
Ptyxis: its tab goes with it when it was the tab's last pane, and after the last pane the window
and its server exit, as Ctrl+Shift+W does. A command an agent started in a tab of its own leaves
the tab in place, so the agent can still read its output and exit code.

On a full-screen program's screen (the alternate screen) with no mouse mode, a wheel notch sends
max(1, ⌈lines ÷ 10⌉) Up or Down keys, as VTE does (mode 1007, on by default). On the normal
screen the wheel scrolls the history; typing to the shell brings the view back to the newest
rows, as VTE does. Ctrl+wheel zooms.

With **Smooth scrolling** (`smooth_scrolling`, on by default in Settings > General), a wheel notch glides the
terminal's history (3 lines a notch) over 160 ms and comes to rest on the same whole line as without it, so selection,
links and copy see the same rows. A touchpad moves the history directly by its own pixels and settles on a whole line
once it rests (120 ms). Output arriving at the bottom never glides. **Smooth scrolling** also glides Settings, the side
tabs and the editor (including Page Up and Page Down in the editor).

**Animations** (`animations`, on by default in Settings > General) controls motion across the window: switches,
segmented switchers, menus, the palette, dialogs, panels, side-tab projects, Files folders, carets and smooth
scrolling. With **Animations** off, or in a window without focus, every scroll and transition jumps at once, and a
window with nothing moving draws no frames.

## Keys

`TERM` is `xterm-256color`, and keys are sent as xterm sends them; see
[keyboard shortcuts](shortcuts.md). Programs such as mc get F1–F12 and application cursor keys.

## Command input

With `command_input` `editor` (the default) each terminal pane has an input at its bottom, under a
hairline: chips for the pane's folder, its git branch and the shell, the Agent access and Classic switches (a click
toggles each), then the line you write, with a Shell | Agent | Ask switch at the right. The chips have no border and
no fill; the pointer over one that acts lights it. In a narrow pane the facts give way first: the shell chip goes,
then the branch is cut at its end with "…" and goes, then the folder is cut from its start and goes. The switches and
their words stay; the words go only when not even they fit beside the switches.

### Classic panes

A pane's **Classic** switch (also **Classic mode** in the pane's menu, and "Pane Classic mode" in the palette, for the
focused pane) makes that pane a plain terminal: the editing line goes, keys go straight to the shell, and the shell
shows its own prompt from its next prompt on. The same shell keeps running; nothing restarts. Under a Classic pane a
slim row stays: folder, branch, Agent access and Classic. A Classic pane has no agent support: its agent access is
turned off and its switch is greyed ("Not in a Classic pane: turn Classic off first."), and Ask, Agent mode and
starting an agent are not offered there (their palette rows are greyed with the same reason, and Ctrl+Shift+K,
Ctrl+Shift+G and Ctrl+Shift+A only say it). Turning Classic off brings the editing line and the Shell | Agent | Ask
switch back; agent access stays off until you turn it on.

New panes start Classic while `command_input` is `classic`; changing that setting switches every open pane with it.
Switching one pane never changes the setting. The session server keeps each pane's mode: a window started again on
it shows the same panes Classic, and so does the restore after a restart (`restore_layout`).

Agent puts the input in Agent mode: it takes a task for an agent instead of a command, and a chip at the left of
the switch names the agent tool it starts (the first in the config's `agents`; a click on the chip takes the next).
Enter starts that tool in this pane with the text as its first prompt, Alt+Enter in a split to the right. A tool
with an `acp_command` starts in Blocks, in the pane's folder; any other has its command typed into the shell with
the text as its argument. Shell puts the input back. Ctrl+Shift+G still opens the [agent picker](agent-pane.md).

The task reaches the agent as exactly one argument, quoted for the shell that reads the line: POSIX quotes for
bash, sh, dash and zsh, fish's own for fish, and for a nested shell the rules of that shell. Control characters are
left out (Tab too; a newline stays inside the quotes), and the command is typed only once the shell waits at its
prompt. Refused, with the reason under the input and the task kept: a task that starts with "-" (the agent would
read it as an option), a shell whose quoting Boltty does not know, and Enter in Agent or Ask mode while a program
(python, `read`, a nested shell) reads the line: the text never goes to that program.

### History panel

Ctrl+R in the input at a shell prompt opens the history panel: a search over the commands run before, newest at
the bottom beside the field, the input's text as the first search. Every word must be in the command, its letters
in order with others allowed between them; a word with a capital letter matches case; matches are listed by time
alone. Each command shows once with its latest run (exit code, folder, how long ago) and how many times it ran in
the scope; the line under the list shows the whole command and where it last ran. Up (or Ctrl+R) goes older, Down
newer. Alt+S moves the scope (Everywhere, This repository with its worktrees, This folder), Alt+F hides commands
whose last run failed, Alt+A adds the commands agents ran, marked with the agent's name; all three are kept while
the window is open. The header has a button for each, and the last line names the keys. Enter puts the command in the input as one undo step, Ctrl+Enter also runs it; a double click
is Enter. Control characters other than tab and newline are shown as marks and never reach the input. Shift+Delete
asks, and Shift+Delete again deletes every saved run of the command, its text overwritten in the file.

All session servers save to one history. When the list holds commands another server ran, a row whose latest run was
there ends with `on NAME`, and Alt+V, or the button This server only, lists the runs of this window's server alone: exit
code, folder, time and count are then those of its runs. It is off in a new window. Shift+Delete still deletes every
server's runs, and its question says so.

The list comes from the [saved history](history.md) and from what this window ran, read off the drawing thread.
Commands that held a secret are left out and counted. With `"history": false` only this window's commands are
listed. In [a window for another machine](#a-window-for-another-machine) the list, the repositories and Shift+Delete are
the host's, and this computer's history is neither shown nor changed; when the host cannot be reached or its server is
too old for this, the panel says so. The palette's "Search history" opens the panel whatever the shell binds Ctrl+R to; with the classic input a
taken command is pasted at the prompt without Enter.

Which Ctrl+R (`history_ctrl_r`): Boltty's shell scripts for bash, zsh and fish say at each prompt whether Ctrl+R
still runs the shell's own history search (fish's history pager in fish). When it is bound to something else (fzf,
atuin, a `bind -x`, a fish `bind`), or the shell does not say, the typed line is handed to the shell without Enter,
followed by Ctrl+R, and the input steps aside until the next prompt ("Ctrl+R went to the shell: keys go to it until the
next prompt."). Text of several lines cannot be handed over, so for it the panel opens. Over a running
program, python or psql included, Ctrl+R goes to the program with the typed line.

Ask (Ctrl+Shift+K, or the switch's third choice) makes the input a question for a model of your own, set up in
Settings > Accounts & models and chosen in Settings > AI help ([config](config.md#ai-help)); a chip at the left of the
switch names the model that answers
(a click takes the next one). Enter asks, and "Working out a command" shows until the answer comes; Esc stops it and
leaves the question to edit. The answer comes back as one command, put into the input in Shell mode with the model's
one-line explanation under it: Enter runs it as if you had typed it, and you can edit it first; Esc goes back to the
question. Only a command of one line, with no control characters and at most 4096 bytes, is put in, and the input
wraps it so all of it shows. When the request is coding work, Ask offers to start an agent in Agent mode with your
words as its task, and nothing starts until you choose. A model that does not answer says what failed and how to
fix it, with Retry, Choose model and Accounts & models.

The help panel (Ctrl+Shift+H, or the title bar's button) sits beside the panes and shows the focused pane's
conversation with the model, the same one Ask uses. Commands in its answers are cards with Put in input and Copy,
never Run; under each question it says what was sent with it and how many secrets were hidden. "Ask about this" on a
block's actions and in its right-click menu opens the panel with that block attached; Enter with nothing typed asks
"Why did this fail?" for a block that failed and "What does this output mean?" for one that did not. **Open in its
own window**, in the panel's header or the command palette, moves the panel into a separate window with the same
conversation live both ways, and **Put back** docks it again. While it is in its own window, Ctrl+Shift+H brings that
window to the front, closing it loses nothing, and it follows the main window's theme, Corner roundness and Animations
setting and remembers its size.

With AI features off there is no switch, no Agent mode, no Ask and no help panel.

- Write as in an editor: click to place the caret, drag or Shift+arrows to select, Ctrl+Z and
  Ctrl+Shift+Z to undo and redo, Shift+Enter for another line (up to 8 show; more scroll).
- bash colours come from tree-sitter-bash's own highlight query, in the theme's terminal colours:
  commands blue, strings green, variables cyan, flags violet, comments in the muted colour.
- Up recalls older commands that start with what you wrote before the first Up; Down goes back. This pane's own
  commands come first, then those of the window's other panes and the saved [history](history.md) together, newest
  first, each command once.
- Grey ghost text offers the first of these that starts with what you wrote; Right or End at the end of the line
  takes it, Enter never does.
- From the saved history come the newest 5,000 different commands you ran, in any folder and on any of this machine's
  session servers. Commands that held a secret and commands agents ran are left out, as in the history panel. A
  line with a secret that you typed in this window comes back as you typed it while the window is open; it is never saved
  that way. A command deleted in the panel is no longer offered. With `"history": false` only this window's commands
  are. In a window for another machine the saved commands are that machine's, never this computer's; when they cannot be
  had, only the window's own are offered.
- Tab completes the word at the caret. After the command word it asks the pane's own shell, as its
  prompt would: fish's `complete` rules, or bash's programmable completion (bash-completion, when the
  system's bashrc or your ~/.bashrc loads it), in a separate shell started for the question, so the
  pane's shell never sees it. For the first word, and when the shell offers nothing (or takes more than
  a second), Boltty completes on its own: commands from PATH and bash builtins for the first word, git
  branches after `git checkout` or `git switch`, otherwise files and folders relative to the pane's
  folder (a folder gets its `/`, an option ending in `=` nothing, other completions a space). One match goes in at once; more open a
  list above the input, in name order (as readline lists them, whichever completer found them): Tab or Enter takes the highlighted item (Enter then runs the line), Up and
  Down move, Escape closes it.
- Enter sends the text to the shell as one bracketed paste and a carriage return, so a multi-line
  text is one submission and one block. Ctrl+C clears the text, or on an empty line goes to the
  shell; Ctrl+D on an empty line, and Ctrl+L, go to the shell too.

The input steps aside, dimmed, and keys go straight to the program while a command runs (it says
"A command is running: keys go to it. Ctrl+C stops it."), while a program uses the alternate screen
(vim, less, mc), and in a shell that sends no OSC 133 marks. It comes back at the shell's next prompt.
Its rows stay reserved meanwhile, so the terminal is not resized at each command.

Inside a command the input also serves a program that reads a line: Python's REPL, node, psql, sqlite3, irb,
ghci, a nested shell without marks, or `read` in a script. While a command runs, the window asks the session
server every 150 ms who waits for the pane's input: the process blocked reading the terminal (in `read`, or in a
`poll`, `select` or epoll wait that watches it), its name, and the terminal's line settings. The input takes the
keys when:

- the program reads a line with the kernel editing it and echo on (`read`, `cat`, a program without a line
  editor), whatever the program is;
- the program reads with the terminal raw, as every line editor does, and it is on Boltty's list (python,
  python3, ipython, ipython3, node, deno, bun, psql, mysql, mariadb, sqlite3, irb, ghci, lua, R, bc, bash, sh, dash, zsh,
  fish, plus the config's `line_input_programs`) and was started without a script or code to run (`python3`,
  `node`, not `node agent.js` or `python3 -c ...`). So an agent's TUI (Claude Code and Codex run as node scripts),
  fzf, a menu or a `sudo` started from inside python keep their keys: the name is the reading process's own,
  not its process group's.

A line read with echo off is a password prompt (getpass, sudo, ssh): the input steps aside and says "The program
asks for a secret: keys go to it, nothing is kept." Nothing typed there passes through the input.

In a program, Enter sends the line as typed and a carriage return (a multi-line text as one bracketed paste, when
the program turned bracketed paste on), and an empty line is sent too: it ends a block in Python. Before sending,
the input asks the server again; if the program no longer reads a line (it went raw, another program reads, echo
went off), nothing is sent and the text stays in the input. Whenever the evidence changes the input steps aside at
once; it never forwards what it holds. Lines sent to a program join that program's own history (python3's lines
ghost and recall only in python3, never at the shell prompt), kept in memory for the window's life and never
saved; a line holding what the masker hides is not kept. Tab completes the word at the caret from that history and
the words on the screen; Shift+Tab hands the text to the program without Enter, so its own completion and editing
take over the line, and its keys go to it until Enter, Ctrl+C or Ctrl+D.

A shell started inside a command (fish, which sends its own marks, zsh, which finds Boltty's integration through
`ZDOTDIR`, bash with the line below, ssh to a shell that sends marks) prompts with marks of its own: the input
takes keys at its prompt as at the pane's shell, and its commands are blocks of their own. The block of the command
that started it (`fish`, `bash -i`, `ssh host`) stays open, its card ending where the inner shell begins, and
finishes with its exit status when the inner shell exits (`exit`, `logout` or Ctrl+D).

Boltty starts bash as `bash --init-file <boltty.bash> -i` (the script reads /etc/bash.bashrc, then ~/.bashrc) and zsh with its own `ZDOTDIR` that reads
your `.zshenv` and `.zshrc` first, then adds the marks and OSC 7 folder reports; fish starts as
`fish --init-command 'source <boltty.fish>'`, after your own config, and adds only a mark saying what Ctrl+R does,
since fish 4 writes its own prompt marks. The scripts live in
`$XDG_RUNTIME_DIR/boltty/shell-<version>-<uid>/`, made when the session server first starts bash, zsh or fish in a tab;
tabs running other programs neither make it nor clean up other versions' folders. In editor mode the prompt prints only the marks
(the block's meta line shows the folder instead); in classic mode your own `PS1` (or zsh `PROMPT`)
prints between them. A bash started inside a pane (a nested shell) sends the marks too if you add this
line to `~/.bashrc`:

```bash
[ -n "$BOLTTY_SHELL_DIR" ] && . "$BOLTTY_SHELL_DIR/boltty.bash"
```

It does nothing outside Boltty. In a pane it is safe: the pane's own bash reaches it while Boltty's script reads
`~/.bashrc`, and sourcing `~/.bashrc` again later reaches it a second time, but the marks are only loaded once and
the rc files are not read again. `BOLTTY_SHELL_DIR` and `BOLTTY_TAB` are exported, so shells started from the pane
find the script. `VTE_VERSION` is not passed to programs, so Fedora's `vte.sh` does not add its
own marks. Agents' commands run as given, without the integration. Shells get `fish_handle_reflow=0`
unless it is already set: Boltty reflows wrapped lines itself on a resize, and fish's own repaint on top
of that left a broken copy of the prompt behind at every width change. bash's readline always draws its
prompt line again after a resize, from the start of the row the cursor is on, so Boltty's bash marks say
`133;A;redraw=1`: on a resize at such a prompt Boltty empties the prompt's line and puts the cursor at its
start before reflowing, and readline draws one clean prompt there. A prompt mark at column 0 always starts
a line of its own, also after fish's padding of output that ended without a line break. The bash, zsh and fish marks
also carry `ctrl_r=default` or `ctrl_r=bound` (whether Ctrl+R still runs the shell's own history search, read
without a fork) and `n=PID.COUNT`, a number for each prompt: a prompt readline or zle draws again (after a
`bind -x` or a widget) keeps its number and is not counted as a new prompt.

## Moving tabs and projects

In the side tabs, drag a tab's row to move it within its project or into another one, or a project's header to move the
whole project.
A press that moves more than 4 px is a drag; less is a click, which does what it always did. While you drag, the row
stays in place, dimmed, a card with its name follows the pointer, and a 2 px blue line shows where it will land: above
the middle of a tab (with its pane rows) it goes before that tab, below the middle after it. A project lands only
between whole projects, folded or open, and stays as it was. A drag never changes which tab is shown or where the
keyboard is.

A tab dropped on another project joins it: between two of its tabs there, or at its end when dropped on its header,
which lights up. Below the list a place for a new group shows while a tab is dragged. See
[putting tabs together](projects.md#putting-tabs-together). Over the filter or Other the pointer shows "not allowed", and
a release there changes nothing; nor does a release over the row being dragged. Other (tabs outside any repository) stays last:
it cannot be dragged and nothing goes below it. Esc cancels a drag at once, with the button still held, and so does
the window losing the keyboard. A long list scrolls while the pointer is within 24 px of its top or bottom.

`Ctrl+Shift+PageUp` and `Ctrl+Shift+PageDown` do the same moves one place at a time: from a side tab row they move
that tab, from a project's header (a click on it, or Up from its first row, gives it the keyboard; Enter or Space folds
it) that project, and from a pane the shown tab. They stop at the ends. While the side tabs are on, a program in a pane
no longer gets these two keys; with tabs in the title bar they go to the program, and the title bar's tabs keep their
own drag. The palette has "Move tab up", "Move tab down", "Move project up" and "Move project down".

Nothing moves while Filter tabs holds text, nor for the tabs a folded project still shows because they need you. With
grouping off (`tab_groups` none) a tab can go anywhere in the one list.

The order is the session server's tab order: every window shows it, agents see it, and Ctrl+1 to 9 count from the top
of the list as it is now (Ctrl+Tab goes by recent use, so moving changes nothing there). It survives closing the window
and reattaching, and a server restart while Restore layout is on. A new tab joins the end of its project, and a new
project the end of the list, above Other.

## Hiding the editor

`Ctrl+Shift+W` with an editor pane focused, the x at the right end of the editor's tab bar (tooltip "Hide editor") and
**Hide editor** in the command palette hide the editor pane at once and ask nothing, also with unsaved files. The
terminal beside it takes the room and the keyboard. Nothing is lost: the pane keeps its tabs, their order, the active
tab, every unsaved edit, the cursors and the scroll. It comes back as it was when any file opens beside that
terminal (the Files tree, Open file, a `path:line` in the terminal, a changed file in the Changes tool), from **Show
editor** in the palette, and from a **Show editor** button in the title bar that is drawn only while a hidden editor
waits in the shown tab. `Ctrl+W` still closes one tab, and closing the last tab closes the pane for good. The close
guard below still counts a hidden editor's unsaved files; its `Show` brings the editor back with its question.

## Closing

Closing a pane, a tab or the window never loses unsaved work, and asks first when something running would end.

**Unsaved editor files** (a hidden editor's too) stop a close of the last terminal or of the window, by every route: `Ctrl+Shift+W`, the
pane's menu, the palette, the x on a tab in the title bar or the side tabs, `exit` or `Ctrl+D`, or the window
manager's own close. The window stays, a notice under the title bar names the files (`Show` brings the editor's own
question), and each file's Save / Don't save / Cancel answers it, one at a time; nothing discards them all. When
the last is answered the close goes on; Cancel stops it. After `exit` the shell has ended already: the window stays
on the editor, and Cancel opens a new shell beside it in the same folder. Closing any other terminal keeps its
editors, which move beside another pane. "Ask before closing" does not turn this off.

**Running things** are asked about next. A close asks when it would end a command running in the foreground (a
program over SSH included), a background or stopped job of the shell, an agent (working, asking or waiting at its
prompt, on its own screen or in Blocks), or lose text not sent yet: a compose draft, or text typed into an agent's
prompt box. A draft's row shows its line count and first line. The text in a box open over a shell's prompt is the
input's own and is not asked about. A close goes ahead at once for an idle shell, a finished or exited program and the programs on the "Close without asking" list (`less`,
`man`, `more`, `top`, `htop` and `btop` by default). At the moment of the close the window asks the session server
what runs in the pane, by each process's kernel name (`/proc/<pid>/comm`, the file it was started from, so neither
`argv[0]` nor a title a program set decides); a pane's prompt marks are not trusted. When the server does not
answer, the question says so and nothing closes.

The question names what would end, each with its state and how long it ran, lies over only the pane (or, for a
tab's x, the tab) it covers, and takes the keyboard and the mouse: nothing reaches a program while it shows. The
keyboard starts on Keep it, so Enter and Escape keep. A second, separate press of `Ctrl+Shift+W` closes; a held key
that repeats does nothing. If a command ends while the question shows, its row says so and nothing closes by
itself. `Ctrl+Shift+Escape` (stop agents) works over it. A shell that ends by itself (`exit`, `Ctrl+D`) and an
agent's own request over the socket are not asked about. Closing the window keeps every pane running in the session
server, so it asks about no commands. It does ask about what only the window holds and would lose with it: compose
drafts and text in an agent's prompt box, in every tab.

Settings > Terminal: "Ask before closing" (`ask_before_closing`, on by default; off closes panes at once, as before)
and "Close without asking" (`close_without_asking`, the list above), each with Reset to default.

## Windows

Each window shows only its own tabs, as GNOME Terminal and Ptyxis do. `Ctrl+1` to `9`, `Ctrl+Tab`, the side tabs and
the tab count work on them, and folding a project in one window leaves it open in another. The session server keeps
one list of every tab in order, so `boltty-cli ls`, agents and every older client still see them all. Settings >
Sessions, "Windows show", picks Every tab to have every window show all of them, as before 2.5.

**New window** (`Ctrl+Shift+N`, or the app menu) opens a window of its own on the same session server, with a new tab.
In a [remote window](#a-window-for-another-machine) it opens on the same host and server instance.

**Moving a tab.** A tab's menu (a right click on it in the title bar or the side tabs) and the command palette offer
**Move tab to new window** and **Move tab to window** (one row per other open window, the most recently used first).
A moved tab keeps its panes, splits, focus, name, output and programs, and takes the new window's size; an editor
open beside it stays in its window. A window left with no tabs closes. **Merge all windows** in the app menu (or
"Merge all windows into this one" in the palette) moves every other open window's tabs here, after this window's
own and in the order the windows were last used; it asks nothing, since nothing ends, and a line under the title bar
says `Merged M windows into this one: N tabs.`

**Dragging a tab to another window** (Wayland and X11): drag a tab's row out of the side tabs, or a tab out of
the title bar, and over another window of the same session server. Over that window's side tabs a line shows where it lands; anywhere else in the window it
joins as the last tab. It keeps everything a moved tab keeps, and a window left with no tabs closes. A window refuses
a tab from another server instance (no line shows) and from a drag that is not Boltty's own. On X11 Esc cancels the
drag over any window, since the window the drag started in holds the keyboard until it ends. On Wayland Esc cancels
it while it is over its own window; over another window it depends on the desktop, since some compositors keep keys
from every window during a drag. A drop the session server refuses (the drag took too long, or the tab or window is
gone) leaves the tab where it was, the window it was dropped on says why, and the window it came from treats it as a
cancel. A cancel changes nothing.

**Dragging a tab out into a new window.** Dropped where there is no Boltty window, on the desktop or over another
program, the tab opens in a new window of its own, as **Move tab to new window** does. A window's only tab stays where it
is. A tab of the title bar has to be about 40 pixels away from the window before it leaves it, so moving a tab along the
strip never tears it off. This works on X11, GNOME, KDE Plasma, Sway and COSMIC, and on Hyprland when the tab is dropped on
the bare desktop: Hyprland reports a drop on another program like Esc, so the tab stays. Where a desktop never tells the
two apart (niri), use the menu.

**Moving a whole project.** With grouping by project on, a project moves to another window with all its tabs at once: drag
its header out of the side tabs and over another window of the same session server, or use **Move project to new window**
and **Move project to window** in the header's right-click menu, in the palette (for the shown tab's project) and, with
tabs on top, in a tab's menu. Over the other window's side tabs a line shows where the project lands, between two
projects; anywhere else in the window it joins as the last one. When that window has tabs of the same project already,
an edge around them shows instead, and the moved tabs join them. "Other" is no project and stays. Dropped where there is
no Boltty window, the project opens in a new window of its own, on the desktops where a tab does; a window's only project
stays where it is.

Everything of the project goes along: its tabs as a moved tab keeps them, the files open in editors beside its panes with
their cursors, scroll and unsaved edits, a hidden editor still hidden, and text typed in an input or a compose box but not
sent. In the other window one undo takes a file's unsaved edits back to what is on disk. The other window comes to the
front with the project's last used tab. A single moved tab still leaves the editor beside it in its window.

A project moves whole or not at all. When one of its files can no longer be opened, or the other window does not take the
project within 10 seconds, it stays or comes back with everything in place, and a line under the title bar says `NAME was
not moved: REASON. Everything is still here.` The unsaved text passes through the session server's memory only: it is
never written to disk or a log, and programs in panes cannot read it. Moving a project needs a session server of 2.9.0 or
later; with an older one the entries are not shown.

**Closing a window** asks only about drafts (see [Closing](#closing)), then keeps its tabs in the session server as a
closed window: its shells and agents run on. **Reopen closed window…** (the app menu, with the count of closed
windows, the palette, and Settings > Servers) lists them newest first, each with its title, its tabs and when it
closed. Up and Down choose, Enter reopens (a new window opens with those tabs, saying `Reopened the window "TITLE": N
tabs. Their shells ran on while it was closed.`), and Escape closes the list. **End its shells…** on a row asks first
(`End N shells in the closed window "TITLE"?`, starting on Keep it, so Enter and Escape keep) and then closes those
tabs as closing them by hand does. A closed window whose tabs all ended goes away by itself.

**At start.** Starting Boltty with no window open brings back the windows that closed within 5 seconds of each other
at the end of the last session (or at logout or reboot), each in a window of its own; windows closed one by one
earlier stay in Reopen closed window…. Windows still open when the session server stopped (a server stopped before
its windows, as at logout) count as closed at that moment and come back the same way. With "Reopen windows at start"
off, only the window closed last comes back (of windows open when the server stopped, the one used last). A
window ended by a signal (SIGTERM, as at logout, SIGHUP, or Ctrl+C in the terminal that started it) closes as closing
it does, so the next window takes its tabs back at once. A window that crashed counts as closed 10 seconds after it
went away.

The project switcher (`Ctrl+Alt+P`) lists this window's projects, then "In other windows" with each one's window; Enter
on one of those moves its tabs here, and its row says how many ("Moves 3 tabs here"). On a session server older than
2.5 the move, merge and reopen entries are greyed: `The session server is older (VERSION); restart it to update.`

### A window for a server instance

`boltty --instance NAME` opens a window for [server instance](sessions.md#more-than-one-server) NAME, starting it when
it does not run, and Open window on a card of Settings > Servers does the same. A window for any instance but `main` is
titled `NAME · Boltty` and shows a chip in the title bar, where a remote window shows its host: `NAME · Light` on a
Light server, `NAME` on a Full one. A remote window for an instance shows `HOST · NAME`.

### A window on a Light server

A Light server has no AI help and no agent API, so its window shows Ask and Agent in the input's switch, the help panel
button, Agent access, the tools panel's Agents tab, the agent picker and the agents' rows of the palette greyed, each
with the reason `Off on the Light server NAME`, which also shows beside the input. A greyed control takes no click
and no key, and its key says the reason in the status line. New tabs, splits, copy mode, Files, Changes, the editor,
history, command blocks and attach stay. The first-start card about AI features does not show. Settings > Agents says
`Off on the Light server NAME. Settings > Servers changes its profile.` and greys its rows; Settings > AI help says
`Off on the Light server NAME. Changes here apply to Full servers.` and stays editable. A switch of the server's
profile shows in the window within a second.

### A window inside a pane

A window started from inside a Boltty pane (a program below a session server, or left behind by one) would be no
server's owner, so it does not open. It prints one line and exits with status 1:

```text
boltty: cannot open a window inside a Boltty pane (session server at SOCKET). Open Boltty from your desktop's app menu, or from a terminal outside Boltty.
```

## The session server

The session server holds every shell and agent; windows are its clients, so closing a window keeps them running. A
server keeps running the program it was started from, also after an upgrade, until you update it (which keeps its
shells, see `update-server` below; `server restart` does the same) or reset it (which ends them). For a first tour of sessions and of servers on
other machines, see [Sessions and remote machines](sessions.md).

A window starts a server when nothing is listening: the user unit if it is enabled and the socket is the default one,
else `boltty-server --server --socket PATH` in a session of its own. The default socket is
`$XDG_RUNTIME_DIR/boltty/server.sock`, or `/run/user/<uid>/boltty/server.sock` when `XDG_RUNTIME_DIR` is unset.

From a terminal:

```text
boltty-cli server status [--socket PATH]    version, pid and pane count; exit 3 when no server runs
boltty-cli server stop [--socket PATH]      stops it (every pane ends at once) and waits until it is gone, at most 5 s
boltty-cli server restart [--socket PATH]   the installed build takes over in the same process; shells keep running
boltty-cli server reset [--socket PATH]     stops it and starts a new one from the installed boltty-server
boltty-cli update-server [--end-shells] [--drop-runs] [--socket PATH]
                                            moves it to the installed build and keeps its shells
```

`stop` ends every pane at once and waits until the server is gone, at most 5 seconds. It prints `Session server
stopped.`, or `No session server is running.` and succeeds when none runs. A server that runs as the user unit is
stopped with `systemctl --user stop` and reset with `systemctl --user restart`; any other server is stopped and a new
one started. `reset` opens no tab and prints `Session server reset (version ...). Its shells were ended.` `restart`
is the handover of `update-server`: it prints `Session server restarted (version ...). N shells kept running.`, keeps
a unit's process, and when it is refused changes nothing and names `server reset`. `status` prints `Session
server version ..., pid ..., N panes.`, or `No session server is running.` and exits 3.

Stop session server (in the palette and the app menu, the Boltty icon in the title bar) and Reset session server… (in
the palette) ask first while a server is connected: `Stop the session server?` or `Reset the session server?`, then a line for each shell
that ends (`bash · at its prompt`, `cargo · running for 2 min 5 s`), and `This ends 1 shell
or agent.` or `This ends N shells and agents.` They are all the shells the server holds, also those of other windows and
closed ones. **Keep it** holds the keyboard, so Enter and Escape keep. **Stop
server** or **Reset server** goes ahead. Stop leaves the window without a server (its editor tabs stay); reset
moves it onto the new server with one new tab. If the server stops while a window is open, the window says `The session
server stopped, and its shells and agents have ended. Restart session server in the command palette starts a new one.`
and looks for the next server at the same socket every half a second, without starting one until you ask. When a new
server starts at that socket (`server restart`, or a new window), open windows connect to it by themselves, open one
new tab there unless another window already did, and say so in a notice. The old server's panes are gone.

After you close the last pane yourself, the server exits about a fifth of a second later. Closing the window does not
count, and a window that loses its connection does not end the server either.

Every `boltty-cli` command, and `boltty-server` and `boltty`, prints its usage on standard output and exits 0 for
`--help` or `-h`, also for `server stop --help` and the other words after a command.

`update-server` moves a running server to the build installed now without ending anything: the server replaces
itself in its own process, so its pid, its shells and the programs in them, their screens and history, the panes'
permissions and the recent events all stay. Windows reconnect by themselves. It prints `The session server runs
VERSION. N shells kept running.` The new build first checks that it can read the old one's state; if it cannot, the
update is refused, nothing changes, and the reason is printed. An update is refused while a coding agent runs in
Blocks view (its connection cannot be carried): update between its turns. Commands started by `boltty-cli run` go on,
and the ones that wait start on the new build. An update forgets what was granted to
commands run in panes: rights over a session end and an open question is dropped. A session started by a pane
command still says which pane started it (an update from 2.1 forgets that, as 2.1 did). A server from before 2.1
cannot keep its
shells; `--end-shells` then restarts it. With `keep_shells_on_upgrade` off, the command says how many shells would end
and changes nothing unless `--end-shells` is given; with `--end-shells` the panes come back as after any restart (see
[restore after a restart](#restore-after-a-restart)). A crash or a reboot still ends every shell, and so do `server
reset` and `systemctl --user restart` of the unit; `systemctl --user reload` runs the handover instead.

`boltty-cli connect HOST [SESSION]` reaches the session server on another machine over the system's `ssh`. With a
display it opens a window for that host (it starts `boltty --connect HOST`), showing SESSION first when one is named;
without one it prints the server's version, pid and pane count, or, with SESSION, attaches that session in this
terminal (see [Attaching from another terminal](#attaching-from-another-terminal)). The far side runs `boltty-server --stdio --lanes` from `~/.local/bin` or PATH, which starts a server
there if none runs; one ssh connection carries every connection to it, so sshd's session limit is never reached, and
a large reply never holds up typing. The host is checked before ssh runs (no leading `-`, no spaces or control
characters); your ssh config decides user, port, keys and jumps, and Boltty never answers a host-key question or
edits known_hosts. ssh's shared connections live in `$XDG_RUNTIME_DIR/boltty/ssh`, which must be private to you
(mode 0700); a second window for the same host reuses the connection for 60 s after the last one closed.

### A window for another machine

"Connect to host…", in the command palette and the app menu (no default shortcut), lists your recent hosts and then
the `Host` names of `~/.ssh/config` (patterns with `*` or `?` left out); what you type filters the list and can be
connected to as it is. Enter opens a new window for the host; the window you are in stays as it is. A name that
starts with `-` or holds a space or a control character is refused, and the field says why.

While ssh signs in, the new window says "Connecting to HOST", and Cancel ends ssh and the window. When ssh asks
something (a password, a key's passphrase, a new host key), the question opens in a dialog under "ssh to HOST asks:",
with ssh's own text as plain text. What you type is hidden until you press Show, goes to ssh and nowhere else, and is
never stored or logged; only the ssh Boltty started can ask. A new host key starts on Cancel, and Enter and Escape
cancel: only Connect answers yes. A changed host key is ssh's refusal, with no way to accept it. A refused sign-in is
tried once and then shown, with Try again; a host without boltty-server says so and shows how to install it there.

A host's server that is older than this window works with what it has, and a banner names what is missing and the
version that has it. One too new to talk to says so and asks you to update Boltty on this computer; your shells on
the host keep running.

A connected window shows the host in the title bar, above the side tabs and at both ends of the status bar. Its tabs,
shells, history (what Ctrl+R lists and deletes too) and agents are the host's; the window, fonts, themes, settings and
clipboard are this computer's.
What would read this computer's disk is off, with its reason: Files and Changes in the tools panel, the editor,
opening `path:line`, worktrees, and Ask and the help panel. Tab in the command input completes nothing there and says
so: completing would run a shell on this computer, chosen by the host.

When the link is lost the window says so at once; the panes stay readable, dimmed, and what you type then is not sent
or kept. It tries again by itself, without ever asking, after 1, 2, 4 and 8 s and then every 30 s; when ssh needs an
answer to sign in again, the banner says so and Reconnect (which may ask) brings it back. Back on the same server
everything is as it was; a server that was restarted meanwhile means the old shells ended, and the banner says so.

Closing a remote window, or Disconnect from HOST, leaves everything on the host running, with no question. Stop
server on HOST… ends the host's shells, so it asks first, with Keep running holding the keyboard.

A server that runs as the systemd user unit (below) adds a line to `status`: `Run by boltty-server.service.`

Without `--socket` the commands take the server of the pane they run in (`BOLTTY_SOCKET`), else the default one.
Only the server's owner may stop it: a program inside one of its own panes is not the owner, so `server stop` and
`server restart` or `reset` from a Boltty pane are refused; run them from another terminal, or use the palette. An older server
without the stop operation is sent SIGTERM, which stops it the same way.

### Running the server as a systemd unit

The `boltty-server` package installs the user unit `boltty-server.service`, switched off. Switch it on with
`systemctl --user enable --now boltty-server`: the server then starts at login and a package upgrade never restarts
it. While the unit is enabled and a window, or `boltty-cli server restart`, finds no server on the default socket, it
starts the unit instead of a server of its own (given `--config` or `--post-ai` it starts its own, since the unit
takes neither). Stopping and resetting a server that runs as the unit go through `systemctl --user stop` and
`restart`, after the same owner check as above; a program in one of its panes still cannot do either. `server
restart` and `systemctl --user reload` keep the unit's process and its shells. The unit stops
only the server: its panes end, and a program that detached from its pane (`setsid`) keeps running. `BOLTTY_UNIT`
names another user unit for these commands (default `boltty-server.service`).

The panes of a server run by the unit get the user manager's environment, not your login shell's: `DISPLAY`,
`WAYLAND_DISPLAY`, `SSH_AUTH_SOCK` and `PATH` reach them only as far as your session imports them into the manager
(`systemctl --user import-environment DISPLAY WAYLAND_DISPLAY SSH_AUTH_SOCK`).

## Sessions

A session is a tab with a name: rename a tab (F2 or Ctrl+Shift+R) and it is a session. Names are unique on a server,
and a command finds a session by its exact name, never by the start of one. What a name may be is the Sessions page's
**Session names** ([config](config.md): `session_names`).

Each window keeps its own current tab: switching tabs in one window leaves the others where they are. When two windows
show the same pane, the pane has one size, by default the size of the window that typed in it last; the other window
draws it at that size, with a line over the pane's foot that says whose size it is and offers **Detach other clients**.
Typing in that window takes the size back. **Size with several clients** can make it the smallest or the largest
instead.

A side tab counts the other windows that show it. Its menu has **Copy attach command** (puts `boltty-cli attach NAME`
on the clipboard) and **Detach other clients**: the other windows cover that session with "Detached" and a **Show
here** button, and no longer count for its size. The shells keep running.

From a terminal, as the session server's owner (exit status 0 done, 1 refused or not found, 2 bad use; `--` ends the
options, so a name may start with `-`):

```text
boltty-cli attach [NAME] [-d]                       show a session in this terminal (no name: the picker; -d detaches the others)
boltty-cli new [-d] [-s NAME] [--title TITLE] [-c DIR] [-- COMMAND...]   a new session; prints its id, then attaches
boltty-cli has NAME                                 exit 0 when the session exists (never starts a server)
boltty-cli ls [--json]                              the sessions (never starts a server)
boltty-cli value NAME KEY [VALUE]                   print or set a value kept on a session
boltty-cli rename OLD NEW                           rename a session
boltty-cli kill NAME                                end every pane of a session
boltty-cli detach NAME                              detach every window showing it
boltty-cli send NAME [--text TEXT] [--keys KEY...]  type into its focused pane
boltty-cli capture NAME [--history N] [--json]      its screen as the window shows it, after N lines of history
boltty-cli wait NAME (--exit | --input) [--timeout S]   until its command ends (prints the exit code) or waits for input
```

`new` attaches only from a terminal and without `-d`; from a script it prints the id and ends.

### Extended keys

A program in a pane can ask for keys it can tell apart: Kitty's keyboard protocol (`CSI > flags u`) or xterm's
modifyOtherKeys (`CSI > 4 ; level m`). Then Shift+Enter, Ctrl+Enter and Alt+Enter differ from Enter, Ctrl+I from Tab,
Ctrl+M from Enter, and Esc is a key of its own; coding agents use this for a new line in their prompt. Of Kitty's
flags Boltty keeps 1 (disambiguate) and 8 (every key as an escape code), and answers `CSI ? u` with the flags it
keeps; when both are asked, Kitty's protocol wins. The window's own shortcuts (Ctrl+Tab, Ctrl+Shift+T and the others in [shortcuts](shortcuts.md)) stay
the window's whatever a program asks. A program that asks for nothing gets the same bytes as without the
setting. **Extended keys** (`extended_keys`, on by default) decides it for new terminals; an open terminal keeps what
it started with, also across a session server update. In a terminal attached with `boltty-cli attach`, the
client asks that terminal for the same keys while it shows such a pane, and takes the request back for its own screens
(the picker, the keys, copy mode), for a pane that asked for nothing and when it leaves. A terminal without either
protocol goes on sending plain keys.

### Attaching from another terminal

`boltty-cli attach NAME` shows a session in the terminal it runs in, outside Boltty or in an SSH login on this
computer, as tmux's attach does. It draws one pane at a time with a status line (the session, `PREFIX`, and the
computer's name; at the top, or at the bottom with **Status line**); splits stay in the window. A terminal smaller than
the pane shows its top left part and the status line says so. An image shows as one line. The attached terminal counts
as a client for the pane's size, like a window.

`boltty-cli connect HOST SESSION`, run where there is no display, attaches SESSION on HOST in this terminal the same
way, over one ssh connection (see `connect` above). ssh signs in first, asking its questions as usual, and only then
does the client take over the terminal. The status line shows HOST, the keys and the prefix come from this computer's
settings, and whether copies pass to your terminal is HOST's **Pass copies to the outer terminal**. If the connection
drops, the client puts your terminal back and ends with `[lost the connection to HOST]`; the shells on HOST keep running
and `connect` attaches again. A server on HOST older than 2.1.0 is refused before anything is drawn.

Keys go to the pane, except the prefix (**Prefix in an attached terminal**, `attach_prefix`, Ctrl+Space by default).
After the prefix: the prefix again sends it to the program, `d` detaches, `s` opens the picker of sessions and their
panes, `[` opens [copy mode](#copy-mode), `o` and the arrows go to the session's other panes and `?` shows these keys
(the last three only with **Keys after the prefix** set to tmux's). Any other key does nothing. With the prefix set to none, only the detach key
(`attach_detach_key`, Ctrl+\ by default) is Boltty's. A chord is Ctrl with a letter, Space or `\`; Ctrl+I and Ctrl+M are
refused, since a terminal sends them as Tab and Enter. Nothing typed reaches a pane while the picker is open. With
**Attaching to splits shows** set to Picker first, a session with splits opens on its picker.

Only Boltty's own drawing reaches your terminal: what a program prints is drawn from the screen as the window sees it
(masked), never copied through, and control characters and bidirectional overrides show as `�`. A program's copy
(OSC 52) reaches your terminal's clipboard only with **Pass copies to the outer terminal** on, and a request to read
your clipboard never does. Turning that on in the settings file waits for a yes in the window, as a looser **Commands
typed in a pane** does. Your own copy in copy mode is different: it always reaches your terminal's clipboard, as one
OSC 52 write Boltty makes, whatever **Pass copies to the outer terminal** says, since you made it, not a program.

### Copy mode

Copy mode moves a cursor over a pane's history and screen with the keyboard, to select text and copy it. In the window
Ctrl+Shift+X (or the palette's Copy mode) opens it on the focused pane: a `COPY` tag shows at the pane's top right, and
a line under it shows the mode, the keys or a message, and where the cursor is; `y` copies to the clipboard as
Ctrl+Shift+C does. **Keyboard copy mode** (`window_copy_mode`) off leaves Ctrl+Shift+X to the program. In an attached
terminal it opens with the prefix, then `[`; the status line shows `COPY`, the mode (Moving, Selecting, Selecting
lines, Selecting a block) and `line N of T`, and how many lines arrived since it opened. `q` or Esc leaves. While it
shows, nothing you type reaches the program, and new output does not move the view or the cursor.

The keys are vi's by default, or emacs's with `copy_keys = "emacs"`:

| What | vi | emacs |
| --- | --- | --- |
| Move | `h j k l`, arrows | Ctrl+B, Ctrl+N, Ctrl+P, Ctrl+F, arrows |
| Words | `w` `e` `b` | Alt+F, Alt+B |
| Line start, first non-blank, end | `0` `^` `$` | Ctrl+A, Ctrl+E |
| Top and bottom of the history | `g` `G` | Alt+<, Alt+> |
| Half page, page | Ctrl+U, Ctrl+D; Ctrl+B, Ctrl+F, Page Up, Page Down | Alt+V, Ctrl+V, Page Up, Page Down |
| Top, middle, bottom of the view | `H` `M` `L` | Alt+R (middle) |
| Search forward, backward, again, reversed | `/` `?` `n` `N` | Ctrl+S, Ctrl+R, `n`, `N` |
| Select characters, lines, a rectangle | `v` `V` Ctrl+V | Ctrl+Space, none, `R` |
| Copy and leave | `y` | Alt+W |
| Leave | `q`, Esc | `q`, Esc, Ctrl+G |

A vi selection includes the cell under the cursor; an emacs selection ends before it. Search is plain text, case kept,
and wraps round; `Not found: TEXT` says when there is no match. The copy joins lines a program's output wrapped,
drops blanks at the end of each line, and goes to your terminal's clipboard (above). In copy mode the table comes
first, so Ctrl+Space selects in emacs keys even when it is the prefix; a key the table does not take can still be the
prefix, so the prefix and `d` detach from copy mode in vi keys.

Every way out puts your terminal back as it was, with one last line: `[detached from NAME]`,
`[detached from NAME: another client attached with -d]`, `[session NAME ended]`, `[lost the session server]`, or the
signal that ended it. An update of the server is no way out: the client comes back to the same pane by itself within 5
seconds, and what you typed meanwhile is sent then. Inside a Boltty pane, `attach NAME` does not nest: it switches that pane's window to the session,
as `boltty-cli switch NAME` does there.

Key names for `send --keys`: Enter, Tab, Escape, Backspace, Space, Up, Down, Left, Right, Home, End, PageUp, PageDown,
Insert, Delete, BTab (Shift+Tab), F1 to F12, C-a to C-z, C-Space, C-\, C-] and M- with one character (Alt). `new`
with no server starts `boltty-server`, never a window. The command checks the socket's folder and the server's user
before it reads the owner token.

Inside a Boltty pane the same commands are not the owner's: `ls`, `has`, `new -s NAME` (which also switches this
window to it, unless `-d`), `switch NAME`, `rename OLD NEW` (this pane's session only) and `detach` (this window) work
without asking; `boltty-cli access` asks the window, on the pane, for rights over this pane's session, and with them
`send`, `capture` and `close` take the id of another pane of the session. A pane may not kill a session or type into
itself. **Commands typed in a pane** (`pane_commands`) sets how much of this is allowed.

A question from a pane's command is Boltty's own card under the pane's grid, naming the program and its process as the
session server sees them, with **Don't allow** first and **Allow** (or **Allow once** for one action), and how many of its 60 seconds are left. Your keys keep going to the pane;
Ctrl+Shift+F6 gives the card the keyboard (on **Don't allow**; Tab moves, Enter presses, Esc gives it back and leaves the
question open). Only the window answers, and no answer in 60 s is no. A session started by a pane's command says so
above its panes and on its side tab, and a side tab counts the other windows that show it. A pane holding rights over its
session shows "Controls this session" with **Take back** until the rights end. When the settings file asks to let
commands in panes do more, a line under the title bar asks first: **Keep** writes the old value back into the file,
**Allow** applies the new one. This guards against what comes from a pane through Boltty; it is not a sandbox against a
program that can drive your desktop.

The session server saves its tabs, names and folders when **Restore layout** is on, so after a restart they come back
with new shells, also when no window was open. See [restore after a restart](#restore-after-a-restart).

## Restore after a restart

Programs cannot outlive a reboot, a crash or a server that was stopped, so the session server keeps what it can bring
back and restores it when it starts again with nothing open. A restart that hands the running shells to a new server
restores nothing, because nothing was lost: every program is still running.

What comes back, with **Restore layout** on (Settings > Sessions, group **After a restart**):

- Every tab and split, with its name, each pane in its folder with a new shell.
- The windows' groups of tabs: a window that was open comes back open, waiting 10 seconds for a window to show it (and
  closed after that), and one that was closed comes back closed. Programs on **Programs to start again** in a closed
  window start only when it is reopened.
- Each pane's last output, up to **Saved lines per pane** (2,000 by default, at most 1 MiB a pane), shown dimmed above
  a line such as `── Restored after restart · saved today 14:32 ──` ("yesterday", or the date for older saves). It is
  text in the pane, so every client that shows the pane shows it. Nothing is saved from a full-screen
  program's screen.
- A program on **Programs to start again**, in a pane whose running command was exactly that entry: the entry is typed
  at the new shell's first prompt, in the pane's folder. A command that is not on the list never runs again.
  **Start this again after a restart** in the pane's menu puts the running command on the list, or takes it off. It
  counts for every pane that runs exactly that command. The row is greyed, with the reason under it, at the prompt, for
  an agent, for a command of several lines, with a control character, a known secret or more than 256 bytes, when Boltty
  cannot tell how the command was typed, and when the list holds 32 programs.
- A coding agent whose Settings row has a **Resume command** (for example `claude --continue`): the command is typed in
  the pane that ran it, whether you started the agent from Boltty or typed its command into a shell. Without one the
  pane comes back as a shell and says so. Boltty never guesses a resume command. An agent you had quit stays quit. An
  agent shown in Blocks comes back as a shell showing the conversation's text; start it again yourself.
  - The line you typed says which agent it was: its first word is the first word of the agent's command. A script or
    alias that starts an agent is a program of its own, and the pane says `Not started here: NAME is not in Settings >
    Agents.` Add it there with a resume command of its own. An agent started as part of a longer command (`cd x &&
    claude`, a loop, `env`, `sudo`, `bash run.sh`) is not started, and the pane says `Not started here: Claude Code was
    started as part of a longer command.` One that runs over ssh or inside tmux is not found, and the pane says nothing.
  - **Bring back coding agents** in Settings > Sessions (`restore_agents`) narrows this: Only those started from Boltty,
    or Off. With AI features off none comes back.
  - A second command, **Resume this pane's conversation** (`resume_conversation_command` in the agent's entry, for example `claude --resume
    {conversation}`), brings back the conversation that very pane had open, so several agents in one folder each get
    their own. The new shell holds the conversation's id in `BOLTTY_CONVERSATION`, and the typed line has
    `"$BOLTTY_CONVERSATION"` in the place of `{conversation}`; that works in bash, zsh and fish, and in another shell
    nothing is typed.
  - Boltty learns the conversation from the agent. An agent that speaks the Program Resume Protocol (OSC 7577), as Pi
    does, reports it by itself: see [Resume reports](#resume-reports). Otherwise Boltty reads the small file the agent
    keeps for each of its processes. It knows where Claude Code keeps it; `conversation_file` and `conversation_field`
    name it for another agent. Boltty reads the id from that file every few seconds and never writes to it. An id is at most 128 letters, digits, `.`, `_` and `-`; anything else
    counts as unknown.
  - When the conversation is not known, the Resume command is typed and the pane says that it opens the folder's latest
    conversation. Only the pane of that folder you used last gets it, and a conversation that was open in two panes comes
    back in the one used last. The others say why.
  - A pane that ran an agent follows these rules also when its line is on **Programs to start again**.

### Resume reports

Each pane's first program gets a random token in `OSC7577_TOKEN`, and with it a program can say how to start it again:
the Program Resume Protocol, OSC 7577, revision 0.6. Boltty uses it for one thing, to learn which conversation a pane's
coding agent has open:

- The reported command must be the agent's `resume_conversation_command` word for word, with the conversation in the
  place of `{conversation}`. Boltty takes only that one argument and types your own command. An agent started with other
  options is not resumed, and the pane says `Not started here: NAME was started with other options than its resume
  command.`
- After a clear (you closed the conversation in the agent) nothing is resumed, not even through the Resume command.
- The agent starts in the folder it reported, else in the one its process was in when it reported. When a folder it named
  is gone, nothing starts and the pane says so.
- A report signed with another token, more than 60 seconds off or older than the last one is ignored, so text you show
  with `cat` or over ssh cannot make one. So is one for a program that is not the pane's agent.
- The token is masked wherever secrets are, and goes into no file. A pane that was open before an update from 2.6 has no
  token until its shell is a new one. A session server that runs as root gives out no tokens and takes no reports.

An agent without support for this can report from a hook of its own, with the pid of the agent.

Programs and agents start when you first connect after the restart, so nothing runs unseen; **Start programs and
agents** As the server starts makes them start at once instead. A second restart before that loses nothing: they still
start when you connect. A program or agent that a logout or shutdown ended up to 5 seconds before it stopped the server
counts as still running, so one you quit yourself in those last seconds comes back too.

While the system keyring has not answered yet, Boltty cannot tell whether a command line holds a stored secret, so it
keeps none. Agents still come back after another restart then, and so do programs that were brought back; a program you
started meanwhile does not.

When only the session server ended and a program or agent outlived it, no second copy is started, and the pane says so:
`Not started here: cargo is still running from before.`

A pane whose folder is gone opens in your home folder, starts nothing, and says so under the restored line:
`~/work/old is gone: this pane opened in your home folder.` and `Not started here: cargo watch -x check`. A saved
output that could not be read, or is larger than 1 MiB, is left out with a notice naming its pane; its tab still comes
back. A damaged state file gives the notice "The saved tabs could not be read. Boltty started fresh." It is kept, with the
saved output, in a folder `damaged-<unix time>` beside the new files, and so is output that was left out. If the
server stopped during a restore, the next start brings back tabs and output and starts no program: "Tabs and output are
back; no program was started. The server stopped while restoring last time."

The files live in `$XDG_STATE_HOME/boltty/restore/` (or `~/.local/state/boltty/restore/`), one folder per socket,
readable by you alone (the folder 0700, each file 0600). The layout is saved a second after it changes; output every
**Save every** seconds (30 by default) for panes with new output, when the last window or terminal leaves, and when
the server stops. A closed pane's saved output is removed at once, and so is output you clear. Turning Restore layout
off removes every saved file; Saved lines per pane at 0 removes the saved output.

Boltty's state folder (`$XDG_STATE_HOME/boltty`) and the restore folders in it must be yours, real folders, and writable
by nobody else. When one is not, nothing in it is read, saved or removed. The status line says so and gives the command
that fixes it, for example `Tabs and output are not saved for a restart: <path> is writable by its group or other users;
fix it with: chmod go-w <path>`. Boltty looks again every second, so saving goes on once the folder is right, without a
restart. If the session server started while the folder was refused, the saved tabs come back then, in the open window
beside the tabs you opened meanwhile. Until then `boltty-cli update-server` is refused, because the new server would save
over them. A group that only you are in may write to these folders, as a umask of `002` lets it.

The same holds when the files cannot be read or written, for example because the disk is full: the notice gives the
system's reason, the saved files stay as they are, and Boltty tries again every few seconds. The files of the last run are
replaced only once all new ones could be written.

Output is masked before it is written: the secrets Boltty recognises (the same rules as for agents) never reach the
disk. A secret Boltty does not recognise is saved as it was printed, like any other text, so keep Saved lines per pane
at 0 if your output may hold such secrets.

## Compose box

Ctrl+Shift+Enter, "Compose" in the palette or the pane's right-click menu, and the Compose button on an agent's strip
open a box for long text at the bottom of the pane, in the input's place: the terminal gets shorter, so the program
redraws above it and nothing it shows is hidden. It opens eight lines high, grows with its text to half the pane, and
its top edge drags; a pane that cannot keep three terminal rows under it gets a notice instead. The same key closes
the box when it has the keyboard and gives it the keyboard when it is open without it; a click in the terminal gives
the keyboard to the program and leaves the box open. An editor pane has no box.

Keys typed in the box never reach the program: Enter is a new line, Ctrl+Z and Ctrl+Shift+Z undo and redo, Ctrl+A,
Ctrl+C, Ctrl+X and Ctrl+V work on the text, Esc closes the box and keeps the draft. It holds at most 256 KiB, and
control characters other than tab and newline are refused whole with a note. Drafts are kept per pane, in this
window's memory only, never on disk, in history or in a log; a closed box with a draft shows "Compose · draft" on the
agent strip or a "Draft · N lines" chip on the input.

The box edits like a code editor. Long lines wrap at the box's width without adding line breaks, and Shift with the
arrows selects. Ctrl+D adds the next match of the selected word as another caret, Alt+click adds a caret where you
click, and typing then changes every caret's place at once (one Ctrl+Z undoes it). Alt+Up and Alt+Down move the
current line, or every selected line, up or down. Ctrl+F finds in the draft: Enter and Shift+Enter step through the
matches, and a selected word starts the search. Esc first closes the find, then goes back to one caret, then closes
the box.

Ctrl+Enter does what the send button says, for the program the box is over, asked for again at that moment:

| The pane shows | Button | What happens |
|---|---|---|
| An agent's own screen (a program named in the config's agent list, however it was started) | Paste | One bracketed paste into the agent's prompt; Boltty never presses Enter there |
| The shell at its prompt, or a program the input serves (python, psql, a `read`) | Put in input | The text goes into the input; nothing runs. With `compose_send_enter` the button reads Run and runs it as the input would. Over a prompt the box and the input hold one text: the box opens with what was typed and leaves its text in the input |
| An ACP agent (Blocks or its Terminal side) | Send | One prompt to the agent; during a turn it waits and goes when the turn ends |
| Any other running program | Paste | One bracketed paste, then Enter with `compose_send_enter`. Without bracketed paste one line goes as typed keys; more lines, or a tab, are held |

Sending is held, with a note saying why and the draft kept, while the agent's hook question or a permission card is
open for the pane, while an agent has bracketed paste off (typed text could answer one of its menus), at a password
prompt and after the pane's program exited. If the program changes while the box is open (the agent exits, another
program starts), the button and note follow it, and the first Ctrl+Enter after the change only says what changed; the
second sends. After a send the box is empty the next time, and one Ctrl+Z brings the sent text back.

Spelling is checked for text to agents and programs, not over a shell's prompt or a program the input serves. Words
that look like code are skipped: anything in backticks, paths, flags, names with digits, underscores, `::` or inner
dots, and web addresses. F7 lists corrections for the word at or after the caret (arrows and Enter replace it, Esc
closes the list first), a right click on a marked word gives the same list, and Ctrl+Alt+A adds the word to
compose-words.txt beside the config file. Without a readable dictionary the box says so and how to fix it, and
writing and sending work as before. Settings > Editor > Compose has Check spelling (`compose_spell_check`),
Dictionary (`compose_dictionary`), Dictionary folder (`compose_dictionary_dir`) and Enter after sending
(`compose_send_enter`); the Arch package requires `hunspell-en_us`.

## Changes

A folder inside a git repository shows how far its work tree is from the last commit, untracked
files counted and ignored ones not. A side tab shows the lines added and removed ("+11 −8") after its branch, and a
tab whose panes are in different work trees shows each count on its pane's row instead. The command input shows the
file count beside them ("8 files +11 −8"), and the status line shows the count when the pane shows no input. Counts
from 10,000 up are shown in thousands ("12k"). Binary files count as files, without lines. The setting "Change
counts" (`change_counts`) turns these off.

The tools panel's **Changes** tab lists the files of the shown pane's work tree, each with its status and counts. A
click on a count or the input's chip opens it. A file opens in the editor as a review against the last commit: F7
steps through the changed places and Revert puts one back in the buffer. Nothing is written to disk until you save.

Boltty reads the repository's files itself. It never runs `git` or a program the repository has set up (hooks, file
filters, a file system monitor, external diff or text conversion), so a file that a filter would rewrite can show as
changed here and not in `git status`.

## Worktrees

The arrow beside "New tab" (in the title bar and the side tabs) opens a menu: a plain tab, "New worktree tab…",
"Start an agent in a new worktree…" and "Worktrees of <repository>…". The palette has the same entries, and the agent
picker's "New git worktree" switch makes Enter open the dialog with the chosen agent. Outside a repository, or with
no git on the PATH, the worktree entries are disabled with the reason.

The New worktree dialog is filled from the focused pane: Branch (a new branch; an existing one is checked out; one a
worktree already has offers "Open that worktree"), From (the focused tree's branch), Folder (from
`worktree_folder`, editable; a folder that exists is never used), what starts (the shell, or an agent with a task)
and where (a new tab or a split). Names git refuses, and a name or a task that starts with "-", are refused with the
reason. The command is shown before it runs and runs in the new tab's own shell after Create, quoted for that shell:
`git -C <repository> worktree add …`, then `cd` into the folder, then the agent, each only if the one before
succeeded, so git's hooks, filters and errors show in the pane like any command. Nothing is created while the dialog
is open; Enter creates and Escape closes.

The list reads the repository's own records each time it opens, so worktrees made or removed with git show as they
are: each worktree's branch, folder, uncommitted changes and how its commits stand against the main folder's branch,
with "Open tab" and "Remove…". Remove is held for the main folder, a locked worktree, uncommitted or untracked
changes, a folder a tab is open in and a folder another program runs in. Its question names the ignored files the
removal deletes, with their sizes; Keep it has the keyboard, and Enter or Escape keep the folder. "Remove folder"
looks again first (new work keeps the folder; a changed list of ignored files is shown instead) and then runs
`git worktree remove` in a new tab of the main folder. Boltty never deletes a branch, never forces a removal, and
closing a tab never touches its folder. Boltty itself runs no git program for any of this: it reads the repository's
files.

## Command blocks

With `block_style` `quiet` (the default), a command the shell marks with OSC 133 is a quiet block: a meta row above the command, then the output. The meta row shows the folder and the start time, and on the right `exit N` when the command failed and the duration, which says what it is (`took 3 ms`). `cards` keeps a card around each command.

Hovering a quiet block shows a bar: **Copy output**, **Copy command**, **Run again**, **Ask agent**, **Ask about this**, and **⋯**. **Ask agent** and **Ask about this** are left out with AI features off. `Ctrl+Shift+F6` gives the keyboard to the newest block's actions. Cards show **Copy**, **Rerun** and **Ask agent**, and **Ask about this** as well whenever AI features are on.

**Copy output** and **Copy command** put the session server's copy on the clipboard, with secrets masked. **Run again** types the command and Enter into the pane. **Ask agent** hands the block to agents. **Ask about this** opens the help panel with that block attached. **⋯** opens the pane's menu.

When a command finishes while its tab is not shown, that tab needs you (like a bell) until you switch to it: a failed or done row keeps its own mark and counts in its project's needs-you number in the side tabs.

<!-- sources: crates/boltty/src/main.rs (with_window_defaults, usable_text, window usage), crates/boltty/src/tokens.rs (TERMINAL_FONT_*, SETTINGS_POLL_MS, MOTION_FAST_MS), crates/boltty/src/fonts.rs, crates/boltty/src/font_fallback.rs, crates/boltty/src/grid_element.rs (cursor_shape, ligatures), crates/boltty-core/src/lib.rs (CURSOR_BAR, CURSOR_UNDERLINE), crates/boltty-core/src/kitty.rs, crates/boltty-core/src/iterm.rs, crates/boltty-core/src/shell.rs, crates/boltty-core/src/shell/boltty.fish, crates/boltty-vt/src/tty/unix.rs (VTE_VERSION), crates/boltty/src/pane/actions.rs, crates/boltty/src/pane.rs, crates/boltty/src/pane/ask.rs, crates/boltty/src/pane/command.rs, crates/boltty/src/pane/compose.rs, crates/boltty/src/pane/history_scroll.rs, crates/boltty/src/smooth_scroll.rs, crates/boltty/src/motion.rs, crates/boltty-state/src/mouse.rs, crates/boltty-state/src/pane_input.rs, crates/boltty-state/src/terminal_schemes.rs, crates/boltty-core/src/platform/desktop.rs (valid_http_url, xdg-open), crates/boltty/src/main_window/classic_pane.rs, crates/boltty/src/main_window/command_bar.rs, crates/boltty/src/main_window/chip_row.rs, crates/boltty/src/main_window/help_panel.rs, crates/boltty/src/main_window/help_window.rs, crates/boltty/src/main_window/side_tabs.rs, crates/boltty/src/main_window/side_drag.rs, crates/boltty/src/main_window/worktree_tabs.rs, crates/boltty/src/main_window/history_panel.rs, crates/boltty-state/src/history_panel.rs, crates/boltty/src/main_window/close_guard.rs, crates/boltty/src/main_window/close_question.rs, crates/boltty-state/src/config.rs (ask_before_closing, CLOSE_WITHOUT_ASKING, history_ctrl_r, cursor_blink, font_ligatures, restore_layout, smooth_scrolling, animations), crates/boltty-state/src/restore.rs, crates/boltty/src/settings/pages/general.rs, crates/boltty/src/settings/pages/sessions.rs, crates/boltty/src/settings/pages/themes.rs, crates/boltty-state/src/compose_box.rs, crates/boltty-client/src/session.rs (server_build_notice, prepare_window_configured), crates/boltty-client/src/lifecycle.rs (stop, status, STOP_WAIT), crates/boltty-client/src/programs.rs, crates/boltty-cli/src/main.rs, crates/boltty-cli/src/colours.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-server/src/main.rs, packaging/linux/boltty-server.service, packaging/linux/boltty-server.1, crates/boltty/src/main_window/server_control.rs, crates/boltty/src/main_window/app_menu.rs, crates/boltty-api/src/lib.rs (idle exit), crates/boltty-core/src/platform/linux.rs (default_socket, spawn_server_configured), crates/boltty-core/src/engine.rs (idle_exit_ready, finish_history), crates/boltty/src/settings/pages/terminal.rs, crates/boltty/src/settings/pages/appearance.rs, crates/boltty-cli/src/attach.rs, crates/boltty-cli/src/attach/keys.rs, crates/boltty-cli/src/connect.rs, crates/boltty-cli/src/sessions.rs, crates/boltty-cli/src/update_command.rs, crates/boltty/src/main_window/remote_link.rs, crates/boltty/src/main_window/host_picker.rs, crates/boltty/src/main_window/sessions.rs, crates/boltty-state/src/attach.rs -->
