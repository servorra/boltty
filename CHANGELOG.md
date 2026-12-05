# Changelog

## Unreleased (2.0.0)

The new window, built on gpui-ce, becomes usable for daily work.

### Fixed

- The session server exits within a second of being told to stop, however many panes it holds. It stopped its panes
  one after another and waited at least 0.2 s for each, up to 0.7 s when a program such as a tmux client left
  something holding the terminal, so a server with fifty panes took half a minute. It now stops them all at once,
  and closing a tab whose shell has already ended is immediate.
- The new window switches tabs again on a session server started by an older Boltty, which an update leaves running
  until it is restarted: it sent each tab's name even when the tab had none, which a server from before tab names
  refused, so every switch, split and close failed. It also says at start when the session server runs another
  build, and that restarting the server updates it.
- On Omarchy, picking a window or terminal colour while the window follows Omarchy by default no longer stops it
  following: only the picked colour changes. Appearance's "Reset page to defaults" now takes the window colour
  overrides out and leads back to following Omarchy, whatever terminal colours remain. Following is also
  the Follow the system row's default there: "Reset to default" shows only while the window does not follow, and
  leads back to following, with colours and saved themes left in the file.
- A split, close or tab key pressed just after an agent or another window switched tabs acts on the tab now shown.
  The window could stay up to a second behind such a switch: after two changes close together it took itself to be
  behind and waited, so the key split the tab shown before and switched back to it. The window now catches up
  before such a key, follows a switch within a frame or two, and keeps following after a failed read instead of
  falling back to once a second.
- Ctrl+R over fish opens the history panel again while fish keeps its own history search on the key, and hands the
  line to fish when something else is bound there. Since the scripts folder was limited to bash and zsh, fish was
  started without Boltty's script, so it never said what Ctrl+R does and the panel never opened.
- An idle window stays idle in a busy repository. It drew a frame when it learned a pane's work tree and after every
  change-count read that found something new, even when the counts on screen stayed the same; now it draws only
  when what shows changes. The Files tool's rows are read in a step of their own, so a slow repository no longer
  holds back the status line, the chips and the counts, and an ignored folder such as `target/` is listed once as
  ignored, as `git status --ignored` does, instead of having its files walked every two seconds.
- Previewing themes with the arrows no longer shows "Reset to default" above the cards and moves them down; the
  button follows the saved theme only.
- A finished command keeps its last characters: "ls -la" was kept as "ls -l*", so Copy command and Run
  again used the wrong text and the history panel hid the command as if it had held a secret. Secrets in a
  command are still masked.
- Space presses "Keep it" in the close question. The worktree dialog opens with Branch holding the keyboard, Tab
  moves typing to the next field, and Branch has one outline. A press in the tab rename field that ends outside it
  no longer closes the rename.
- The command input's folder, branch and shell chips are no longer squeezed into stubs in a narrow pane. The
  shell chip goes first, then the branch is cut at its end and goes, then the folder is cut from its start, so the
  folder's own name stays.
- Settings > Appearance marks Graphite while the settings file names no theme, as the window shows it (it marked
  Stone), and Reset to default says so.
- Those chips show a control or direction character in a folder or branch name as a replacement mark, like every
  other label, so a name cannot reorder the text around it.
- Counts say "2 need you", not "2 needs you": in the status line, on a folded project's header and in the
  project switcher.
- In the Changes tool a file's name and folder fit their row; the rows ran into each other.
- The tools panel's Files, Changes, Recent and Agents switcher fits the panel; it ran past the right edge.
- The Settings panel's corners are round on all four sides. The section list and the title bar painted square over
  three of them.
- Typing in a window field no longer goes to the shell when something changes elsewhere. A tab another client or an
  agent opened, closed or renamed, or a program that ended in another tab, took the keyboard from the side filter, the
  switcher, the palette, the history panel, the compose box and the other fields, so the rest of the line was typed
  into a terminal, where Enter would run it. A field now keeps the keyboard; only a field of a tab that is no longer
  shown hands it to the shown tab's pane.
- The session server stops within a second again. Since the CPU fix it waited up to 30 seconds for a window's or an
  agent's long wait to run out before exiting, so a window started right after a restart could not connect.
- A connection the session server refuses (another user's, or a process outside its pid namespace) is dropped and
  the server keeps serving; before, it ended the server and every shell it held.
- Boltty works inside a new pid namespace (a container, or `unshare --pid --fork --mount-proc`): a process whose
  session started outside it is no longer refused, a peer the server cannot see is shut out, and a server whose
  /proc belongs to another namespace refuses to start and says how to fix it.
- The session server no longer burns CPU with many panes open. Checking whether a pane's program waits for input
  read every process on the machine, many times a second for every pane; it now looks only at the pane's own
  programs and keeps the answer until something in the pane changes. Panes without an agent no longer poll for one,
  a finished shell is reported when it finishes, tab switches reach the window at once, the status line asks once
  for all panes, an idle pane waits for changes for up to 30 seconds, and masking only covers what changed while a
  private key whose first line scrolled away stays masked. With 40 panes in tmux the server went from about 72% to
  4% of a core when idle, and from about 425% to 245% with eight busy panes.
- Starting a one-word program such as `cat` or `python3` no longer writes Boltty's shell scripts into the runtime
  folder; only bash, zsh and fish get them.
- Closing no longer loses unsaved editor files. Closing the last terminal (by its key, a menu, the palette, a tab's
  x, `exit` or Ctrl+D) or the window itself now stops until each unsaved file is saved or discarded with the
  editor's own question; closing any other terminal keeps its editors. Before, the window closed at once and the
  typed text was gone.
- Enter in Agent or Ask mode no longer sends the text to a program reading a line (a nested shell, python, `read`),
  where a prompt for an agent ran as a command. The text stays in the input with the reason.
- An agent's task is quoted for the shell that reads it. With fish, a task holding a backslash and a quote could
  run a command of its own; now fish gets its own quoting, a shell Boltty cannot quote for is refused, a task
  starting with "-" is refused, control characters are left out, and the command waits for the shell's prompt.
- A program in a pane can no longer get the session owner's rights by detaching from the pane (setsid, a double
  fork, a tmux server started in the pane). The session server now adopts such programs, so they stay its
  descendants and the owner check refuses them, and it cleans them up when they exit. A program started for an
  agent by another service (ssh localhost, systemd-run) is still outside what Boltty can see.
- Boltty starts again after its session server ended without cleaning up. A socket file left behind by a server
  that is gone is replaced, under the server's lock, when it is a socket of ours in a private folder and nobody
  answers on it. Anything else at that path (a file, a link, a socket of another user, a folder anyone can write
  to) is refused with its full path and how to fix it, and never deleted. Before, the window stopped with
  "cannot connect to session server".
- Ctrl+Shift+Enter in the new window no longer sends a plain Enter to the program in the pane, which could send a
  half-typed prompt to an agent. The new window has no compose box yet, so the key does nothing there, and Compose
  is left out of its palette, its Keys page and its Editor settings until it has one.
- Many open panes no longer keep the session server busy. A pane on a tab you are not looking at fetches its screen
  at most every 2 seconds (enough for the tab's unread mark) and at once when you switch to it, and each pane now
  waits for its own changes only, where before output in any pane made every pane ask for its screen again. With
  about 40 panes and a few busy agents the server used three to four cores.
- The help panel no longer shows an answer's ``` fence lines and commands as text above its command cards: each
  fenced block is drawn only as its card, in the place it stood, and a block left unclosed at the end of an answer
  still becomes a card.
- Turning AI features off and quickly on again no longer leaves the window with them off: an agent summary asked for
  before the switch is not taken as the server's word any more.
- Tab moves through the title bar line by line, left to right: before, a taller control such as the search field
  came first and a tab's small Close button came after Settings.
- Copying a selection in an agent's Terminal view no longer crashes on empty lines.
- An unknown key in the config file (a typo, or a setting from another version) is ignored and named in the status
  line with its line, and the rest of the file applies, where before Boltty fell back to every default. Saving from
  Settings keeps the element. A window that opens with two panes no longer loses its start notice.
- The window starts with less memory: of the bundled fonts it loads only Inter, JetBrains Mono, the Nerd Fonts symbols
  and the fonts the config names, and any other one when you choose it in Settings, where before it parsed all 33
  faces at start.
- Lines holding a fallback glyph (a Nerd Font icon in a prompt, fastfetch's logos) no longer draw the rest of the line
  wrong: the terminal font's own letters and digits are drawn exactly as on any other line, where before they were
  centred in their cells and digits came out small and raised. Only the fallback glyphs are fitted, on the terminal
  font's baseline.
- With no `font_family` the terminal uses the bundled JetBrains Mono again, never the system's monospace, which is no
  longer a fallback either.
- Nerd Font icons (fastfetch's, a prompt's) draw instead of boxes: Nerd Fonts' symbols (Symbols Nerd Font Mono,
  v3.5.1) are bundled and tried right after the terminal font, and any other character the font lacks comes from the
  face fontconfig names for it, fitted to its cell. The "not installed" notice shows only for a font you named.
- The editor keeps a file in a rope, so typing, undo and jumping stay well under a millisecond in a 1.5 million line
  file (a key took 29 ms before) and a 100 MB file takes 119 MB of memory instead of 203. The check that a file
  changed on disk compares it exactly with what was last read or saved. Files that are not UTF-8 can open read-only.
- The pointer follows common practice in the new window: an I-beam over text fields, the command input, terminal text
  and editor text; a pointing hand over buttons, switches, segments, sliders, tabs, chips, menu items and rows;
  not-allowed over a disabled control; resize arrows on split dividers, kept for the whole drag; a closed hand while a
  tab is dragged; the arrow over a pane whose program has the mouse (Shift brings the I-beam back).
- The command input lays its text out on the terminal's cells, as the grid does (wide characters in two cells,
  combining marks on the character before), so a space is one cell whatever face the font falls back to.
- A `font_family` that is not installed no longer falls back to a proportional face that breaks the terminal's
  cells: the window uses the bundled JetBrains Mono and the status line says so and how to fix it.
- A title-bar tab dragged by a pixel or two no longer swaps places with its neighbour: the drop slot leaves the
  dragged tab out. Tabs keep room for the needs-you dot, so they no longer change width when it comes and goes.
- Tab's completion list shows the shell's candidates in name order, as readline lists them, not in the order the
  folder holds the files.
- A Kitty image no longer has text printed over it: the cursor moves past the image as Kitty's does (unless
  C=1), and an image stays with its line when the text scrolls instead of staying on its screen row.
- A side tab shows "needs you" when its program rings the bell, until a key answers it, and no longer while a
  full-screen program (vim, less, htop) merely sits idle; a program on the normal screen that waits for input
  still shows it.
- Resizing a window, zooming, splitting or hiding a panel no longer leaves broken copies of the prompt behind. fish
  is told the terminal reflows its own lines (fish_handle_reflow=0, unless you set it), and at a bash prompt Boltty
  clears the prompt line before reflowing so readline draws one clean prompt.
- A key that edits the shell's line (Ctrl+U, an arrow) no longer makes the command input step aside; only a line
  break counts as running a command.
- A prompt after output with no final newline keeps its place when the pane changes width, and its command is
  still recorded.
- A command that wraps in a narrow pane is no longer split by its block header.
- Classic input gives every block header a row of its own, so long commands are no longer drawn under it.
- A block header's folder is cut at the pane's edge instead of running into the next pane.
- Widening a pane at a bash prompt that wraps over two rows no longer draws the new prompt over the output above
  it: Boltty keeps the cursor on its row of the emptied prompt, where readline expects it.
- The folder, branch and shell chips under a pane shrink with an ellipsis instead of pushing the agent controls out
  of the pane.
- Post-AI mode applies as soon as it is switched in Settings: the agent controls go and the server's policy
  changes, without a restart.
- Moving the keyboard to a Settings control at the bottom of the page scrolls its whole row into view, so its focus
  ring is no longer hidden under the footer. In a row taller than the page (Terminal's colour schemes) only the
  focused control is scrolled into view, so Tab through the schemes no longer jumps to the list's end every other
  step.
- Every Settings row takes effect at once: status line, opacity, interface and terminal font, size, line height,
  cell width, cursor blink, command input and new agent pane access.
- The selected option of a segmented control shows clearly: it is raised off the switcher, lighter than it, with its
  text at full strength and the other options' text muted.
- A failed start of the session server says why, instead of "server startup timed out".
- A configuration or runtime folder Boltty will not use is named in the error, with the command that fixes it
  (`chmod go-w PATH` for a folder others can write to; whose it is for a folder of another user; a symbolic link must
  be a real folder).
- The session server removes the shell-integration folders (`shell-<version>-<uid>` under the runtime folder) of
  older Boltty versions once nothing uses them, instead of keeping one for every version that ever ran.
- The Arch package built from a release (`packaging/arch`) ships the new window, as the `-git` package does: it builds
  and installs `boltty-gpui` beside `boltty`, and the application launcher opens it.

### Added

- Boltty's logo in the terminal: `boltty-gui +logo` draws the app icon's bolt and cursor with block characters, 40 or
  20 columns wide, in the theme's own yellows, with a 2.6 second charge that ends on the still picture. It plays once
  above the first prompt in the first tab the first time Boltty runs; Settings > General has "Logo at first start" to
  turn that off. A key ends it at once and reaches the shell, and `NO_COLOR` or a pipe gets the plain characters.
- The About dialog shows "© 2026 Servorra LLC" on its own line under the credit, and the app-store metadata
  names Servorra LLC as Boltty's developer.
- More of the config file can be changed in Settings: Agents has **Add agent** and a **Remove** button on each tool
  (and shows all 32 tools the file may hold, not 16), Terminal has the **Background**, **Foreground**, **Cursor** and
  **Selection** colours, the sixteen ANSI colours and the **Line editor programs** field, and Appearance has a
  switch for each tool the tools panel offers, which now follows the file without a restart.
- A git worktree per tab: the arrow beside "New tab" opens "New worktree tab…", which fills in a branch and a folder
  beside the repository, shows the `git worktree add` command and runs it in the new tab's own shell, optionally
  starting an agent there. A repository's worktrees group under one header in the side tabs, and "Worktrees of …"
  lists them with their changes and a guarded Remove that names the ignored files it would delete. Closing a tab
  never touches its folder, and Boltty never deletes a branch or forces a removal.
- A side tab shows the lines added and removed in its git work tree, the command input adds the file count, and a
  Changes tool beside Files lists the changed files and opens each as a review against the last commit (F7 steps
  through the places; Revert changes only the buffer). Boltty never runs git or a program the repository set up.
  Settings > General: "Change counts".
- Tabs can be renamed: two clicks on the title, F2 on a side row, Ctrl+Shift+R, or the tab's menu and the palette.
  A named tab shows its automatic title on its second line; an empty name goes back to it.
- Settings > Appearance > Corner roundness: Square, Subtle, Default (the look so far) or Round, for the corners of
  buttons, fields, tabs, chips, menus, popovers, dialogs, cards and the compose box (`corner_roundness`). Switches
  and sliders stay pills; terminal cells, lines, dots and the window frame never change. An unknown value draws
  Default and is named in a notice.
- On Omarchy, the window's and the terminal's colours can follow Omarchy's current theme, live after `omarchy theme
  set`: Settings > Appearance offers an Omarchy card while Omarchy's `colors.toml` exists, `theme` takes `omarchy`,
  and a settings file that chooses no colours follows Omarchy by default. Keys a theme leaves out are filled in as
  Omarchy does; a key that is no colour takes Graphite's and is named in the status line. Elsewhere Graphite stays
  the default.
- Closing a pane, a tab or the window asks first when it would end something running: a foreground command (over
  SSH too), a background or stopped job, an agent working, asking or waiting at its prompt, or text typed for an
  agent and not sent. Idle shells, finished programs and pagers such as `less` and `man` close at once. The question
  starts on Keep it, so Enter and Escape keep; a second, separate Ctrl+Shift+W closes. Settings > Terminal: "Ask
  before closing" and "Close without asking".
- A compose draft is asked about too: closing its pane or tab asks, with its line count and first line, and closing
  the window asks about the drafts and agent prompt text it would lose, in every tab. "Ask before closing" turns this
  off with the rest.
- The compose box edits like a code editor: long lines wrap at the box's width, Ctrl+D and Alt+click add carets,
  Alt+Up and Alt+Down move lines, and Ctrl+F finds in the draft. None of these keys reach the program.
- A compose box for long prompts: Ctrl+Shift+Enter (or Compose in the palette, the pane's menu and an agent's strip)
  opens a spell-checked box at the bottom of the pane, and the terminal gets shorter so nothing is hidden. Ctrl+Enter
  sends as its button says: one bracketed paste into an agent's own screen, never with Enter; into the input at a
  shell prompt; as a prompt to an ACP agent. Sending is held at a password prompt, while the agent asks a question
  and after the program exited. Drafts are kept per pane in memory only, and Ctrl+Z after a send brings the text back.
  Settings in Settings > Editor > Compose; the Arch package requires `hunspell-en_us`.
- A history panel: Ctrl+R at a shell prompt searches the commands run before (every word must match, newest at
  the bottom), with the folder, exit code and how often each ran; Alt+S changes the scope (everywhere, this
  repository, this folder), Alt+F hides failed commands, Alt+A adds the commands agents ran. Enter puts the command
  in the input, Ctrl+Enter runs it, Shift+Delete twice deletes every saved run of it. Commands that held a secret
  are never listed. A shell whose Ctrl+R is bound to something else (fzf, atuin) keeps it, in bash, zsh and fish;
  the palette's Search history always opens the panel. Setting: Ctrl+R in Settings > Terminal.
- Choosing a project in the project switcher (Ctrl+Alt+P) opens its header in the side tabs; the other projects stay
  as they were.
- The side tabs are a tree with Git graph lines (the approved hierarchy mockup): every project has a header that
  folds or opens in place, any number of them open at once and kept for the next start, a folded project still lists
  the tabs that need you, a split tab lists its panes by their titles (one click goes there), Ctrl+1 to 9 go to tabs
  in the list's order with the numbers shown while Ctrl is held, and the filter searches every project, its counts
  saying "M of N". The session server now keeps each pane's title (OSC 0 and 2) and reports it in `terminal_info`;
  a running server shows titles once it has been restarted.
- The side tabs draw their tree in the style picked: Git graph, quiet, trace (the way to the current tab in blue),
  cards (the current project's tabs as cards) or off (`side_tab_lines`). L and Shift+L step through the styles while a
  side tab row has the keyboard, and the line style button beside the filter picks one from a menu. With side tabs,
  Ctrl+Tab opens a switcher that goes through the tabs by recent use and moves only when Ctrl is released. A needs-you
  dot stays steady between status checks, and the window redraws only when something it shows has changed.

- The tools panel's Files tree draws hierarchy lines, in Git graph (the default), quiet, trace or off
  (`files_tree_lines`, Settings > Appearance, and L while the tree has the keyboard). Its rows indent 18 px a level
  and show names without file icons. A button at the top of the Files tab picks the lines from a menu. Settings >
  Appearance also has the side tabs' `side_tab_lines`.
- Boltty's icon sits at the left of the title bar and opens the app menu: Settings and About Boltty. The About dialog
  shows the logo, the version of the build, who created Boltty and the licence; the palette's "About Boltty"
  opens it too.
- Git marks in the editor: the gutter's bar and ticks in the marks column show the lines added, changed and removed against
  HEAD, and Ctrl+K Ctrl+R puts back HEAD's lines for the marks the selection touches, as one undo step. The Files tree
  marks files modified, untracked or added, and dims ignored ones. All of it is read through gix, never the git
  program, so a repository's configured programs never run.
- Reviewing an agent's change in the editor: "Review N changes" in the agent's pane opens its files with a review bar
  and one band per hunk (Accept, Reject; F7 and Shift+F7 between them, Enter and Esc on a focused band). A decided
  edit answers the agent's permission (allow once when all its hunks were accepted, reject once otherwise); nothing
  is written until you save. A file that changes on disk reloads when it has no unsaved changes, and otherwise asks
  Reload or Keep mine; a save after Keep mine is refused.
- Agent cards: when an agent in another tab, split or hidden pane needs you, is done or stopped, a card shows in the
  window's corner (bottom right, or top right), at most three and then "+N more"; the focused pane's agent shows its
  own notice inline, and a card goes when its pane becomes focused. A needs-you card carries the request's own answers, which go through the
  same paths as the Blocks card and the question bar, never typed keys, and it goes as soon as the request is answered
  anywhere; done and stopped cards leave after 8 seconds, held while the pointer is on them. While the window is not
  focused a desktop notification goes out too, without actions, its text masked and escaped, at most one per pane and
  kind every 10 seconds. Settings > Agents' Notifications rows choose card, desktop, both or nothing for each. Post-AI
  mode shows none of it.
- A Ligatures setting (`font_ligatures`, off by default, Settings > Appearance): `->` and `!=` drawn as one glyph in
  fonts that have them, each character still in its own cell. The font menu lists the six bundled coding fonts.
- Side panels on either side: the side tabs and the tools panel each sit on the window's left or right
  (`side_tabs_side`, `tools_panel_side`, whose default Auto keeps the tools panel where it has always been), and when
  both share a side `side_panel_order` says which is at the edge. Each panel keeps its divider on its inner edge and
  its toggle on its side of the title bar. Settings > General's Layout group holds Tabs, Side tabs, Tools panel, On
  the same side (disabled while the panels are apart) and Group by project, each with Reset.
- The code editor's settings: the `editor_*` and `lsp_*` keys and `language_servers`, Boltty's server for 21 languages
  with the user's entries put over them, in JSON and config.xml, with errors that say how to fix them.
- boltty-git, the git data for the editor's gutter and the Files tree, read through gix (no network features) and
  never through the git program: HEAD's blob as raw bytes, the status of every file against the index by raw bytes,
  and the gutter's changed, added and deleted lines. A repository's configured programs (fsmonitor, external diff,
  textconv, filters, hooks) never run.
- boltty-lsp, the editor's language server client: a server per language and project root started with no shell
  in its own process group, UTF-8 or UTF-16 positions, incremental changes with versions, stale answers dropped and
  older requests cancelled, restarts up to 5 crashes in 3 minutes, frames over 32 MiB and malformed messages refused,
  diagnostics capped at 10,000 per file, and a stop 60 seconds after the last file closes. Std threads, no async
  runtime.
- Grouping per project in the side tabs: a tab belongs to the git work tree of its focused pane's folder, keyed by
  its path, so two repositories of one name stay apart (their labels add parent folders until they differ), a
  worktree is a project of its own, and a tab moves with its pane's `cd`. Only the active project shows its tabs; the
  others fold to a header that counts the tabs that need you. The title bar's project button and Ctrl+Alt+P open the
  project switcher, which brings back the project's last-focused tab, and the tools panel's Files shows the active
  project from its top folder. With `tab_groups` none everything stays one list.
- Bundled coding fonts: Fira Code 6.2, Cascadia Code 2407.24, Monaspace Neon 1.400, Maple Mono 7.9 and IBM Plex Mono
  2.5.0 and Iosevka 34.9.1 (unhinted), from their official releases, each file's sha256 and its OFL-1.1 licence in NOTICE.
- Agent events in the session server (`agent_events`, owner only): needs you, resolved, done and stopped, from ACP
  agents, hook questions and agent tool panes, masked and numbered, for the window's agent cards and notifications.
  `agent_start` takes an optional `name`.
- Reset in Settings: a changed setting shows a dot and "Reset to default", whose tooltip names the default, and each
  page's title bar offers "Reset page to defaults" while anything on it is changed, listing what changes before it
  does. A reset takes the key out of the settings file, so a later default reaches you; your own data (agent tools,
  AI help's models and keys) stays. Boltty's defaults live in one table, which `boltty-gpui --print-defaults` prints.
- Settings > AI help, between Agents and History: which model answers Ask and the help panel, your models with an
  editor that opens in place (a cloud model's key goes into the system keyring, never the settings file) and Test
  connection, what is sent with a question, how long to wait and how long an answer may be. Post-AI mode hides it,
  and Ctrl+Page Down and Ctrl+Page Up step through the pages.
- Settings > Editor holds the code editor's settings: its font and size (the terminal's by default), soft wrap, line
  numbers, tab size and indentation, closing brackets, how undo groups typing, format on save and its time limit,
  trimming and the final newline, files that are not UTF-8, the size limits for colours and folding, the language
  servers' restarts and delays, and the git marks. A language server row has a Reset of its own that takes out only
  that language. A bad value in the settings file names its key and the rest of the file still applies;
  `editor_project_servers` is refused, as Boltty never takes server commands from a project folder.
- The editing core of the new code editor, `boltty-editor`, free of any drawing library: multiple cursors (Ctrl+D,
  column selection, Ctrl+Shift+L), undo that groups typing and keeps the selections, VS Code's keys and line
  operations, comments, indentation, closing brackets, find and replace with regex, case and whole word, Enter that
  keeps a CRLF file's line ends, and a clipboard that spreads lines across cursors. No window uses it yet.
- Boltty's icon and logo, Enamel: an amber enamel bolt with a gold edge set into brushed dark aluminium, with a lit
  block cursor beside it, drawn separately for each small size. The
  packages install the app icon at every size and the one-colour symbolic icon, the desktop entry and the window's
  app id both name it, and the README shows the logo.
- Ask in the input: Shell | Agent | Ask, Ctrl+Shift+K. A question comes back as one proposed command in the input,
  with the model's explanation under it; only Enter runs it. Coding work is offered to an agent in Agent mode, a
  model that does not answer says how to fix it, and a long command wraps so all of it shows.
- The help panel beside the panes (Ctrl+Shift+H, the title bar's button): the focused pane's conversation with the
  model, command cards with Put in input and Copy (never Run), what was sent with each question, and "Ask about
  this" on every block's actions and right-click menu.
- AI help's answer reading, for Ask: a model's answer becomes at most one proposed command, from tagged lines, a
  fenced block or a single line, and is refused when it holds several commands, control or direction characters, or
  more than 4096 bytes. Nothing in the window uses it yet.
- AI help's settings and the session server's side of it: the `ai_*` config keys (models, the model for each
  feature, what is sent and the limits; a key in the file is refused), and the owner-only `ai_*` operations that ask
  the model with the pane's masked context, keep one conversation per pane, read a cloud model's key from the system
  keyring and send it only to its endpoint. Post-AI mode and the stop key close every answer. The window's Ask and
  help panel come next.
- boltty-model, the model client for AI help: one streamed answer over OpenAI-compatible chat completions (LM Studio,
  Ollama, most providers) or Anthropic Messages, with the first-word, between-words and whole-answer limits, a cut
  at the longest answer and a cancel that closes the connection at once. Its small HTTP/1.1 client caps everything
  the server sends, sends a key only over https unless the server is on this machine, and trusts the system's
  certificates only. No window uses it yet.
- Blocks, the agent view for agents with the Agent Client Protocol: the pane draws the agent's turn as rows (your
  prompts, its text, a 30 px row per tool that opens to its output, a card per file edit with its diff, a card per
  permission request with a button per option) with a multi-line prompt box under them, and a strip with the
  Blocks | Terminal switch over the pane. Only a card's own button answers; a prompt sent during a turn waits for
  the turn's end. The controls gate knows the tool row as its own kind, `agent-row`.
- The Terminal side of Blocks lets you select the transcript with the mouse and copy it with Ctrl+Shift+C, or take
  all of it with Copy all. An open tool row shows the tool's output in the terminal font, masked like everything
  else an agent shows, at most 200 lines with "Show N more lines" under them.
- Settings > Agents lists each agent tool, says whether it starts in Blocks or shows its own screen, and lets you set
  or clear its `acp_command` in place; a tool without one says which adapter to install (text only: Boltty installs
  nothing). A change applies to the open window at once.
- Agents the session server runs show in the window: a side tab says needs you while the agent's permission request
  waits, working while its turn runs, done after the turn (marked unread until you look) and failed with the exit
  code when it stops; the status line counts them ("Agents: 1 needs you · 1 working"); the tools panel's Agents tool
  shows the focused pane's agent, its state and the files it changed with lines added and removed. Post-AI mode
  shows none of it. The socket API gains the owner's `agent_look`.
- The terminal fallback of the agent view, for agent tools without the Agent Client Protocol: a strip over a pane
  while its agent tool runs (its name, branch or folder, and state), and a question bar for the agent's permission
  hook. `boltty-gpui hook ask --pane P --text T --options yes,no` shows the question on that pane and prints
  `allow` after a click on Yes, `deny` after No, and `ask` on a timeout, in Post-AI mode or with no Boltty running;
  it never types into the pane. The socket API gains v4 `ask` (from a program in that pane only) and the owner's
  `question_answer`, and `look_state` lists agent panes and open questions. Boltty sets `BOLTTY_SOCKET` for the
  programs in its panes.
- Agent mode of the input under a pane: the Agent half of the Shell | Agent switch makes the input take an
  agent's task, with the agent as a chip; Enter starts it in this pane with the text as its first prompt, Alt+Enter
  in a split. An agent tool may have an `acp_command`, and such a tool starts in Blocks, from the input or the
  picker.
- The session server runs a coding agent for a pane over the Agent Client Protocol: socket operations agent_start,
  agent_prompt (with finished commands' output attached, masked), agent_transcript, agent_answer and agent_cancel,
  and an agent_update event. The agent outlives the window, answers come only from the owner, agents read the
  transcript masked, the stop key cancels every agent's turn, and Post-AI mode refuses agents and ends running ones.
- `boltty-acp`, a client for the Agent Client Protocol: it starts an agent as a child process, opens a session and
  keeps the agent's replies, tool calls, edits and permission requests as a transcript. It offers the agent no file
  or terminal access, refuses such requests, never answers a permission request on its own, and ends the session
  on a line that is not JSON. The transcript types live in `boltty-transcript`, shared with the socket API.
- The command input works inside REPLs and nested shells: python3, node, psql, sqlite3, irb, a nested fish or zsh,
  `read` in a script. It takes a line when the program reading the terminal is a line editor (or the terminal edits
  the line with echo on), steps aside for agents' TUIs, fzf and menus, and for a password prompt says the program
  asks for a secret. Enter checks again before sending, each program keeps its own history in memory, and a nested
  shell's commands are blocks of their own inside the command that started it. `line_input_programs` adds programs.
- A bash started inside a pane sends the prompt marks too when `~/.bashrc` holds
  `[ -n "$BOLTTY_SHELL_DIR" ] && . "$BOLTTY_SHELL_DIR/boltty.bash"`. Boltty's bash script loads its marks only once
  per shell, does not read the rc files again when sourced from one, and exports `BOLTTY_SHELL_DIR` and `BOLTTY_TAB`
  to the shells started from it. Its end-of-command mark now follows only a command the shell ran, not a shell's
  first prompt or an empty line, so a nested bash starting up does not end the command it runs in.
- Inline images in the new window: Kitty graphics (RGB, RGBA, PNG) and iTerm2 inline images (PNG, JPEG, a GIF's first
  frame, sized in cells, pixels, percent or auto), drawn at their cells, moving with the text and kept in the
  scrollback, within the same size limits for both. New panes get PI_IMAGE_PROTOCOL=kitty unless it is set.
- A program can send a notification (OSC 9 or OSC 777): it becomes a desktop notice, masked like the screen, and
  marks its side tab "needs you" until a key is typed into the pane. Notify after 0 turns the desktop notice off.
- Shift+PageUp and Shift+PageDown scroll the history a screen at a time; Shift+Home and Shift+End go to the top and
  the bottom (in the command input they still select while it holds text). Typing in the command input jumps back
  to the bottom.
- The sticky line at the top of a pane names the command whose output is showing.
- Ctrl+Alt+arrows move focus between splits. Clicking a pane also moves the session's focus.
- In a narrow window a pane keeps at least 60 columns: the tools panel hides first, then the side tabs fold to
  icons. Both come back as the window widens.
- Settings > Appearance: dark and light themes as cards that show each theme in miniature, six across (four in a
  narrow window), with preview from the arrows, Home and End, Enter to keep and Escape to go back; Omarchy's card
  while its theme file exists; the window's colour tokens with Reset, and Save as new theme, Import and Export.
- Settings > Terminal: 40 built-in colour schemes.
- Card-style command blocks in the new window (Settings > Appearance > Blocks: Cards, or `block_style` cards): each
  command framed, its command row a header band with the exit badge and the duration at its right end; the rows keep
  their even spacing and there is no sticky line. Switching between Quiet and Cards applies at once.
- Hovering a command block shows its actions: Copy output, Copy command, Run again, Ask agent (not in Post-AI mode)
  and ⋯ for the right-click menu on quiet blocks; Copy, Rerun and Ask agent on cards. Copy gives the masked text;
  Run again runs the command at once, as the menu's row does. Ctrl+Shift+F6 gives the keyboard to the newest
  block's actions (Left and Right choose one, Enter runs it, Escape goes back to the pane).
- Settings > Appearance: the terminal font is chosen from a menu of the installed monospace fonts and the two bundled
  ones, and the font size with a − and + stepper (8 to 32).
- Programs in the terminal can copy to and read from the clipboard (OSC 52), following the Clipboard switches.
- A command that runs longer than Notify after gets a desktop notice and a line in the status line.
- Middle click in the command input pastes the primary selection.
- Tab in the command input asks the pane's own shell for its completions (fish's `complete`, bash with
  bash-completion), so options and custom completions work as at the shell's prompt; Boltty's own completer
  still completes the command word and steps in when the shell offers nothing.
- The command palette offers every action that has a shortcut (Find, Open file, Compose, Next session, the pane
  focus keys, Copy, Paste, zoom, Block cards, Window controls, and the agent commands outside Post-AI mode), each
  showing its shortcut and doing exactly what the shortcut does.

### Changed

- The new window's command is now `boltty-gui`: the program, the package's app-menu entry and its crate
  folder carry the new name. `boltty-gpui` stays installed as a link to it for a while, so agent hooks, launchers
  and scripts that name it keep working. The old window keeps `boltty`.
- Removed the start-up greeting, its Settings row and the theme colour it used. A config or theme file that
  still names them loads as before; the window says which settings it ignores.
- Post-AI mode is now "AI features" on Settings > General: turning it off gives the plain terminal it gave. AI
  features are on by default, and at first start a card says so ("Keep them on" or "Turn off", saved with the new key
  `ai_features_asked`, so it shows once); an unanswered card leaves them on and shows again next time. The config key `post_ai`, the `--post-ai` flag and the socket operation keep their names. The refusals read
  "agents are off (AI features are turned off)" and "ai help is off (AI features are turned off)", and the docs page
  is docs/ai-features.md.
- Settings has the approved layout: a section list with icons under "Settings", a title bar with the page's name and
  Close, one setting per row with a line between rows and descriptions that wrap, and a footer with Open settings
  file. The window behind it is dimmed, and a click there closes it; in a narrow window the panel shrinks to fit.
- A new window opens with one pane unless New windows open with says Two panes; a bad value falls back to one.
- bash in a pane reads the system's /etc/bash.bashrc before ~/.bashrc, as bash does on its own, so bash-completion
  and the distribution's settings load there too.

### Checks

- The terminal speed harness measures and stops only its own window and server, the processes that name its work
  folder. It used to add up every boltty-gpui on the machine (other gates' windows included), which made the
  window look twice its size, and to leave its server running when the binary was rebuilt during a run.
- A test window that is slow to take the focus under load gets up to three tries at start, each logged, before its
  gate fails.
- The syntax gate's hand-worked colours are redone for the themes as retuned on 2026-11-17 (Graphite's dark
  background #141414, its light muted text #5f5f5f), and its keystroke-cost check reads the old window's source from
  the commit as it is named since the history was rewritten.
- The pointer's shape is checked as the user sees it: the controls gate reads the cursor on show over every control
  it visits (the I-beam over fields, the pointing hand over everything clicked, not-allowed over a disabled
  control), and a new cursor gate checks terminal text, the command input, the editor, split dividers, a dragged tab
  and a program that takes the mouse. The shapes are in RECORD.md.
- AI help's gates have a fake model server (`scripts/ai-help/fake_model_server.py`, speaking OpenAI-style chat and
  Anthropic Messages with streaming, in seventeen scenarios from ordinary answers to stalls, broken streams, errors
  and injected instructions), its own check (`check_fake_model.py`, proven against fifteen planted faults), a kit that
  runs the window against it with a private keyring on a private D-Bus, and the gates for the model client, the
  view model and the config and keys, written ahead of the code. The licence check accepts CDLA-Permissive-2.0
  (webpki-roots).
- The editor's gates have a fake language server (`scripts/editor/fake_lsp_server.py`, seventeen scenarios from
  ordinary answers to malformed frames, floods and requests that try to reach outside the project), its own check
  (`check_fake_lsp.py`, proven against two planted faults), and a script that makes the big test files in a
  scratch folder instead of keeping them in the repository (`make_corpora.py`).
- More AI help gates, written ahead of the code: the model client's own HTTP client (header and chunk limits, short
  bodies, keys only over https, untrusted certificates refused) against a fake that also speaks raw HTTP and TLS, and
  the session server's side (owner only, never an agent, Post-AI mode, masking of recent output and attached blocks,
  one conversation per pane, the stop key), with the window's attack cases (nothing runs without Enter, hidden text
  after a command, injected instructions).
- The editor's Document has gates for speed, memory, edit points, the disk conflict check and opening binary or
  non-UTF-8 files (`scripts/editor/gate_document.py`), written ahead of its move to a rope.
- The editing core has gates written ahead of it (`scripts/editor/gate_editing.py`): multiple cursors, column
  selection, undo grouping, line operations, comments, find checked against Python's `re` on a 1.5 million line
  file, a pattern that does not compile, brackets, Enter in a CRLF file and the clipboard.
- Syntax for the editor has gates written ahead of it (`scripts/editor/gate_syntax.py`): a sample with fixed colours
  for each of 25 languages, parsing off the window thread, the size limits, cancelling a parse, folds, indentation,
  the outline and structural selection.
- The editor's language server client has gates written ahead of it (`scripts/editor/gate_lsp.py`), run against the
  fake server: how it starts a server and with which arguments, requests, versions, UTF-16 positions, crashes and
  restarts, cancelling, malformed and oversized messages, floods, shutting a server down, and no async runtime. The
  fake server can now ignore SIGTERM and keep a child in its process group, to check that a stopped server leaves
  nothing behind.
- The gates no longer name a software Vulkan driver file that the system does not have: they run on the default
  Vulkan drivers unless `BOLTTY_LAVAPIPE_ICD` names a lavapipe driver file, and each says which in a `render:` line.
- The older gate scripts keep their scratch folders and build locks in the temp folder (BOLTTY_GATE_TMP, else
  TMPDIR), build into the repository's target/ and use cargo's usual home, instead of folders of a former build
  machine.
- The themes gate finds its coloured terminal sample by its pixels, since block headers in Classic input now have
  rows of their own.
- The controls gate expects the raised look of a selected segment, reads Settings a column at a time (the section
  list, then the page, then the footer's button), and measures a control's surroundings only where the scrolling
  Settings body shows them; each run gets a work folder of its own, so two runs at once no longer clash.
- The palette's filter check takes its expected rows from the palette's whole command list and ranking rule,
  not from the rows visible when it opens, so actions past the tenth row count too.
- The Settings gates know the Blocks row again: it is back with card blocks, and choosing Cards is checked to apply
  at once.
- Gates for the agent view, with a stand-in agent that speaks the protocol (no model or network): its own check,
  the protocol client (every tool update kept, no file access offered or served, a bad line ends the session,
  pending questions withdrawn when the agent exits, cancel reaches it, no gpui-ce, permissive licences only) and the
  view's model (rows from a transcript, tool rows closed, a long diff cut at 200 lines, control bytes shown as
  text, nothing in Post-AI mode).
- More gates for the agent view: the fallback for agents without the protocol (the strip, 40 px high, and a question
  bar that answers through the agent's permission hook and never types into the pane); the server side (agents
  refused in Post-AI mode, answers from the owner only, never answered by themselves, masked prompts and transcripts
  for agents, the stop key, agents that outlive the window, transcript updates as events); the Blocks view (the
  mockup's sizes, every control through the controls gate, cards answered only by a click or a key on the card, Enter
  in the prompt box never answering, no allow list of Boltty's own, nothing in Post-AI mode, the Terminal side, copying
  from it, an open tool row's output (masked, control bytes as text, cut at 200 lines), a flood of updates, a crash, a multi-line prompt); and the Agent mode of the input (Enter in this pane, Alt+Enter in
  a split, Shell mode untouched, the picker, nothing in Post-AI mode).
- `scripts/gate-agent-view.sh` runs every agent view gate and then the window, floating and Settings gates, which
  must still pass; with `--faults` it also plants each of the agent view's 74 faults and checks that the check aimed
  at it fails. It includes the gate for Settings > Agents: each agent tool's ACP command and the adapter to install.
- The older window gates (q1 to q4, c1 to c5, a1, t2, exit, menu, mouse, the editor pane's and the design gate) each
  run in a work folder of their own unless one is named, instead of one fixed folder that two runs at once emptied
  under each other. The command input and live Settings gates expect the Agent mode: the Agent segment turns the
  input into the prompt box, and the picker opens with Ctrl+Shift+G. They draw with JetBrains Mono, which Boltty
  bundles, instead of IBM Plex Mono, which the build machine does not have, and their cell sizes are worked out
  again from its font file (25 px rows instead of 26 where a gate follows Ptyxis's rule); the config gate switches
  to Geist Mono and Inter, also bundled.
