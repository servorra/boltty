# Changelog

## 2.11.0 - 2026-12-31

### Added

- Tabs in the project you choose. Drag a tab onto another project in the side tabs, on its header or between its tabs, and
  it stays there whatever folder it works in, also after an update and a restart. Its second line shows its real folder.
  "Move to project…" in the tab's menu and the palette does the same without the mouse, and "Back to its folder's project"
  undoes it. New tabs opened from it join it there.
- Groups of your own: while you drag a tab, a place for a new group shows below the list. A group can be renamed, broken
  up and moved to another window like a project, and is there as long as it has a tab.

### Fixed

- After a restart of the session server that ends the shells, each window shows its own tabs again, not those of every
  window.

### Changed

- About Boltty and the README say who makes Boltty: Servorra, the makers of Larra.

## 2.10.0 - 2026-12-30

### Added

- Dragging a tab or a whole project out of the window and dropping it where there is no Boltty window opens it in a new
  window, with everything "Move tab to new window" and "Move project to new window" take along. Esc still cancels, and a
  window's only tab or project stays. On X11, GNOME, KDE Plasma, Sway and COSMIC, and on Hyprland when dropped on the bare
  desktop.
- With tabs on top, a tab can be dragged out of the title bar too, onto another window or into a new one.

### Fixed

- NOTICE names the Lucide icons, and the packages carry their licence.

## 2.9.0 - 2026-12-28

### Added

- Moving a whole project to another window: drag its header from the side tabs onto that window, or "Move project to new
  window" and "Move project to window" in the header's menu, the palette and, with tabs on top, a tab's menu. All its tabs
  move in one step with their splits and running programs, and with the files open beside them, unsaved edits included, and
  text typed but not sent. Tabs of the same project in the other window are joined. If a file cannot be opened or the other
  window does not take the project, everything stays where it was. It needs the 2.9.0 session server.
- API: `tabs_move` moves several tabs to a window in one step, `tabs_drag_token` and `parcel_put`, `parcel_get`,
  `parcel_state` and `parcel_done` hand a window's own state to another one through the server's memory.

### Fixed

- A window that stays open while Boltty is upgraded can still open new windows: "New window", "Move tab to new window"
  and connecting to a host failed in it, since its own program had been replaced. (A 2.8.1 window open during the
  upgrade to 2.9.0 still has that fault: close it and open it again.)
- Where Boltty draws the window's frame (GNOME), the title bar moves the window while a dialog such as Settings is open.

## 2.8.1 - 2026-12-28

### Fixed

- On GNOME (Wayland) the window had no frame: no way to minimize, maximize, move or resize it with the mouse. GNOME draws
  none for programs that expect one, so Boltty now draws its own there, for its Help and Connect windows too: the three
  buttons at the right of the title bar, moving by the bar, a double click to maximize, the desktop's window menu on a
  right click, and resizing by the edges and corners. Desktops that frame windows look as before.

### Added

- Settings > General > Window buttons (`window_buttons`): all three (`all`, the default), or the buttons the desktop is
  set to show, on the sides it is set to (`desktop`).

## 2.8.0 - 2026-12-27

### Security

- A private key pasted at a prompt that runs it line by line: Ctrl+R, the saved history and `commands.log` show stars for its
  lines and for the shell's answers, which repeat them. Since 2.2.0 they were saved as typed. Lines saved before stay in the
  files: delete them in Ctrl+R and in the log folder, and replace the key.
  Not covered yet: the raw output of a pane whose shell colours what you type and does not put the command in the window
  title (fish does put it there). A program allowed to read the pane gets it, and `log` set to `commands_and_output` keeps it.

### Added

- Up, Down and the grey suggestion in the command input also use the saved history: after this pane's own commands come
  those of the other panes and the saved ones, newest first, each once. Commands that held a secret and commands agents ran
  are left out, as in Ctrl+R. In a window for another machine they are that machine's.
- Settings > Sessions has a group Kept output, with how much of what programs print the session server keeps for scripts and
  agents: Shell output (`shell_output_mib`, 1 to 8 MiB, 1 by default) and Finished commands' output (`finished_output_mib`,
  64 MiB for each pane by default, 0 for no limit). A change reaches open panes at once.

### Changed

- Up gives this pane's own commands first. It was one list for the whole window.
- A command an agent ran in a pane is no longer offered with Up or as grey text.
- After a restart a pane says so when its coding agent was started as part of a longer command, such as `cd x && claude`
  or a loop: "Not started here: Claude Code was started as part of a longer command." It came back as a shell without a word.
- A pane with your shell takes less memory: beside its scrollback the session server keeps the newest 1 MiB of the shell's
  output instead of 8 MiB, raw and masked each. Commands started with the API's `run` and runs of `boltty-cli run` keep
  8 MiB. An update from an older version gives the memory back too.
- The finished commands that scripts and agents started in a pane keep 64 MiB of output together. The oldest output goes
  first; the exit codes stay, and reading it says that it is no longer kept. One pane could hold up to 16 GiB. Runs of
  `boltty-cli run` are not limited this way.
- Output the session server lets go of leaves its memory at once. The system's allocator held on to much of it.
- Tabs on top cost less processor time when there are many. With 47 tabs and a status line that changes 10 times a second a
  window took about 9% of a core instead of about 16%.

### Fixed

- Commands with `****` in them that hold no secret are offered again with Up.
- Commands run in a pane whose scrollback was full were all marked as holding a secret, so Up, the grey suggestion and
  Ctrl+R left them out. Now only a command whose own text held one is. Commands saved with the wrong mark keep it: the
  history file does not say which of them were safe.
- **Follow the system** shows the dark theme again on a desktop that states no light or dark preference, or gives no
  answer at all. Since 2.6.0 it got the light one. A window on a dark desktop no longer starts light for a moment.
- Side tabs: a changed corner roundness shows at once, and the close button closes the tab it stands on also when two tabs
  that look alike change places under the pointer.

## 2.7.2 - 2026-12-27

### Security

- The status line says when others can write to the settings file or its folder, with the command that fixes it, because
  the settings name commands Boltty runs. Nobody was told since 2.1.

### Added

- The window's one-line fields edit like normal ones: a caret with the arrows, Home, End and by word, selection with
  Shift and the mouse, copy, cut and paste at the caret, undo and redo, and a long text scrolls. This covers the palette,
  the pickers, the filters and finds, Settings' one-line fields, the editor's fields, a tab's name, the New worktree
  dialog, the help question, the side shell's bar and ssh's question.
- API keys, tokens and answers to ssh are never copied, also while they are shown.

### Changed

- Settings > Agents shows one card for each agent, with its name and its three commands together.
- Home and End move the caret in a field that has text. In an empty field over a list they go to the first and last row,
  as before; Ctrl+Home and Ctrl+End always do. The history panel and the editor's outline have these keys now too.
- Left and Right in the agent picker choose between a split and a new tab only while its field is empty.
- Ctrl+C in the side shell's bar copies the selection; with nothing selected it interrupts, as before.
- While the compose box's find is open, the arrows, Home, End and undo are the find's; they moved in the draft.
- Delete in a tab's name removes the letter after the caret, not the one before it.

### Fixed

- A quick click from one of Settings' fields to another could lose what was typed in the first.
- Left, Right, Home and End in the editor's rename field moved the cursor in the code under it.
- The session server needs less processor time for coding agents that are idle.
- Light themes: the chosen button of a switcher is lighter than the switcher and has an edge. In Graphite it was a little
  darker than the switcher and hard to see.
- Saved tabs and output stay when the state folder is refused because others can write to it. The session server deleted
  the saved output at its next start and said so nowhere. Now the status line says what is wrong and gives the command that
  fixes it. Once the folder is right the saved tabs come back and saving goes on, without a restart.
- A full or read-only disk at the start of the session server no longer costs the saved tabs and output: they stay, the
  status line gives the reason, and they come back once there is room. A damaged state file is kept aside with its output
  instead of being replaced.
- Output that could not be written is saved at the next try, not only once its pane prints again.
- A pane that has printed more than 8 MiB takes up to half the memory for its kept output: the session server reserved
  up to twice what it keeps.

## 2.7.1 - 2026-12-26

### Security

- A secret in a command line is masked wherever a window shows that command: **Copy command** put it on the clipboard as
  typed since 2.2.0, and the side tab's line, the command line that stays on top while its output scrolls, and the help
  panel's **Ask about this** showed it. A program allowed to drive the server from another instance could read it with
  the screen. What went to agents, models, the history and the logs was masked.

### Fixed

- **Run again** runs a command that holds a secret as it was typed. The server does it, so the window never has the secret.
- A pane no longer freezes when its program begins a synchronized update (`CSI ? 2026 h`) and never ends it, for example
  because it crashed: what the program printed shows after 150 ms, as does everything after it.
- A program that redraws its whole pane makes the window draw once for each redraw, not once more for a half-drawn one or
  for a synchronized update that had not ended. Less processor time, and no flicker of half a screen.
- Editor: the coloured git bars stand beside their lines. They were drawn 6 px too high, and below a folded block beside
  lines that had not changed. A change that is folded away completely has no bar until it is unfolded.
- Editor: the completion list and the other menus at the cursor open at the cursor below a folded block, not further down.
- A settings file with a bad value, or one that ends in the middle, is said on the status line at once, with its line and
  what Boltty goes on with. Until now only Settings and standard error said it.
- "Session server is another build" goes from the status line once the server has been updated, also from a terminal.
- Settings > Sessions says how many sessions have no handle when names are a title and a unique handle.
- Editor: the completion list also comes when you type on before the language server has answered. Until now that word got
  none.

## 2.7.0 - 2026-12-26

### Added

- Extended keys work in a terminal attached with `boltty-cli attach`: when the program shown asked for them, the terminal
  is asked too, so Shift+Enter differs from Enter there. The terminal gets its own keyboard mode back on leaving.
- `boltty-cli ls --json` says for each session how many terminals are attached, the program that runs and its folder, the
  log's folder and the session's values.
- `boltty-cli value NAME KEY [VALUE]` keeps small values on a session, for scripts that manage sessions. They stay
  through renames and updates of the server.
- `boltty-cli run --result SESSION ID` gives the output and exit status of one run, not only the latest.
  `run --no-wait`, and `run -t` when it stops waiting, print the run's id on standard error.
- `boltty-cli new --size 200x50` and `run --new --size 200x50` make a session of that many columns and rows, also when
  nothing shows it; it was always 80x24.
- Ctrl+V and Ctrl+Shift+V paste into the window's fields that took only typing: the history panel's search, the palette,
  Open file, Find in a pane, the side tabs' filter, the project switcher, the agent picker, the editor's find, replace,
  Go to line, outline and rename fields, Settings' fields (API keys and system prompts too), Add a server's name, the
  help panel's question and the side shell's bar. Text that does not fit is not cut: nothing is pasted, and Boltty says
  why.
- Coding agents you typed into a shell come back after a restart too, through their Resume command, not only those
  started from Boltty. Settings > Sessions, **Bring back coding agents**, says which: Off, Only those started from Boltty,
  or Also those I typed. A pane whose agent does not come back says why. An agent whose line is on Programs to start
  again now follows this setting instead of that list.
- Each pane gets the conversation it had open itself, with **Resume this pane's conversation** in Settings > Agents: for
  Claude Code, for agents that report it (OSC 7577, as Pi does) and for agents that keep a file with it
  (`conversation_file`). An empty Resume field of Claude Code, Codex and Pi has a button that writes the usual command.
- **Start this again after a restart** in a pane's menu puts the command that runs there on Programs to start again, or
  takes it off.
- The history panel (Ctrl+R) has a header with buttons for its scope, Hide failed and Agents' too, and a line that names
  its keys.
- The history panel can list this server's commands only (Alt+V, or the button This server only), and says on a row when
  its latest run was on another server. Both show only when the history holds another server's commands.

### Security

- The text editor in a terminal (`boltty-cli edit`) uses ratatui 0.30.2 and crossterm 0.29.0, which no longer bring in
  the `lru` release with a reported memory fault. Boltty never called the faulty function.

### Fixed

- Holding Ctrl+Shift+W closes nothing by itself any more. On X11, with the computer busy, a repeat of the held key could
  count as the second press that answers the close question.
- A window whose tabs were merged into another one closes. It stayed open and went on showing
  tabs that were the other window's by then.
- Unsaved files in the editor are no longer lost when the window's last terminal goes. Since 2.5.0 the window closed
  without asking after `exit` or Ctrl+D, after a command closed the last tab, and after that tab moved to another window.
  It now asks about each file first. Cancel keeps the editor and opens a new shell in the same folder.
- Escape closes what is open in the editor and leaves the keyboard there. In the outline, and in the rename field after a
  click, it stayed open and the next keys went to the terminal. The question before an unsaved tab closes takes Escape
  as Cancel.
- After a click on a quick fix in the editor, what you type goes to the editor again. It went to the terminal beside it,
  Ctrl+Z too.
- The editor's rename field still takes what you type after you clicked into it.
- The session server no longer uses more and more of a processor core with many panes whose shell does not report its
  commands. With 128 idle terminals of that kind it took half a core.
- After an update of the session server, a window no longer keeps saying "reading the workspace: Connection closed" or
  "resizing the pane: Connection closed" although it works. Something you asked for in that moment says that it may not
  have been done. A pane resized in it gets its new size.
- A window that said the session server had stopped goes on when that server answers again: one that did not for more
  than ten seconds, or one that was updated from a terminal or another window, ending its shells. It went on saying so,
  with a new server on offer.
- When a notice above the editor's text goes away, the lines at the bottom show at once. They stayed blank until the next
  key.
- The editor's notice about a missing language server says that folding and the outline work without it.
- Text an input method hands over whole, such as Chinese or an emoji from a picker, goes into the window's own fields:
  search, Open file, rename, Settings and the others. It was lost there; only panes and the code editor took it.
- A coding agent with a Resume command comes back after every restart, not only after the first one.
- A coding agent you had quit is no longer resumed after a restart.
- Programs and agents that wait for you to connect after a restart still start when the machine restarts again first.
- A program or agent that a logout or shutdown ended just before the session server comes back too.
- A program that outlived the session server is not started a second time when the server starts again.
- Output that arrives while a pane's text is being saved is in the next save, and in the last one as the server stops.
- The last line above the prompt comes back whole after a restart. Its end was saved as stars when it looked like the
  beginning of a secret, which one letter was enough for.
- An update of the session server no longer disturbs `boltty-cli run`: the command that goes keeps its caller, its result
  and its log record, and the ones that wait start on the new build. They used to be lost.
  A server from before 2.7 still loses them, so it is not updated while there are any, unless `--drop-runs` is given.
  That holds for the new `boltty-cli` and window; a window that was opened before the upgrade does not look.
- Keys typed at the moment the session server is updated are no longer lost, in a window, an attached terminal and
  `boltty-cli send`. The update from a server before 2.7 can still lose one: do not type during it.
- A session takes at most 256 waiting runs, with at most 16 MiB of words together; one more is refused.
- `boltty-cli run` gets its command's output and exit status also when the session is renamed while it waits.
- `boltty-cli attach` stays attached when the session server is updated: it comes back to the same pane by itself, and
  sends what you typed meanwhile.
- `boltty-cli detach NAME` and Detach other clients cover the session in its window again, and "Show here" shows the
  window's own tabs. Since 2.6.0 the window did not notice. A switch asked for by a pane's command shows at once.
- After you answered a pane's question with the keyboard, or its time ran out, what you type goes to the pane again. It
  went nowhere.
- After Ctrl+R went to the shell's own search, the command input says so. It said that a command was running.
- Find in a pane, the project switcher and the agent picker take the space bar. What you typed lost its spaces.
- A click in the history panel's search or the project switcher's field no longer stops the typing.
- A middle click on the Open file card, the close and restart questions, the reconnect dialog, the notes over a pane and
  the editor's popups and fields no longer pastes into, or moves the cursor in, what lies behind them.
- A save that failed because the folder could not be written or the disk was full can be repeated once that is put
  right, in the code editor and in `boltty-cli edit`. The file counted as changed by another program from then on, and
  the text could not be saved any more.
- Text pasted into `boltty-cli edit` gets the file's own line ends. Its lines ended in carriage returns, so they were one
  long line in the file. The code editor does the same with text copied from a file with other line ends.

## 2.6.7 - 2026-12-26

### Fixed

- The question before "Reset session server", "Stop session server" or "Stop server on" a host counts every shell that
  ends, also those of other windows and closed ones, and lists each with what it runs. It counted only the window's own.
- After the computer slept, a pane could stay as it was before: what was typed reached the program, but the pane never
  showed it until the window was closed and opened again. Panes and agent views now go on after a sleep. A pane whose
  connection to the session server is lost opens a new one by itself, and says so while it cannot.
- An attached terminal (`boltty-cli attach`) and a waiting `boltty-cli run` no longer end when the computer sleeps.
- Boltty starts when the system keyring is locked or does not answer. The session server waited for it before it opened
  its socket, so the window gave up after 10 seconds, also when nothing was stored. The terminal works at once now.
  Where a sign-in or key may be stored, agents, search, block copy, saved history and the logs wait until the keyring
  has answered, so a token is never shown or saved unmasked; the window says why, once.
- Output that arrives while a pane's text is being saved is in the next save, and in the last one as the server stops.
- The keyring's password is no longer asked for at the start when the keyring lists its locked items and none is
  Boltty's.

## 2.6.6 - 2026-12-25

### Security

- In a window connected to another host, Tab in the command input could start a program on this computer that the
  host chose. Whatever the host sends, Tab now starts nothing here, and the input says so.
- The text of a notification a program asks for (OSC 9 and 777) is shown as it is. Tags in it went to the desktop as
  markup, so an image tag could make the desktop open a file on this computer.
- A program that left its pane and opened a terminal of its own could still drive an instance that lists its server under
  Driven from. It is refused now.
- A connection that drives another instance loses that right when the program that opened it ends or its pane closes.
  Until now the right lasted as long as the connection.
- A program that left its pane's session and took the pane's terminal over could drive as if it were in the pane. The
  pane's own server is asked now, if it is 2.6.6 or later.

### Changed

- The session server needs much less memory for scrollback: it keeps the used part of each line instead of the whole
  width of the window (148 MB instead of 370 MB for 47 panes of 2,000 lines). A pane that prints a thousand lines a
  second or more is cut down once it slows down.

### Fixed

- An update of the session server is no longer refused when a program set a scroll region outside the screen, when a
  selection was left in the history before a full-screen program started, or when a view was scrolled back past the
  history. Scrolling part of the screen no longer moves a view that is scrolled back.
- In a window connected to another host, Ctrl+R lists the commands saved on that host, and Shift+Delete deletes them
  there. It listed this computer's commands and deleted them from this computer's history. The host needs boltty-server
  2.6.6 or later; with an older one, or while the host cannot be reached, the panel says so.
  It takes at most the newest 100,000 commands (16 MiB) and 20 seconds, and says when it shows only a part.
- In a window connected to another host, `~` stands for the home folder there, and the project switcher asks the host
  which project a folder belongs to. Both used this computer's.

## 2.6.5 - 2026-12-25

### Fixed

- The window no longer grows to gigabytes and no longer keeps the processor busy while nothing happens. To show how many
  lines you changed, Boltty read every project's file list again every two seconds, on many threads that each kept the
  memory. It now remembers what it found, looks again only when something in the project changed, and does it on one
  thread. The Files tool's marks work the same way.
- A git repository in your home folder no longer makes Boltty go through everything you own: there only the files the
  repository tracks count, and other files show no "untracked" mark.
- The session server no longer copies every pane's whole history four times a second to see whether it was cleared. With
  47 full panes that took more than half of a processor core with nothing happening.
- Switching "Change counts" off or on takes effect on the side tabs at once.

## 2.6.4 - 2026-12-23

### Fixed

- The side tabs scroll again with the wheel, a touchpad and a drag held at an edge, and end above the status line. Since
  2.6.3 a list longer than the window could not be scrolled.

## 2.6.3 - 2026-12-23

### Fixed

- Letters show up at once when you type, also with many tabs and projects open. A hidden tab that changed its title or
  state, or the pointer moving over the side tabs, made Boltty lay out every side tab again (about 20 ms with 70 panes);
  now only the row that changed is laid out (about 3 ms).
- Closing a window with many panes takes a moment instead of up to 0.2 s for each pane (14 s with 70 panes). On Wayland
  the window stayed on the screen all that time.
- Change counts no longer read whole large files, or count everything again on every check, in folders with many
  untracked or binary files. A folder that is slow to read is checked less often.
- Boltty raises its own limit of open files, so a session no longer stops at about 65 panes with "Too many open files".
  Shells and the programs in them keep the limit Boltty was started with.
- Two command bars side by side in a split no longer redraw the window all the time.
- The "working" badges in the side tabs move again. They had stood still since 2.6.1.
- After filtering the side tabs and pressing Enter, the first click on a tab gives it the keyboard, so F2 and the arrow
  keys work at once.
- The Arch packages run on any x86-64 processor.

## 2.6.2 - 2026-12-19

### Fixed

- On Wayland, a tab dropped on another window where the session server refuses the move (an expired drag, or a tab or
  window that is gone) is no longer reported as taken to the window it came from: the drop now waits for the move's
  answer, as on X11, and a refused one ends as a cancel there, with the tab left where it was.

## 2.6.1 - 2026-12-18

### Changed

- Typing stays quick in a window with many tabs. The side tabs are drawn again only when something they show
  changes, so a key no longer lays out and paints every tab's row: with 41 panes a frame now takes about what it
  takes with 2 (2.5 ms instead of 10 ms on the test rig), and the frame trace's draw lines say how many layout nodes
  each frame laid out.
- Four more window gates (tab names, worktree tabs, pane changes and field keyboard) switch the window's own tab, since
  each window keeps its own tabs; the tab names gate now reads the titles its pane rows draw, and shows a renamed tab
  in a second window by moving it there.

### Fixed

- Windows that were still open when the session server stopped (the server stopped before its windows, as can happen
  at logout) come back when Boltty starts again, as windows closed at the end of a session do. Before, the first
  window made a new empty window beside them, and their tabs ended up in closed windows 10 seconds later.

## 2.6.0 - 2026-12-18

### Added

- Tabs can be dragged from one window's side tabs to another window of the same server on X11 too, as on Wayland.
  On X11 Esc cancels the drag over any window. A drop on nothing changes nothing there as well.
- A right-click in the editor opens a menu, after VS Code's: Go to definition, Rename symbol and Code actions… (greyed,
  with the reason, when the file's language server does not offer them), Select all occurrences, Toggle line comment,
  Cut, Copy, Paste and Select all. Each item does what its key does. A right-click outside the selection moves the
  cursor there first; inside it, the selection stays.

### Fixed

- A side tab running a typed command stays "working" for as long as the command runs. Before, a command such as a
  shell loop flipped its row between working and quiet about once a second, while the shell ran between the loop's own
  programs, and the window drew a frame for each flip even when the tab was hidden.
- Settings > Keys lists Rename tab (Ctrl+Shift+R).
- The help panel keeps its model's name on one line in its header: whole when it fits, else cut with an ellipsis and
  shown whole on hover, instead of breaking onto a second line that the header cuts off.
- A program that asks for focus reports (DECSET 1004, as vim, tmux and many agents do) now hears them: a pane sends
  ESC [ I when it gets the keyboard and ESC [ O when it loses it, to another pane or another window.
- The "system" theme (Follow the system) follows the desktop's colour scheme: light when the desktop is light, dark
  when it is dark, and it switches as the desktop does. Before, it always showed dark.
- An idle window no longer redraws itself once a second. Since 2.5 a window with its own tabs read one workspace
  revision and its status tick compared another, so every tick took the window for changed elsewhere, read the
  workspace and the window list again and drew a whole frame.
- A window ended by a signal (SIGTERM at logout, SIGHUP, Ctrl+C) closes its window as closing it does, so the next
  window started brings its tabs back at once, as "Reopen windows at start" says. Before, its window stayed open for
  a window that was gone, and the next window started a new one while the old tabs sat in no window until a
  half-minute later. The session server also sees a window that ends in the middle of a wait as gone at once, so a
  crashed window's tabs count as a closed window 10 seconds later, not up to 40.

## 2.5.2 - 2026-12-18

### Changed

- The README shows Settings > Servers, the side shell and a tab dragged between windows.

## 2.5.1 - 2026-12-18

### Fixed

- Closing a pane gives the keyboard to the pane next to it, the one it was split from, instead of the tab's first
  pane.
- Settings > Servers keeps a running server's name and its whole state line on its card: the card's buttons sit on a
  line of their own under them, as the mockup draws it, instead of pushing the name out.
- The side shell's bar names the home folder "~", as the pane's folder chip does, instead of writing it in full.
- A window reconnects after a server update without waiting for its own drawing: the watch over its connection runs
  on a thread of its own, so the rare reconnect that took 4 to 12 ms longer than the rest no longer happens.

## 2.5.0 - 2026-12-18

### Added

- Tabs can be dragged from one window's side tabs to another window of the same server (Wayland): over the side tabs a
  line shows where the tab lands, elsewhere in the window it joins last. Esc or a drop on nothing changes nothing, and
  a window refuses tabs from another server instance. On X11 a tab drag stays inside its window for now.
- `tab_drag_token` gives a window a single-use token, good for 30 s, for moving a tab by a drag to another window, and `tab_move` checks it when one is given, so only a drag that started in this server's own window can move the tab.
- Commands behind a coding agent, or behind any program a pane runs: `Ctrl+Shift+S` (or Shell on an agent's strip)
  opens a bar at the pane's foot with a shell of the pane's own, in the program's folder, apart from its terminal.
  Its commands show as masked blocks in a drawer that folds into a strip; Ctrl+C and Stop interrupt only it, and a
  command keeps running while the bar is hidden. A password read with echo off is never shown, logged or sent.
  Send to agent (Paste into pane over other programs) pastes a block (command, failed exit status, masked output)
  without pressing Enter. Sync folder follows the program when asked; logging is off by default, a switch per pane,
  masked; after the program exits the drawer stays folded until dismissed. No agent can reach the side shell
  through Boltty's socket (docs/agent-pane.md, "Commands behind an agent").
- Named session server instances. Besides `main`, up to 15 more servers can run side by side, each with its own
  socket (`instance-NAME.sock` beside `main`'s), sessions, restore folder and AI conversations, listed under
  `<instances>` in the config with a few server settings of their own. `boltty-cli instance list|new|remove|profile|
  enable|disable` manages them, and every command, `boltty-server` and `connect HOST` take `--instance NAME`. Nothing
  about `main` moves.
- `boltty-cli server start` starts the session server when none runs.
- The template unit `boltty-server@.service` runs instance NAME as `boltty-server@NAME.service`, and a reload of
  either unit moves the server to the installed build and keeps its shells.
- Saved history records which instance ran each command; `boltty-cli history --instance NAME` shows only that
  instance's.
- The settings `window_tabs` and `reopen_windows`, for the windows that own their tabs.
- `boltty-cli server reset` ends every shell and starts the session server afresh, which is what `server restart`
  did before.
- Window groups in the session server: each window that names one in its hello sees and arranges only its own tabs,
  and two windows no longer conflict when both change their tabs. A closed window keeps its tabs and shells running
  and can be opened again; tabs move between windows and windows merge (`windows_list`, `window_close`, `tab_move`,
  `windows_merge`, `window_reopen`, `window_end`, and `session_list` with `windows`). `boltty-cli windows` lists them
  and moves, merges and ends them, and `boltty-cli new --window ID` opens a session in a window. A window or script
  that names no window sees every tab, as before.
- Window groups survive an update and a restart: `update-server` and `server restart` carry them (state format 7),
  with each window's 10 seconds to reconnect, and a restart after a reboot or a crash brings back the open and the
  closed windows with their tabs (beside the groups in the state file, so an older server still reads it). Programs to
  start again in a closed window wait until it is reopened.
- Logs: a server can keep, per session, a `commands.log` with one record per command (who ran it, the command, its
  output and exit status) and `raw/` with everything each pane printed, masked before anything is written, folders
  0700 and files 0600. `log` turns it on for `main` and is on for Light instances; `log_folder`, `log_file_mib` and
  `log_keep_days` are shared. Files move aside at the size limit and nothing is deleted unless `log_keep_days` says
  so; below 1 GiB free logging pauses (docs/sessions.md, "Logs"). An update of the server goes on writing in the same
  folders, and a runner session stays one (handover state format 6).
- `boltty-cli run SESSION [--new] -- COMMAND` (or `-` for a bash script on standard input) runs a command in a runner
  session, a session with no shell, and waits for it: masked output on standard output, the command's exit status as
  its own, `-t` to stop waiting, `--no-wait` and `--result`. Runs in one session wait their turn; a shell session is
  never touched (docs/cli.md, "run").
- A run gets `TERM=dumb` and `PAGER`, `GIT_PAGER`, `MANPAGER`, `SYSTEMD_PAGER` and `GH_PAGER` set to `cat`, so `git log`
  or `man` in a run prints everything and returns instead of waiting in a pager for keys that never come; `run --tty`
  keeps the full terminal. When `-t` stops waiting, its note shows the run's last line so far.
- Light servers: a Light instance offers agents nothing. Its hello says `profile: "light"` with no capabilities, every
  agent request and the owner's AI help and agent starts are refused with the reason and how to change it, and AI
  features stay off whatever a window asks. Sessions, `run`, logs and updates work as on Full. `profile_set` (and
  `boltty-cli instance profile`) switches a running server at once: to Light it ends ACP agents, agent access and AI
  streams and keeps the shells. A Light server takes 8 agent connections at once, a Full one 32 (docs/sessions.md,
  "Full and Light"). `main` can be Light too, through the top-level `profile` key (Full by default).
- `driven_from`: a program in a live pane of an instance listed there may run the session commands on this one,
  `run` included, without the owner token, and nothing else; it may start the server when it is stopped
  (docs/sessions.md, "Driving one server from another").
- Windows that own their tabs. Each window shows only its own tabs (Ctrl+1 to 9, Ctrl+Tab and the side tabs act on
  them, and folding a project in one window leaves it open in another). New window (`Ctrl+Shift+N`, the app menu)
  opens one on the same server, and in a remote window on the same host. A tab's menu, the side tab menu and the
  palette move a tab to a new window or to another open one; Merge all windows brings every other window's tabs here.
  Closing a window keeps its tabs as a closed window with its shells running: Reopen closed window… lists them,
  brings one back, or ends its shells after asking. Starting Boltty with no window open brings back the windows that
  were open when the last one closed. The project switcher lists the other windows' projects and moves one here.
  Settings > Sessions has "Windows show" (Own tabs or Every tab, as before) and "Reopen windows at start". On a
  session server older than 2.5 the move, merge and reopen entries are greyed with the reason.
- Settings > Servers, also "Servers…" in the app menu and the palette: one card per server instance, `main` first,
  with its profile, state and panes, and Open window, Start, Stop, Restart, Update, Reset… and Remove…; opened, a
  card sets its profile, Start with login, logs, Terminals at most and who may drive it. Add a server asks a name and
  a profile, Light first. Stop, Reset… and Remove… ask first, and so does Full to Light while agents run in Blocks.
- `boltty --instance NAME` opens a window for that server instance, titled `NAME · Boltty` with a chip in the title
  bar (`NAME · Light` on a Light server). On a Light server the window greys Ask, Agent, the help panel, Agent access,
  the Agents tool, the agent picker and the agents' palette rows with "Off on the Light server NAME", shows no AI
  features card, and Settings > Agents and AI help say so with Open Servers.

### Changed

- Restart session server (palette and app menu) keeps the shells, as `server restart` does, and asks nothing; the new
  Reset session server… ends them and starts the server afresh, after asking. The window's notice about a server of
  another build says which one updates it.
- A window started inside a Boltty pane does not open: it says on stderr that it cannot open inside a pane, names the
  session server, and how to open Boltty instead.

- `boltty-cli server restart` keeps the shells: the installed build takes over the running server in its own process,
  as `update-server` does, and it prints how many shells kept running. When the handover is refused (a coding agent
  mid-turn in Blocks view, or `keep_shells_on_upgrade` off) it changes nothing and names `server reset` or
  `--end-shells`; it never ends the shells on its own. The handover state now names the server's instance (format 5).

### Fixed

- A tab or project dragged in the side tabs of a window that never had the keyboard (a seat with a pointer only) is
  no longer cancelled as soon as it moves; a drag still ends when its window loses the keyboard.
- A tab moved to another window, or merged into it, goes after that window's last tab, so the window shows it last.
- A window counts as focused when it puts its focus in one of its tabs, not when it reads them: a new tab made outside
  every window joins the window used last, not the one that last asked for its tabs.
- A window's title names a tab's project even when its shell has not reported its folder, and a tab outside a
  repository gives its own name, or its folder's, instead of its pane id.
- A window whose group was removed (its last tab moved to another window, merged, ended) gets an empty view marked
  `window_gone` instead of every tab, so it closes, and a hello naming the removed group is told it is gone.
- A connection to the session server knows at once when the server ends it (an update, a restart, a stop), instead of
  when its next request fails, so a client can reconnect without waiting for a request to time out.
- After an update or restart of the session server that keeps the shells, or a broken connection to it, the window
  reconnects as the same client: it keeps its own current tab, focus and detached sessions, and counts again as showing
  its tabs. Before, it came back as an unnamed client and lost them.
- Typing during that reconnect is not lost and never runs by itself: a line sent from the input bar while the
  connection is down stays in the bar with a note, for Enter to send again, and keys typed straight into a program
  are held and sent once, in order, when the window is back (at most 4 KiB and 1 s; past that they are dropped and
  the pane says how many). The window now reconnects as soon as the connection closes, and links its panes again
  without holding up drawing.
- After an update the window is back about a millisecond after the server answers, with 1 tab or 20: the whole
  reconnect (the new connection, its name, the shown tab's sizes and connections) runs off the window's thread, which
  takes the result once, and the hidden tabs' connections follow a moment later, all opened together. Panes show no
  "Connection closed" notice for the moment the connection is down.
- Menus and dialogs with the keyboard: Enter on a menu row reached with Tab fires that row, Escape gives the keyboard
  back to the control that opened the menu, and the end-shells question and the closed windows list take Tab, the
  arrows, Enter and Space.
- After `update-server` or `server restart` the new server answers its first client within a few milliseconds instead
  of about 20 ms more for each tab running a program. Finding a pane's processes reads only that pane's own process
  tree instead of every process on the machine, which also makes the regular save of what a restart brings back
  cheaper; the save that follows a handover runs once the server is serving; and a connection is taken the moment it
  arrives instead of at the next 10 ms look.
- A window with many tabs relinks faster after an update or restart: the session server checks new connections side by
  side, in each connection's own thread and sharing the panes' registry instead of taking turns at it, so the two
  connections per pane a window opens no longer wait for each other (with 20 tabs, from about 11 ms to under 9 ms).
  An update also starts the new build once instead of twice to check it, and notices sooner that the check is done.

### Security

- A program in a pane of another Boltty session server is no longer the owner of this one. Before, a program
  running under a second server (started with `--socket`) could read this server's owner token and authenticate
  with it, then stop the server or drive every pane. The owner check now refuses any client with another session
  server above it, also after `setsid` and a double fork and through a `boltty-server --stdio` bridge started there.
  Programs started outside every session server (another terminal, an ssh login, a systemd unit) are the owner as
  before.
- A program that left a pane of a session server and outlived that server is no longer accepted as the owner of
  another one. A server under a systemd unit of its own marks the unit's cgroup, which such a program stays in; any
  other server runs below a small `boltty-server --reaper` process that holds such programs until the last one
  ends. The programs themselves keep running, as before (docs/sessions.md). An update that ends the shells starts the
  new build in the same process, under the same reaper, so the server keeps its pid.
- A request whose JSON nests a crafted raw value hundreds of levels deep no longer overflows the session server's
  stack and ends it: serde_json 1.0.157 keeps its nesting limit for that input too (RUSTSEC-2026-0650), and with it
  RUSTSEC-2026-0649 and 0659 are fixed. url 2.5.9 (RUSTSEC-2026-0592) and webpki-root-certs 1.0.12, which no longer
  trusts the distrusted emSign intermediates (RUSTSEC-2026-0383), are updated too, and serde, async-executor and
  pin-project-lite move off yanked versions.

## 2.4.1 - 2026-12-16

### Changed

- The documentation was checked page by page against the code and brought up to 2.4: Classic panes, the help
  window, motion and smooth scrolling where they belong; the agent API's newer requests and fields; `boltty-cli
  close`, `switch` and `access`; Settings rows that were missing; and stale examples (JSON where the config is XML,
  an old schema version, `boltty mcp` for `boltty-cli mcp`) fixed. Saved history now has its own page on the site.

### Fixed

- `boltty-cli mcp --help` prints the `mcp` line, as every other command's help does, instead of the whole usage text.
- `close`, `switch` and `access` are in the help: each has its line in the session commands' usage
  (`boltty-cli new --help`), and `boltty-cli --help` names them with the other session commands. docs/cli.md lists
  them too.
- Settings > Terminal lists the colour schemes imported with `boltty-cli import-colors` (by name, after "Follow the
  window theme" and before the built-in ones), as the command says it does; it used to list only the built-in
  schemes. A scheme imported while Settings is open shows there without reopening it.
- Without a system keyring, Settings > Accounts & models says the Anthropic, ChatGPT and xAI sign-ins are off, not
  only the ChatGPT one.
- Settings > AI help's Preview shows Ask's or the default prompt again for Ask and Global after the Help panel button
  was pressed; it used to keep showing the help panel's prompt.

## 2.4.0 - 2026-12-16

### Added

- Classic panes: each terminal pane has a Classic switch beside Agent access (also "Classic mode" in the pane's menu
  and "Pane Classic mode" in the palette). On, the pane's editing line goes and keys go straight to the shell, which
  shows its own prompt, live and without restarting the shell or the server; a slim row with the folder, the branch
  and the two switches stays under the pane. A Classic pane has no agent support: its agent access is turned off and
  kept off, and Ask, Agent mode and starting an agent are greyed there with the reason. Off, the editing line comes
  back and agent access stays off until turned on. New panes start Classic while `command_input` is `classic`, and a
  pane's Classic state survives a window restart and a restore after a server restart (docs/terminal.md, "Classic
  panes"). The session server's `pane_classic` request sets and reads a pane's own mode (docs/agent-api.md).
- The help panel can open in its own window: "Open in its own window" in the panel's header and in the palette moves
  it out of its column into a separate window with the same conversation, live both ways, and "Put back" docks it
  again. Ctrl+Shift+H brings the window to the front; closing it loses nothing. The window follows the main window's
  theme, Corner roundness and Animations setting, and remembers its size (docs/ai-features.md).
- Smooth scrolling (Settings > General, `smooth_scrolling`, on by default): a wheel notch glides Settings, the side
  tabs and the editor to where it used to jump, in 160 ms on the window's one curve, and Page Up and Page Down glide
  the editor the same way. The terminal's history scrolls by pixels and settles on the same whole line as before, so
  selection, links and copy see the same rows. A touchpad scrolls by its own pixels and stays direct; in the
  terminal it settles on a whole line once it rests. Output arriving at the bottom never glides. With Animations
  off, or in a window without the focus, every scroll jumps as before (docs/settings.md, "General").

### Changed

- The chips under a pane have no border and no fill, only a plate under the pointer, and the Agent access switch sits
  outside them, beside the new Classic switch; a window-wide `command_input` of `classic` now keeps this slim row
  under each pane. In a narrow pane the folder, branch and program chips shorten with "…" first, and the switches
  keep their words.
- Builds cleanly with Rust 1.100, which renamed the atomic `fetch_update` to `try_update`: the four calls in the
  session server's image and platform code use the new name.
- Switches slide: the knob eases to its new place over 160 ms on the window's one curve and the track's colour blends
  with it, while the setting itself changes at once. A click during the slide turns it back from where the knob is
  drawn. With Animations off, or in a window without the focus, the switch is drawn final at once, and a finished
  slide draws no more frames (docs/settings.md, "General"). A switch's track no longer fades in under the pointer:
  it keeps one look in every state, as the design rulebook says.
- The rest of the window moves the same way (docs/settings.md, "General"): a segmented switcher's selected plate
  slides; a theme card's check fades; a text field's focus ring and border fade in, also after a click; the command
  input's and the editor's caret glide to a new place after a jump, and the input's caret blink fades instead of
  cutting; menus and the palette fade in from 4 px and fade out in 100 ms; Settings and the close question fade in
  with the dimmed window while the panel rises 4 px, and Settings fades out; side tabs projects and Files folders
  slide open (projects shut too) while the chevron turns; the AI features card and the status line's notices slide
  up 8 px as they fade in, and the card fades out; the tools panel and the help panel slide in over the panes, which
  are laid out again once, when the slide ends; list rows and tabs fade their hover fill in, as buttons did.
- The status line has one agent item instead of two that disagreed ("0 agents" beside "Agents: 1 working"): the
  panes' agents that need you and work, then how many agent programs have access to the socket, as in
  `Agents: 1 working · 0 with access`. With AI features off there is none.
- Theme card names take one line in a slightly smaller size, so every card of a set is as tall as the others; a
  name too long for its card ends in "…" and shows whole under the pointer.
- Accounts & models: a provider's key field sits under its description at the card's full width, with **Show** and
  **Save key** at its end; the separate "Store the key" row is gone. A card's header folds with a chevron instead of
  a **Hide** button. A system prompt box starts four lines high with a placeholder saying what goes there, and
  grows with its text up to six lines.
- Blocks' tool rows are quieter: an icon for each kind of tool, the verb muted, the target in the terminal font, and
  a hairline between rows instead of a box around each.
- The Blocks message field is one field, without a second ring around it, and it steps aside while the compose box
  is open under the pane, which sends to the same agent.
- The agent strip's Compose button is as high as the Blocks | Terminal switch, and "Needs you" is a small chip.
- The Changes tool draws each file's status letter and its +N and −N counts in the editor gutter's added, removed
  and changed colours.
- In a narrow editor the review bar's position words shrink to their numbers first ("1 · 1", the full words on
  hover), then its sentence ends at a whole word with "…"; the buttons keep their labels.
- The editor's tabs share one shape; the active tab is marked by its plate alone.
- A finished block's duration in the meta row reads "took 3 ms" instead of a lone "3 ms".

### Fixed

- A session server that stopped answering froze the window for 10 s when you closed a pane, and then dropped its
  connection: Ctrl+Shift+W first asked the server for the window's tabs on the window's own thread. It now asks on
  a lane of its own and waits at most 200 ms, then goes by the window's own copy, so the close question ("the
  server did not answer") shows at once. A key right after a pane's `boltty-cli switch` still lands in the tab it
  switched to.
- A tab whose command finished while it was not shown now needs you, as a bell does, until the tab is shown; a
  failed or done row keeps its own mark and counts in the project's needs-you number (docs/projects.md, "Needs
  you").
- Busy panes in other tabs no longer make the window draw: a pane that is not shown takes in its new screen without
  asking for a frame, and draws it at once when its tab is shown. With eight hidden tabs printing, the window drew
  about two frames a second that changed nothing, each one in the way of a key.
- The once-a-second status check no longer draws a frame when a side-tab row would look the same: a tab whose
  program switches back and forth (a build loop, an agent running its tools) made the window draw about once a second
  with nothing new on screen.
- The help window no longer draws a frame whenever the main window changes (a command's output, its input, its
  status line): it draws from a copy of what the panel shows, read after each change of the main window, and draws
  again only when that copy changed.
- With many panes, each pane without an agent asked the session server for events in a loop while other panes
  printed, hundreds of requests a second per pane: its wait for an agent to start woke at once whenever other panes'
  output passed through the server's event list. A wait for one pane's events, or for some kinds, now sleeps through other panes' output, so
  an idle pane asks the server about once in 30 s; an agent starting in it is still seen at once.

## 2.3.0 - 2026-12-10

### Added

- The settings for sign-in, system prompts and conversations (docs/config.md, "AI help"): models are named
  `[auth]/provider/model` (`key/anthropic/<model>`, `signin/xai/<model>`, `local/<model>`), and names Boltty wrote
  before are rewritten once; a global, per provider, per model, Ask and help panel prompt, each adding to or
  replacing the ones above, on top of Boltty's own editable default prompt; a model's tools switch and context
  window; and the keys for tool turns, compaction, retries and how long conversations are kept. The rows that use
  them come with the features.
- A documentation page, [Sessions and remote machines](docs/sessions.md): the session server, sessions used like
  tmux, updates and restore, and running the server on another machine.
- The README's section on your own models covers sign-ins, model names, the system prompts, the context window,
  compaction and saved conversations, with a new picture of an open Anthropic card.
- The README opens with a section on the session server: shells that outlive the window, updates and reboots,
  sessions used like tmux, and a server on another machine, each with its command.
- The session server signs in to Anthropic and xAI itself, for Ask and the help panel only: Anthropic through the
  browser (or a pasted code), xAI with a code entered on its page. The tokens stay in the system keyring, are
  refreshed five minutes before they expire and are masked like keys. A model reached through a sign-in is sent to
  the provider's API with its token; xAI's 403 for an account it does not let sign in says so and points to the key.
- Ask and the help panel use the providers the way they are meant to be used: prompt caching (Anthropic's
  `cache_control`, xAI's `prompt_cache_key`) over a conversation that is only ever appended to, the model's real
  context window (detected at Test, or set per model), compaction into a structured summary instead of dropping old
  turns (Auto-compact, Compact now, after an idle), retries that follow the provider's `retry-after`, and four
  read-only tools: propose a command, read the screen, read a block, get the folder. Nothing they do runs anything.
- Ask and the help panel keep each pane's conversation across a restart of the session server and a reboot: it is
  saved masked, one private file per conversation, and comes back with the pane the restore brings back. Closing
  the pane deletes it; conversations unused for 30 days, or past 64 MiB in all, are removed oldest first.
- Settings shows all of it. On **Accounts & models**, the Anthropic and xAI cards offer a sign-in and a key side
  by side, models are listed by their full names, and Test reads the provider's model list once and shows each
  model's context window, which can be changed there; Preview shows the whole prompt a model gets. **AI help** holds
  the global, Ask and help panel prompts and Auto-compact, and the help panel has Compact now.

### Fixed

- On Accounts & models, a provider's API key field next to its long description was drawn a few pixels wide, with
  no room to see what was pasted. A field there now keeps a usable width and moves under its words when the row is
  too narrow.
- A field Boltty does not read in an agent tool's entry (`agents`) made the window refuse the whole config file and
  start with the defaults. The field is now ignored and named in the unknown-settings notice, and the tool and the
  rest of the file apply. A tool without a name or command is still an error.
- The command line page said your own **Pass copies to the outer terminal** decides over `boltty-cli connect`; the
  host's does. The configuration page left `[` out of the fewer keys after the prefix.
- A remote window's "There is no boltty-server" dialog showed install commands that could not work: a `.tar.gz` no
  release ships and a user unit the static archive does not have. It now shows the steps of
  [Install it there](docs/sessions.md#install-it-there) with the release's own download links; a development build
  names the release it builds on.

### Removed

- The AI help settings **Earlier messages** (`ai_history_turns`) and **Earlier messages size** (`ai_history_kib`) are
  gone: the whole conversation now goes with each question until it is compacted. A config file that holds them
  loses them quietly when Boltty starts.

## 2.2.1 - 2026-12-08

### Added

- `CONTRIBUTING.md`: what a pull request needs (one change, a check that proves it, real results, a signed-off
  commit), rules for contributions made with AI tools, and the licence of contributions; a pull request template
  asks for the same. The README's licence section says contributions are dual licensed under MIT and Apache-2.0.

### Changed

- The README's turning bolt has line-drawn edges around moving hex digits, is a quarter taller and sits on a card
  of its own: light blue-grey in the light theme, dark in the dark one.
- The README covers what 2.1 and 2.2 brought: sessions (attach, connect, restore after a reboot, update-server), copy
  mode, extended keys, code folding with the breadcrumb and Go to symbol, hiding the editor, dragging tabs and projects,
  Accounts & models, static server builds and the lighter session server. Its release badge says the latest release.
- The README links to the documentation at https://boltty.org.
- NOTICE credits gpui-ce, the library the window is built on.
- The README no longer names the libraries Boltty is built on above its licence section; NOTICE credits them.
- The README's demo and screenshots are retaken from the 2.2 window; pictures of Settings > Sessions and Settings >
  Accounts & models replace the one of Settings > Appearance.

### Fixed

- Moving the focus between two splits of one tab (Ctrl+Alt+arrows) no longer shows the tab under Other, without its
  branch, for up to a second: each look now reads every pane of a split tab, not only the focused one, and panes in
  the same folder share one read of the disk.
- The README said a plain click opens a `path:line` (it is Ctrl+click), counted 25 highlighted languages (26) and
  named the removed window as the user of DejaVu Sans Mono.

## 2.2.0 - 2026-12-07

### Added

- Copy mode in the window: Ctrl+Shift+X (or the palette's Copy mode) moves a cursor over the focused pane's output
  with the keyboard, selects and copies, with a `COPY` tag and a line under the pane; Settings > Terminal has
  **Keyboard copy mode** (`window_copy_mode`) and **Copy mode keys** (`copy_keys`).
- Copy mode in a terminal attached with `boltty-cli attach`: the prefix, then `[`, moves a cursor over the pane's
  history and screen with vi keys (or emacs keys with `copy_keys`), selects characters, lines or a rectangle, searches,
  and copies to your terminal's clipboard. Nothing typed reaches the program, new output leaves the view where it is,
  and no other client's view moves. The session server answers a new owner request, `rows`, with masked rows of a
  pane's history by line number.
- Extended keys: a program in a pane that asks for Kitty's keyboard protocol (flags 1 and 8) or xterm's
  modifyOtherKeys gets Shift+Enter, Ctrl+Enter, Alt+Enter, Esc and Ctrl+I as keys of their own, so coding agents can
  take Shift+Enter for a new line without tmux. Settings > Terminal, **Extended keys** (`extended_keys`, on); new
  terminals take a change, and an open terminal keeps its keys across a session server update.
- The editor folds code: a chevron on each block's first line, Ctrl+Shift+[ and ] for the block at the caret,
  Ctrl+K Ctrl+0 and Ctrl+K Ctrl+J for all, and a folded block shows `⋯` and its closing line. The breadcrumb shows the
  symbols around the caret, and Ctrl+Shift+. (or a click on one) opens Go to symbol, the file's outline filtered as you
  type. Both come from the syntax tree.

### Changed

- A session started by a command in a pane keeps saying which pane started it across a session server update. The
  server's state format is now version 2, and a build reads every version back to the oldest it keeps (version 1,
  2.1.0), so a 2.1.0 server updates to this build keeping its shells.
- A window asks the session server much less while a pane floods it with output. A shown pane waits 4 ms and
  asks once for the newest change, where it used to ask up to 100 times in those 4 ms. A pane on a hidden tab sleeps
  up to 250 ms between change notices, where it used to ask nonstop, and its tab still shows its current screen at
  once when you switch to it.
- The session server reads each pane's output once instead of twice: shell marks, images and directory reports are
  taken from the screen's own parse, at the point in the output where they occur, instead of from a second parser
  run over the same bytes. The server's state format is now version 3; a build reads versions 1 to 3, so a 2.1.0 or
  earlier 2.2 server updates to this build keeping its shells.
- The session server no longer keeps a second, masked copy of every pane's screen and history for agents' command
  blocks: a block is masked when it is read instead, and a block still running, or cut at its 1 MiB limit, holds
  back a secret that may go on past its end. This also saves a copy of each pane's history in memory. The server's
  state format is now version 4; a build reads versions 1 to 4.
- A command block's command no longer loses its last letter to a star (`ls --colo*`): the command is kept as typed
  and masked whole when it is read, as its output is, instead of being masked off the screen as unfinished text,
  which held back the end of its last word.
- Panes reach the window in a compact form: each row is its text plus runs of cells that look alike, with each look
  listed once, instead of one JSON object per cell. A full 160 by 45 screen shrinks from about 800 KB to a few
  kilobytes, and the session server and the window spend far less time writing and reading it. A window and a
  server agree on it through `hello` (`rows_formats`), so an older window, an older server and a remote host keep
  working as before; `docs/agent-api.md` describes `rows_format`.
- Masking a pane's output costs far less on long unbroken words (a line of x's, base64, hex): a byte that could begin
  a secret is let through as soon as the output in hand rules every secret out, instead of being held and compared
  with every pattern again one byte at a time. A flood of 79-character words now costs the masker about 7 ms per MiB
  instead of about 130 ms; what it masks is exactly as before. `masker-speed-gate` (in `boltty-mask`) checks both.
- The faults the gates plant for compact rows (`always-runs`, `skip-row-checks`) are read in the shared API client,
  so `boltty-cli attach` and `boltty-cli connect HOST` are checked with them too, not only the window.
- The final gate run takes a boltty-server from before the compact snapshot rows
  (`BOLTTY_FINAL_OLD_BOLTTY_SERVER`) for the ssh transport's mixed-version check.

## 2.1.0 - 2026-12-06

### Breaking changes

- Boltty is now three programs with a package each: `boltty` (the window), `boltty-cli` (every command) and
  `boltty-server` (the session server). `boltty-gui` and `boltty-gpui` are gone.
- Commands moved to `boltty-cli`: `history`, `mcp`, `hook ask`, `agent`, `edit`, `server status|stop|restart`,
  `import-colors`, `terminal-colors`, `--print-defaults` and `+logo`. `boltty --server` and `--headless` are now
  `boltty-server`. Change agent hooks, agent configs, launchers and scripts that name the old commands, for example
  `boltty-gui hook ask` to `boltty-cli hook ask` and `boltty-gui mcp` to `boltty-cli mcp`.
- The old window is removed, and with it `boltty attach HOST`: another machine is now reached with
  `boltty-cli connect HOST` or Connect to host… in the window.

### Added

- Settings > Accounts & models: a card per provider (Anthropic, OpenAI, xAI, Google) and one for local endpoints. A
  provider's key goes into the system keyring once, for every model of that provider; Test asks the provider for its
  models, and each model has a switch for Boltty's lists. Local endpoints (LM Studio, Ollama, others) take an
  optional token. OpenAI's card offers Continue with ChatGPT, so a ChatGPT Plus or Pro plan answers Ask and the help
  panel; coding agents, `boltty mcp` and the socket API never get the sign-in. Opening the page sends nothing. The
  page is in the palette and the app menu as "Accounts & models…". New key `ai_endpoints`; `ai_models` entries may
  have the protocol `responses` with `auth` chatgpt.
- `boltty-cli connect HOST SESSION` with no display attaches the session on HOST in this terminal, as
  `boltty-cli attach` does on the host, over one ssh connection. ssh signs in before the terminal is taken over, a lost
  connection ends with `[lost the connection to HOST]` and leaves the shells running, and a server older than 2.1.0 is
  refused. It used to print how to attach on the host instead.
- `scripts/build-programs.sh --release --static` builds `boltty-server` and `boltty-cli` as static programs for
  x86_64 Linux (musl), with no shared library needed, for a VPS or any distribution; the bundled SQLite replaces the
  system one in that build. `scripts/one-boltty/gate_static.py` checks them: no loader or library asked for, they run
  (`--help`, `--stdio --lanes`, a server answering hello), no build-machine paths and no debug information.
- In the side tabs, drag a tab's row to move it within its project, or a project's header to move the whole project.
  A line shows where it will land, a card with its name follows the pointer, and Esc cancels. A tab never leaves its
  project, Other stays last, and the order is the session server's, so every window shows it and it survives a
  restart.
- Ctrl+Shift+PageUp and PageDown move the tab, or the project whose header has the keyboard, one place. While the side
  tabs are on, a program in a pane no longer gets these two keys. The palette has Move tab up and down and Move
  project up and down.
- Ctrl+Shift+W in an editor pane, the x at the right end of its tab bar and Hide editor in the palette hide the editor
  pane at once and ask nothing, also with unsaved files: its tabs, unsaved edits, cursors and scroll stay. It comes
  back as it was when a file opens, from Show editor in the palette and from a title-bar button that shows only while a
  hidden editor waits. Closing the window or the last terminal still asks about a hidden editor's unsaved files.
- A project's header in the side tabs takes the keyboard like a tab's row: Up from its first row reaches it, and Enter
  or Space folds it.
- Sessions, the first part of Boltty's own replacement for tmux. Every tab is a session with a name of its own
  (names are unique; a rename to a taken name is refused). Each window keeps its own view of the server, so two windows
  can show different sessions; a session shown in two windows has one size, following the window that typed last (or
  the smallest or largest, a setting), and each shows a note when its pane is sized by another. A side tab's menu has
  Copy attach command and Detach other clients, and a window whose session was taken elsewhere shows Detached with
  Show here. The new Settings > Sessions page holds the choices; the limit of 64 terminals becomes the setting
  max_terminals (128 by default) and a terminal's history length the setting scrollback_lines (10,000). The session
  server saves and restores its own layout, with names, when Restore layout is on.
- `boltty-cli attach NAME` shows a session in any terminal, as `tmux attach` does: one pane at a time, with a status
  line (top or bottom), the prefix Ctrl+Space (`attach_prefix`) and tmux's keys after it, a detach key, a picker of
  sessions when no name is given and of panes in a split, and `-d` to detach the session's other clients. Only
  attach writes to the terminal, every way out puts the terminal back, and a slow terminal skips frames instead of
  making the server queue them. Inside a Boltty pane it switches the window instead of nesting. A program's copy
  reaches the outer terminal's clipboard only with `attach_forward_clipboard` on, and a file edit that turns it on
  waits for a yes in the window. `boltty-cli new` attaches to the new session when run in a terminal. Settings >
  Sessions has the "Attached terminals" group.
- Session commands, as in tmux: `boltty-cli new`, `has`, `ls`, `rename`, `kill`, `detach`, `send`, `capture` and
  `wait`. Inside a Boltty pane the same commands are not the owner's: listing, starting, switching, renaming the
  pane's own session and detaching its window work without asking, and anything more asks on a card under the pane
  (Don't allow first, no answer in 60 s is no). A program that leaves its pane loses those rights. The setting
  pane_commands (Commands typed in a pane, on Settings > Sessions) sets how much is allowed, and a looser value
  written into the settings file waits for a yes in the window.
- Restore after a restart. Processes cannot outlive a reboot, so the session server keeps what it can bring back: every
  tab and split in its folder, with its name, and the last 2,000 lines of each pane's output, masked before they are
  written. After a reboot or a crash the panes come back with new shells, their saved output dimmed above a line
  "Restored after restart · saved today 14:32". Programs you list in Settings > Sessions, "Programs to start again",
  are typed again in a pane that was running exactly one of them, and an agent whose Settings row has a "Resume
  command" gets that command typed; nothing else is ever run. They start when you first connect (or, a setting, as the
  server starts). A pane whose folder is gone opens in your home folder, starts nothing, and says why. An agent shown
  in Blocks comes back as a shell with the conversation's text. New keys: `restore_scrollback_lines`,
  `restore_save_seconds`, `restore_programs`, `restore_when` and `resume_command` in each `agents` entry.
- `boltty-cli update-server` moves a running session server to the build installed now without ending anything: the
  server replaces itself in its own process, so its shells, the programs in them, their screens and history stay, and
  windows reconnect by themselves. The new build checks first that it can read the old one's state and refuses the
  update otherwise. The window offers the same update when its server is an older build. The setting
  keep_shells_on_upgrade (on by default) decides whether an update may end shells without `--end-shells`.
- A window for another machine's session server, over the system's `ssh`: `boltty-cli connect HOST [SESSION]`,
  `boltty --connect HOST` or Connect to host… in the palette and the app menu (no default shortcut). Each connection
  opens a new window whose title bar and side tabs name the host. ssh's questions appear in Boltty's own dialogs,
  with what you type hidden until you press Show. Files, Changes, Ask and the help panel are greyed with the reason.
  While the link is down the panes stay, dimmed, and Boltty retries after 1, 2, 4 and 8 seconds, then every 30.
  Closing the window just disconnects, and Stop server on HOST asks first with Keep running as the default. A
  server too new for this window, or one that lacks features, says so. Without a display, `connect HOST` prints the
  server's version, pid and pane count. One ssh connection carries every connection to that server, and your ssh
  config decides user, port, keys and jumps.
- The session server can run as the systemd user unit `boltty-server.service` (switched off in the packages). While
  the unit is enabled, a window or `boltty-cli server restart` that finds no server starts the unit; a server run by
  it is stopped and restarted through systemctl, and `boltty-cli server status` says `Run by boltty-server.service.`

### Changed

- Settings > AI help keeps the choice of models for Ask and the help panel and what is sent; the models themselves,
  their keys and sign-ins are on Accounts & models, and the messages that pointed to "Settings > AI help" for a key
  now point there. A key that a model stored before keeps working.
- The user documentation is rewritten to be the website's one source: `docs/` now holds getting-started, install, the
  terminal (sessions, attach, connect, restore, update-server), shortcuts, settings, configuration (every `attach_*`
  key), the command line (attach, connect, update-server and the session commands), the editor, projects, secrets,
  AI features, agents in panes, themes and troubleshooting. The pages that described the old window's sizes and
  scrollbar are gone, and the font, cursor and colour facts follow the code.
- Restore layout moved from Settings > General to the new "After a restart" group on Settings > Sessions. The session
  server alone keeps the layout now, in Boltty's state folder; the window's old `layout.json` is read once, by the
  server on the default socket, and then removed.
- `boltty-cli` and `boltty-server` need no graphics libraries, so a machine without a desktop can install them alone.
- A window starts the `boltty-server` installed beside it.
- The Arch packages ship a systemd user unit, `boltty-server.service`, switched off, and a man page for each program.
- The window warns that its session server is another build when that server is not the `boltty-server` installed
  beside it (before, when it was not the window's own file).
- `cargo clippy --workspace --all-targets -- -D warnings` is clean: the test modules of `boltty-git` and `boltty-core`'s
  Linux platform file moved to the end of their files, with no change to any code or test.
- `scripts/gate-final.sh` runs the 2.1 gates: part 1 (`one-boltty`), sessions (`sessions-p1`, `sessions-p2a`,
  `sessions-p2b`), the handover, restore, the ssh transport, the remote window, the server's SIGTERM check, dragging in
  the side tabs and the three Accounts & models gates. `--dry-run` lists every step with what it would run and each
  planted fault with the checks it is run for, and makes nothing. A planted fault of a gate that takes `--only` now runs
  only the checks it must fail, and every gate runs under the gate lock with `BOLTTY_GATE_LOCK_HELD=1`, so a gate that
  takes that lock itself no longer waits for its caller. `scripts/one-boltty/gate_final_steps.py` checks the list, the
  dry run and the fault runs.

### Fixed

- `scripts/build-programs.sh` takes the build lock for the whole build and, for a release build, first cleans the
  release build of every workspace crate: checkouts building into one target folder name a crate's output the same, so
  a crate last built from another checkout could count as up to date and a program held that checkout's code.
  `scripts/one-boltty/gate_build_isolation.py` builds two checkouts one after the other and expects each program to
  hold its own checkout's text.
- Release builds no longer carry the builder's paths: `scripts/build-programs.sh --release` and both Arch packages map
  the cargo home to `/cargo`, the source folder to `/boltty` and a target folder outside it to `/target`, for the Rust
  code (`--remap-path-prefix`) and the C code some crates compile (`-ffile-prefix-map`), so a binary can be published.
  `scripts/one-boltty/gate_release_paths.py` scans the three programs for the home folder, the user name, the source
  and cargo paths and expects none.
- `--help` and `-h` work on every `boltty-cli` command (`history --help` and `server stop --help` were refused, others
  tried to run), and each prints its usage on standard output and exits 0.
- Stopping the session server while a window was connected could take up to 30 seconds: a window's waits for
  changes and events missed the stop. The server now ends within a fraction of a second.
- The window tells the session server which pane has the keyboard, and that it has none while another window is in
  front, so a finished command notifies only for a pane you are not looking at.
- A config file that still held a setting Boltty had removed itself (the start-up greeting's switch and its paint
  colour) showed a red "Unknown setting" notice asking you to take it out. Boltty now says nothing and takes it out of
  the file itself, leaving every other byte as it was. Your own theme files are cleaned of the removed colour the same
  way. Misspelt names are still named, and stay in the file.
- A config file you may not read no longer stops Boltty from starting: it starts with the defaults, as with a broken
  file.

## 2.0.3 - 2026-12-05

### Changed

- GitHub's language bar counts Boltty itself: the gate scripts in scripts/ and the test fixtures in tests/ are left
  out of it, so a project that is mostly Rust no longer shows as a third Python.

## 2.0.2 - 2026-12-05

### Added

- `boltty-gui server status`, `server stop` and `server restart`: the session server's version, pid and pane count;
  stopping it (every shell and agent ends at once) and waiting until it is gone; and starting a new one from the
  installed program, which is how a server gets an upgrade. Only the server's owner may stop it, through the socket
  API's new owner-only `server_stop`.
- "Restart session server" and "Stop session server" in the command palette and the app menu. Both ask first
  ("This ends N shells and agents."), and Enter and Escape keep. After a restart the window is on the new server with
  one new tab.
- Open windows follow their session server: when it stops they say so, and when a new one starts they connect to it,
  open a new tab and say so. The locked AI features switch and the notice about an older session server name the
  command that restarts the server.

## 2.0.1 - 2026-12-05

### Changed

- Boltty's home is now https://github.com/servorra/boltty: the packages, the AppStream metainfo, the man page and the
  terminal crates point there, and the Arch and Fedora packages fetch their source from GitHub's release archives.
- The README opens with a turning 3D bolt drawn in ASCII characters (a still one when the system asks for less
  motion), a short demo and new screenshots, and the pictures live in docs/media.

## 2.0.0 - 2026-12-05

Boltty 2.0.0 is the new window, built on gpui-ce. I made it for working beside coding agents. They run in panes, and
an agent that speaks the Agent Client Protocol is drawn as blocks. Side tabs group my terminals by project. There is a
code editor with language servers, and a Changes tool that shows what differs from the last commit. Ask and the help
panel use a model you choose, and nothing runs until you press Enter. Long prompts go in the compose box. There are 18
themes, you can add your own, and on Omarchy the window can follow Omarchy's theme. It is built and packaged for Arch
Linux (Omarchy) first.

### Added

- Blocks, the agent view for agents with the Agent Client Protocol: the pane draws the agent's turn as rows (your
  prompts, its text, a 30 px row per tool that opens to its output, a card per file edit with its diff, a card per
  permission request with a button per option) with a multi-line prompt box under them, and a strip with the Blocks |
  Terminal switch over the pane. Only a card's own button answers; a prompt sent during a turn waits for the turn's
  end.
- The Terminal side of Blocks lets you select the transcript with the mouse and copy it with Ctrl+Shift+C, or take all
  of it with Copy all. An open tool row shows the tool's output in the terminal font, masked like everything else an
  agent shows, at most 200 lines with "Show N more lines" under them.
- Agent mode of the input under a pane: the Agent half of the Shell | Agent switch makes the input take an agent's
  task, with the agent as a chip; Enter starts it in this pane with the text as its first prompt, Alt+Enter in a
  split. An agent tool may have an `acp_command`, and such a tool starts in Blocks, from the input or the picker.
- The terminal fallback of the agent view, for agent tools without the Agent Client Protocol: a strip over a pane
  while its agent tool runs (its name, branch or folder, and state), and a question bar for the agent's permission
  hook. `boltty-gui hook ask --pane P --text T --options yes,no` shows the question on that pane and prints `allow`
  after a click on Yes, `deny` after No, and `ask` on a timeout, with AI features off or with no Boltty running; it
  never types into the pane. The socket API gains v4 `ask` (from a program in that pane only) and the owner's
  `question_answer`, and `look_state` lists agent panes and open questions. Boltty sets `BOLTTY_SOCKET` for the
  programs in its panes.
- Agents the session server runs show in the window: a side tab says needs you while the agent's permission request
  waits, working while its turn runs, done after the turn (marked unread until you look) and failed with the exit code
  when it stops; the status line counts them ("Agents: 1 needs you · 1 working"); the tools panel's Agents tool shows
  the focused pane's agent, its state and the files it changed with lines added and removed. With AI features off none
  of it shows. The socket API gains the owner's `agent_look`.
- Agent cards: when an agent in another tab, split or hidden pane needs you, is done or stopped, a card shows in the
  window's corner (bottom right, or top right), at most three and then "+N more"; the focused pane's agent shows its
  own notice inline, and a card goes when its pane becomes focused. A needs-you card carries the request's own
  answers, which go through the same paths as the Blocks card and the question bar, never typed keys, and it goes as
  soon as the request is answered anywhere; done and stopped cards leave after 8 seconds, held while the pointer is on
  them. While the window is not focused a desktop notification goes out too, without actions, its text masked and
  escaped, at most one per pane and kind every 10 seconds. Settings > Agents' Notifications rows choose card, desktop,
  both or nothing for each. With AI features off none of it shows.
- Reviewing an agent's change in the editor: "Review N changes" in the agent's pane opens its files with a review bar
  and one band per hunk (Accept, Reject; F7 and Shift+F7 between them, Enter and Esc on a focused band). A decided
  edit answers the agent's permission (allow once when all its hunks were accepted, reject once otherwise); nothing is
  written until you save. A file that changes on disk reloads when it has no unsaved changes, and otherwise asks
  Reload or Keep mine; a save after Keep mine is refused.
- Settings > Agents lists each agent tool, says whether it starts in Blocks or shows its own screen, and lets you set
  or clear its `acp_command` in place; a tool without one says which adapter to install (text only: Boltty installs
  nothing). A change applies to the open window at once.
- The session server runs a coding agent for a pane over the Agent Client Protocol: socket operations agent_start,
  agent_prompt (with finished commands' output attached, masked), agent_transcript, agent_answer and agent_cancel, and
  an agent_update event. The agent outlives the window, answers come only from the owner, agents read the transcript
  masked, the stop key cancels every agent's turn, and with AI features off agents are refused and running ones end.
  The client (`boltty-acp`) offers the agent no file or terminal access, refuses such requests, never answers a
  permission request on its own, and ends the session on a line that is not JSON.
- Agent events in the session server (`agent_events`, owner only): needs you, resolved, done and stopped, from ACP
  agents, hook questions and agent tool panes, masked and numbered, for the window's agent cards and notifications.
  `agent_start` takes an optional `name`.
- Side tabs, grouped per project and drawn as a tree. A tab belongs to the git repository of its focused pane's folder
  and moves with that pane's `cd`; two repositories of one name stay apart, and a repository's worktrees sit under its
  one header. Headers fold and open in place, any number open at once and kept for the next start, and a folded
  project still lists the tabs that need you. A split tab lists its panes by their titles, Ctrl+1 to 9 go to tabs in
  the list's order with the numbers shown while Ctrl is held, the filter searches every project and counts "M of N",
  and the title bar's project button and Ctrl+Alt+P open the project switcher, which opens the chosen project's
  header. The lines come in Git graph, quiet, trace (the way to the current tab in blue), cards or off
  (`side_tab_lines`); L and Shift+L step through them and a button beside the filter picks one. Ctrl+Tab opens a
  switcher by recent use that moves only when Ctrl is released. With `tab_groups` none everything stays one list. The
  session server keeps each pane's title (OSC 0 and 2) and reports it in `terminal_info`.
- Side panels on either side: the side tabs and the tools panel each sit on the window's left or right
  (`side_tabs_side`, `tools_panel_side`, whose default Auto keeps the tools panel where it has always been), and when
  both share a side `side_panel_order` says which is at the edge. Each panel keeps its divider on its inner edge and
  its toggle on its side of the title bar. Settings > General's Layout group holds Tabs, Side tabs, Tools panel, On
  the same side (disabled while the panels are apart) and Group by project, each with Reset.
- A git worktree per tab: the arrow beside "New tab" opens "New worktree tab…", which fills in a branch and a folder
  beside the repository, shows the `git worktree add` command and runs it in the new tab's own shell, optionally
  starting an agent there. A repository's worktrees group under one header in the side tabs, and "Worktrees of …"
  lists them with their changes and a guarded Remove that names the ignored files it would delete. Closing a tab never
  touches its folder, and Boltty never deletes a branch or forces a removal.
- Tabs can be renamed: two clicks on the title, F2 on a side row, Ctrl+Shift+R, or the tab's menu and the palette. A
  named tab shows its automatic title on its second line; an empty name goes back to it.
- Ctrl+Alt+arrows move focus between splits. Clicking a pane also moves the session's focus.
- In a narrow window a pane keeps at least 60 columns: the tools panel hides first, then the side tabs fold to icons.
  Both come back as the window widens.
- Closing a pane, a tab or the window asks first when it would end something running: a foreground command (over SSH
  too), a background or stopped job, an agent working, asking or waiting at its prompt, text typed for an agent and
  not sent, or a compose draft (shown with its line count and first line). Idle shells, finished programs and pagers
  such as `less` and `man` close at once. The question starts on Keep it, so Enter and Escape keep; a second, separate
  Ctrl+Shift+W closes. Settings > Terminal: "Ask before closing" and "Close without asking".
- A code editor beside the terminal, colouring 25 languages with Tree-sitter: Rust, Python, TypeScript, JavaScript,
  Go, C, C++, C#, Java, Kotlin, Ruby, PHP, Swift, Zig, Lua, SQL, Bash, HTML, CSS, JSON, TOML, YAML, Markdown,
  Dockerfile and Makefile. Multiple cursors (Ctrl+D, column selection, Ctrl+Shift+L), undo that groups typing, VS
  Code's keys, find and replace with regex, case and whole word, Go to line, selection that grows by syntax
  (Shift+Alt+Right), closing brackets and Enter that keeps a CRLF file's line ends. With the language server you
  installed for a language: completion filtered as you type, hover, signature help, errors underlined with F8 between
  them and a Problems drawer, F12 to the definition and Alt+Left back, rename into unsaved tabs, quick fixes and
  format on save. A server is started with no shell, restarted after a crash up to 5 times in 3 minutes, held to size
  limits and stopped 60 seconds after its last file closes; Boltty never installs one.
- Settings > Editor holds the code editor's settings (the `editor_*` and `lsp_*` keys and `language_servers`): its
  font and size, soft wrap, line numbers, tabs and indentation, closing brackets, undo grouping, format on save and
  its time limit, trimming and the final newline, files that are not UTF-8, size limits, language servers and git
  marks. Boltty has a server for 21 languages and your entries go over them. A language server row has a Reset of its
  own. A bad value names its key and the rest of the file still applies; `editor_project_servers` is refused, as
  Boltty never takes server commands from a project folder.
- Git marks: the editor's gutter and marks column show the lines added, changed and removed against HEAD, Ctrl+K
  Ctrl+R puts back HEAD's lines for the marks the selection touches as one undo step, and the Files tree marks files
  modified, untracked or added and dims ignored ones. It is all read through gix, never the git program, so a
  repository's configured programs (fsmonitor, external diff, textconv, filters, hooks) never run.
- A side tab shows the lines added and removed in its git work tree, the command input adds the file count, and a
  Changes tool beside Files lists the changed files and opens each as a review against the last commit (F7 steps
  through the places; Revert changes only the buffer). Boltty never runs git or a program the repository set up.
  Settings > General: "Change counts".
- The tools panel's Files tree draws hierarchy lines, in Git graph (the default), quiet, trace or off
  (`files_tree_lines`, Settings > Appearance, and L while the tree has the keyboard). Its rows indent 18 px a level
  and show names without file icons. A button at the top of the Files tab picks the lines from a menu. Settings >
  Appearance also has the side tabs' `side_tab_lines`.
- A compose box for long prompts: Ctrl+Shift+Enter (or Compose in the palette, the pane's menu and an agent's strip)
  opens a spell-checked box at the bottom of the pane, and the terminal gets shorter so nothing is hidden. Ctrl+Enter
  sends as its button says: one bracketed paste into an agent's own screen, never with Enter; into the input at a
  shell prompt; as a prompt to an ACP agent. Sending is held at a password prompt, while the agent asks a question and
  after the program exited. Drafts are kept per pane in memory only, and Ctrl+Z after a send brings the text back.
  Long lines wrap, Ctrl+D and Alt+click add carets, Alt+Up and Alt+Down move lines and Ctrl+F finds in the draft.
  Settings are in Settings > Editor > Compose; the Arch package requires `hunspell-en_us`.
- A history panel: Ctrl+R at a shell prompt searches the commands run before (every word must match, newest at the
  bottom), with the folder, exit code and how often each ran; Alt+S changes the scope (everywhere, this repository,
  this folder), Alt+F hides failed commands, Alt+A adds the commands agents ran. Enter puts the command in the input,
  Ctrl+Enter runs it, Shift+Delete twice deletes every saved run of it. Commands that held a secret are never listed.
  A shell whose Ctrl+R is bound to something else (fzf, atuin) keeps it, in bash, zsh and fish; the palette's Search
  history always opens the panel. Setting: Ctrl+R in Settings > Terminal.
- The command input works inside REPLs and nested shells: python3, node, psql, sqlite3, irb, a nested fish or zsh,
  `read` in a script. It takes a line when the program reading the terminal is a line editor (or the terminal edits
  the line with echo on), steps aside for agents' TUIs, fzf and menus, and for a password prompt says the program asks
  for a secret. Enter checks again before sending, each program keeps its own history in memory, and a nested shell's
  commands are blocks of their own inside the command that started it. `line_input_programs` adds programs.
- A bash started inside a pane sends the prompt marks too when `~/.bashrc` holds `[ -n "$BOLTTY_SHELL_DIR" ] && .
  "$BOLTTY_SHELL_DIR/boltty.bash"`. Boltty's bash script loads its marks only once per shell, does not read the rc
  files again when sourced from one, and exports `BOLTTY_SHELL_DIR` and `BOLTTY_TAB` to the shells started from it.
  Its end-of-command mark now follows only a command the shell ran, not a shell's first prompt or an empty line, so a
  nested bash starting up does not end the command it runs in.
- Tab in the command input asks the pane's own shell for its completions (fish's `complete`, bash with
  bash-completion), so options and custom completions work as at the shell's prompt; Boltty's own completer still
  completes the command word and steps in when the shell offers nothing.
- Middle click in the command input pastes the primary selection.
- Card-style command blocks in the new window (Settings > Appearance > Blocks: Cards, or `block_style` cards): each
  command framed, its command row a header band with the exit badge and the duration at its right end; the rows keep
  their even spacing and there is no sticky line. Switching between Quiet and Cards applies at once.
- Hovering a command block shows its actions: Copy output, Copy command, Run again, Ask agent (only with AI features
  on) and ⋯ for the right-click menu on quiet blocks; Copy, Rerun and Ask agent on cards. Copy gives the masked text;
  Run again runs the command at once, as the menu's row does. Ctrl+Shift+F6 gives the keyboard to the newest block's
  actions (Left and Right choose one, Enter runs it, Escape goes back to the pane).
- The sticky line at the top of a pane names the command whose output is showing.
- Shift+PageUp and Shift+PageDown scroll the history a screen at a time; Shift+Home and Shift+End go to the top and
  the bottom (in the command input they still select while it holds text). Typing in the command input jumps back to
  the bottom.
- Inline images in the new window: Kitty graphics (RGB, RGBA, PNG) and iTerm2 inline images (PNG, JPEG, a GIF's first
  frame, sized in cells, pixels, percent or auto), drawn at their cells, moving with the text and kept in the
  scrollback, within the same size limits for both. New panes get PI_IMAGE_PROTOCOL=kitty unless it is set.
- Programs in the terminal can copy to and read from the clipboard (OSC 52), following the Clipboard switches.
- A program can send a notification (OSC 9 or OSC 777): it becomes a desktop notice, masked like the screen, and marks
  its side tab "needs you" until a key is typed into the pane. Notify after 0 turns the desktop notice off.
- A command that runs longer than Notify after gets a desktop notice and a line in the status line.
- The command palette offers every action that has a shortcut (Find, Open file, Compose, Next session, the pane focus
  keys, Copy, Paste, zoom, Block cards, Window controls, and the agent commands while AI features are on), each
  showing its shortcut and doing exactly what the shortcut does.
- Ask in the input: Shell | Agent | Ask, Ctrl+Shift+K. A question comes back as one proposed command in the input,
  with the model's explanation under it; only Enter runs it. An answer holding several commands, control or direction
  characters or more than 4096 bytes is not put in the input. Coding work is offered to an agent in Agent mode, a
  model that does not answer says how to fix it, and a long command wraps so all of it shows.
- The help panel beside the panes (Ctrl+Shift+H, the title bar's button): the focused pane's conversation with the
  model, command cards with Put in input and Copy (never Run), what was sent with each question, and "Ask about this"
  on every block's actions and right-click menu.
- Settings > AI help: which model answers Ask and the help panel, your models with an editor that opens in place and
  Test connection, what is sent with a question, how long to wait and how long an answer may be. Models speak
  OpenAI-compatible chat completions (LM Studio, Ollama, most providers) or Anthropic Messages. A cloud model's key
  goes into the system keyring, never the settings file, and is sent only to its endpoint, over https unless the
  server is on this machine, trusting the system's certificates only. The session server asks the model with the
  pane's masked context and keeps one conversation per pane; its `ai_*` operations are for the owner only, and the
  stop key or turning AI features off closes every answer.
- More of the config file can be changed in Settings: Agents has **Add agent** and a **Remove** button on each tool
  (and shows all 32 tools the file may hold, not 16), Terminal has the **Background**, **Foreground**, **Cursor** and
  **Selection** colours, the sixteen ANSI colours and the **Line editor programs** field, and Appearance has a switch
  for each tool the tools panel offers, which now follows the file without a restart.
- Reset in Settings: a changed setting shows a dot and "Reset to default", whose tooltip names the default, and each
  page's title bar offers "Reset page to defaults" while anything on it is changed, listing what changes before it
  does. A reset takes the key out of the settings file, so a later default reaches you; your own data (agent tools, AI
  help's models and keys) stays. Boltty's defaults live in one table, which `boltty-gui --print-defaults` prints.
- Settings > Appearance: dark and light themes as cards that show each theme in miniature, six across (four in a
  narrow window), with preview from the arrows, Home and End, Enter to keep and Escape to go back; Omarchy's card
  while its theme file exists; the window's colour tokens with Reset, and Save as new theme, Import and Export.
- On Omarchy, the window's and the terminal's colours can follow Omarchy's current theme, live after `omarchy theme
  set`: Settings > Appearance offers an Omarchy card while Omarchy's `colors.toml` exists, `theme` takes `omarchy`,
  and a settings file that chooses no colours follows Omarchy by default. Keys a theme leaves out are filled in as
  Omarchy does; a key that is no colour takes Graphite's and is named in the status line. Elsewhere Graphite stays the
  default.
- Settings > Appearance > Corner roundness: Square, Subtle, Default or Round, for the corners of buttons, fields,
  tabs, chips, menus, popovers, dialogs, cards and the compose box (`corner_roundness`). Switches and sliders stay
  pills; terminal cells, lines, dots and the window frame never change. An unknown value draws Default and is named in
  a notice.
- Settings > Appearance: the terminal font is chosen from a menu of the installed monospace fonts and the bundled
  ones, and the font size with a − and + stepper (8 to 32).
- A Ligatures setting (`font_ligatures`, off by default, Settings > Appearance): `->` and `!=` drawn as one glyph in
  fonts that have them, each character still in its own cell. The font menu lists the six bundled coding fonts.
- Bundled coding fonts: Fira Code 6.2, Cascadia Code 2407.24, Monaspace Neon 1.400, Maple Mono 7.9, IBM Plex Mono
  2.5.0 and Iosevka 34.9.1 (unhinted), from their official releases, each file's sha256 and its OFL-1.1 licence in
  NOTICE.
- Settings > Terminal: 40 built-in colour schemes.
- Boltty's icon sits at the left of the title bar and opens the app menu: Settings and About Boltty. The About dialog
  shows the logo, the version of the build, who created Boltty and the licence; the palette's "About Boltty" opens it
  too.
- Boltty's icon and logo, Enamel: an amber enamel bolt with a gold edge set into brushed dark aluminium, with a lit
  block cursor beside it, drawn separately for each small size. The packages install the app icon at every size and
  the one-colour symbolic icon, the desktop entry and the window's app id both name it, and the README shows the logo.
- Boltty's logo in the terminal: `boltty-gui +logo` draws the app icon's bolt and cursor with block characters, 40 or
  20 columns wide, in the theme's own yellows, with a 2.6 second charge that ends on the still picture. It plays once
  above the first prompt in the first tab the first time Boltty runs; Settings > General has "Logo at first start" to
  turn that off. A key ends it at once and reaches the shell, and `NO_COLOR` or a pipe gets the plain characters.
- The About dialog shows "© 2026 Servorra LLC" on its own line under the credit, and the app-store metadata names
  Servorra LLC as Boltty's developer.

### Changed

- The new window's command is now `boltty-gui`: the program, the package's app-menu entry and its crate folder carry
  the new name. `boltty-gpui` stays installed as a link to it for a while, so agent hooks, launchers and scripts that
  name it keep working. The old window keeps `boltty`.
- AI features can be turned off in Settings (General, "AI features"): Boltty is then a plain terminal, agents are
  refused and every agent control is gone. They are on by default, and at first start a card says so ("Keep them on"
  or "Turn off", saved with the new key `ai_features_asked`, so it shows once); an unanswered card leaves them on and
  shows again next time. The config key `post_ai`, the `--post-ai` flag and the socket operation keep their names. The
  refusals read "agents are off (AI features are turned off)" and "ai help is off (AI features are turned off)", and
  the docs page is docs/ai-features.md.
- Removed the start-up greeting, its Settings row and the theme colour it used. A config or theme file that still
  names them loads as before; the window says which settings it ignores.
- Settings has a new layout: a section list with icons under "Settings", a title bar with the page's name and Close,
  one setting per row with a line between rows and descriptions that wrap, and a footer with Open settings file. The
  window behind it is dimmed, and a click there closes it; in a narrow window the panel shrinks to fit.
- A new window opens with one pane unless New windows open with says Two panes; a bad value falls back to one.
- bash in a pane reads the system's /etc/bash.bashrc before ~/.bashrc, as bash does on its own, so bash-completion and
  the distribution's settings load there too.

### Fixed

- The session server exits within a second of being told to stop, however many panes it holds. It stopped its panes
  one after another and waited at least 0.2 s for each, up to 0.7 s when a program such as a tmux client left
  something holding the terminal, so a server with fifty panes took half a minute. It now stops them all at once,
  and closing a tab whose shell has already ended is immediate.
- The new window switches tabs again on a session server started by an older Boltty, which an update leaves running
  until it is restarted: it sent each tab's name even when the tab had none, which a server from before tab names
  refused, so every switch, split and close failed. It also says at start when the session server runs another build,
  and that restarting the server updates it.
- On Omarchy, picking a window or terminal colour while the window follows Omarchy by default no longer stops it
  following: only the picked colour changes. Appearance's "Reset page to defaults" now takes the window colour
  overrides out and leads back to following Omarchy, whatever terminal colours remain. Following is also the Follow
  the system row's default there: "Reset to default" shows only while the window does not follow, and leads back to
  following, with colours and saved themes left in the file.
- A split, close or tab key pressed just after an agent or another window switched tabs acts on the tab now shown. The
  window could stay up to a second behind such a switch: after two changes close together it took itself to be behind
  and waited, so the key split the tab shown before and switched back to it. The window now catches up before such a
  key, follows a switch within a frame or two, and keeps following after a failed read instead of falling back to once
  a second.
- Ctrl+R over fish opens the history panel again while fish keeps its own history search on the key, and hands the
  line to fish when something else is bound there. Since the scripts folder was limited to bash and zsh, fish was
  started without Boltty's script, so it never said what Ctrl+R does and the panel never opened.
- An idle window stays idle in a busy repository. It drew a frame when it learned a pane's work tree and after every
  change-count read that found something new, even when the counts on screen stayed the same; now it draws only when
  what shows changes. The Files tool's rows are read in a step of their own, so a slow repository no longer holds back
  the status line, the chips and the counts, and an ignored folder such as `target/` is listed once as ignored, as
  `git status --ignored` does, instead of having its files walked every two seconds.
- Previewing themes with the arrows no longer shows "Reset to default" above the cards and moves them down; the button
  follows the saved theme only.
- A finished command keeps its last characters: "ls -la" was kept as "ls -l*", so Copy command and Run again used the
  wrong text and the history panel hid the command as if it had held a secret. Secrets in a command are still masked.
- Space presses "Keep it" in the close question. The worktree dialog opens with Branch holding the keyboard, Tab moves
  typing to the next field, and Branch has one outline. A press in the tab rename field that ends outside it no longer
  closes the rename.
- The folder, branch and shell chips under a pane fit a narrow pane without pushing the agent controls out or
  shrinking into stubs: the shell chip goes first, then the branch is cut at its end and goes, then the folder is cut
  from its start, so the folder's own name stays. A control or direction character in a folder or branch name shows as
  a replacement mark, so a name cannot reorder the text around it.
- Settings > Appearance marks Graphite while the settings file names no theme, as the window shows it (it marked
  Stone), and Reset to default says so.
- Counts say "2 need you", not "2 needs you": in the status line, on a folded project's header and in the project
  switcher.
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
- A connection the session server refuses (another user's, or a process outside its pid namespace) is dropped and the
  server keeps serving; before, it ended the server and every shell it held.
- Boltty works inside a new pid namespace (a container, or `unshare --pid --fork --mount-proc`): a process whose
  session started outside it is no longer refused, a peer the server cannot see is shut out, and a server whose /proc
  belongs to another namespace refuses to start and says how to fix it.
- Many open panes no longer keep the session server busy: about 40 panes with a few busy agents used three to four
  cores. Checking whether a pane's program waits for input read every process on the machine many times a second for
  every pane; it now looks only at the pane's own programs and keeps the answer until something in the pane changes. A
  pane on a tab you are not looking at fetches its screen at most every 2 seconds and at once when you switch to it,
  each pane waits for its own changes only (up to 30 seconds when idle), panes without an agent no longer poll for
  one, the status line asks once for all panes and masking covers only what changed, while a private key whose first
  line scrolled away stays masked. With 40 panes in tmux the server went from about 72% to 4% of a core when idle, and
  from about 425% to 245% with eight busy panes.
- Starting a one-word program such as `cat` or `python3` no longer writes Boltty's shell scripts into the runtime
  folder; only bash, zsh and fish get them.
- Closing no longer loses unsaved editor files. Closing the last terminal (by its key, a menu, the palette, a tab's x,
  `exit` or Ctrl+D) or the window itself now stops until each unsaved file is saved or discarded with the editor's own
  question; closing any other terminal keeps its editors. Before, the window closed at once and the typed text was
  gone.
- Enter in Agent or Ask mode no longer sends the text to a program reading a line (a nested shell, python, `read`),
  where a prompt for an agent ran as a command. The text stays in the input with the reason.
- An agent's task is quoted for the shell that reads it. With fish, a task holding a backslash and a quote could run a
  command of its own; now fish gets its own quoting, a shell Boltty cannot quote for is refused, a task starting with
  "-" is refused, control characters are left out, and the command waits for the shell's prompt.
- A program in a pane can no longer get the session owner's rights by detaching from the pane (setsid, a double fork,
  a tmux server started in the pane). The session server now adopts such programs, so they stay its descendants and
  the owner check refuses them, and it cleans them up when they exit. A program started for an agent by another
  service (ssh localhost, systemd-run) is still outside what Boltty can see.
- Boltty starts again after its session server ended without cleaning up. A socket file left behind by a server that
  is gone is replaced, under the server's lock, when it is a socket of ours in a private folder and nobody answers on
  it. Anything else at that path (a file, a link, a socket of another user, a folder anyone can write to) is refused
  with its full path and how to fix it, and never deleted. Before, the window stopped with "cannot connect to session
  server".
- Ctrl+Shift+Enter in the new window no longer sends a plain Enter to the program in the pane, which could send a
  half-typed prompt to an agent; it opens the compose box.
- The help panel no longer shows an answer's ``` fence lines and commands as text above its command cards: each fenced
  block is drawn only as its card, in the place it stood, and a block left unclosed at the end of an answer still
  becomes a card.
- Turning AI features off and quickly on again no longer leaves the window with them off: an agent summary asked for
  before the switch is not taken as the server's word any more.
- Tab moves through the title bar line by line, left to right: before, a taller control such as the search field came
  first and a tab's small Close button came after Settings.
- Copying a selection in an agent's Terminal view no longer crashes on empty lines.
- An unknown key in the config file (a typo, or a setting from another version) is ignored and named in the status
  line with its line, and the rest of the file applies, where before Boltty fell back to every default. Saving from
  Settings keeps it. A window that opens with two panes no longer loses its start notice.
- The window starts with less memory: of the bundled fonts it loads only Inter, JetBrains Mono, the Nerd Fonts symbols
  and the fonts the config names, and any other one when you choose it in Settings, where before it parsed all 33
  faces at start.
- Lines holding a fallback glyph (a Nerd Font icon in a prompt, fastfetch's logos) no longer draw the rest of the line
  wrong: the terminal font's own letters and digits are drawn exactly as on any other line, where before they were
  centred in their cells and digits came out small and raised. Only the fallback glyphs are fitted, on the terminal
  font's baseline.
- With no `font_family` the terminal uses the bundled JetBrains Mono again, never the system's monospace, which is no
  longer a fallback either. A `font_family` that is not installed no longer falls back to a proportional face that
  breaks the terminal's cells: the window uses JetBrains Mono and the status line says so and how to fix it.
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
- A title-bar tab dragged by a pixel or two no longer swaps places with its neighbour: the drop slot leaves the
  dragged tab out. Tabs keep room for the needs-you dot, so they no longer change width when it comes and goes.
- Tab's completion list shows the shell's candidates in name order, as readline lists them, not in the order the
  folder holds the files.
- A Kitty image no longer has text printed over it: the cursor moves past the image as Kitty's does (unless C=1), and
  an image stays with its line when the text scrolls instead of staying on its screen row.
- A side tab shows "needs you" when its program rings the bell, until a key answers it, and no longer while a
  full-screen program (vim, less, htop) merely sits idle; a program on the normal screen that waits for input still
  shows it.
- Resizing a window, zooming, splitting or hiding a panel no longer leaves broken copies of the prompt behind. fish is
  told the terminal reflows its own lines (fish_handle_reflow=0, unless you set it), and at a bash prompt Boltty
  clears the prompt line before reflowing so readline draws one clean prompt.
- A key that edits the shell's line (Ctrl+U, an arrow) no longer makes the command input step aside; only a line break
  counts as running a command.
- A prompt after output with no final newline keeps its place when the pane changes width, and its command is still
  recorded.
- A command that wraps in a narrow pane is no longer split by its block header.
- Classic input gives every block header a row of its own, so long commands are no longer drawn under it.
- A block header's folder is cut at the pane's edge instead of running into the next pane.
- Widening a pane at a bash prompt that wraps over two rows no longer draws the new prompt over the output above it:
  Boltty keeps the cursor on its row of the emptied prompt, where readline expects it.
- Turning AI features off or on applies as soon as it is switched: the agent controls go and the server's policy
  changes, without a restart.
- Moving the keyboard to a Settings control at the bottom of the page scrolls its whole row into view, so its focus
  ring is no longer hidden under the footer. In a row taller than the page (Terminal's colour schemes) only the
  focused control is scrolled into view, so Tab through the schemes no longer jumps to the list's end every other
  step.
- Every Settings row takes effect at once: status line, opacity, interface and terminal font, size, line height, cell
  width, cursor blink, command input and new agent pane access.
- The selected option of a segmented control shows clearly: it is raised off the switcher, lighter than it, with its
  text at full strength and the other options' text muted.
- A failed start of the session server says why, instead of "server startup timed out".
- A configuration or runtime folder Boltty will not use is named in the error, with the command that fixes it (`chmod
  go-w PATH` for a folder others can write to; whose it is for a folder of another user; a symbolic link must be a
  real folder).
- The session server removes the shell-integration folders (`shell-<version>-<uid>` under the runtime folder) of older
  Boltty versions once nothing uses them, instead of keeping one for every version that ever ran.
- The Arch package built from a release (`packaging/arch`) ships the new window, as the `-git` package does: it builds
  and installs `boltty-gui` beside `boltty`, and the application launcher opens it.

### Checks

- The terminal speed harness measures and stops only its own window and server, the processes that name its work
  folder. It used to add up every window of Boltty on the machine (other gates' windows included), which made the
  window look twice its size, and to leave its server running when the binary was rebuilt during a run.
- A test window that is slow to take the focus under load gets up to three tries at start, each logged, before its
  gate fails.
- The themes gate finds its coloured terminal sample by its pixels, since block headers in Classic input now have rows
  of their own.
- The palette's filter check takes its expected rows from the palette's whole command list and ranking rule, not from
  the rows visible when it opens, so actions past the tenth row count too.
- The Settings gates know the Blocks row again: it is back with card blocks, and choosing Cards is checked to apply at
  once.
- The pointer's shape is checked as the user sees it: the controls gate reads the cursor on show over every control it
  visits (the I-beam over fields, the pointing hand over everything clicked, not-allowed over a disabled control), and
  a new cursor gate checks terminal text, the command input, the editor, split dividers, a dragged tab and a program
  that takes the mouse. The shapes are in RECORD.md.
- The editor's gates have a fake language server (`scripts/editor/fake_lsp_server.py`, seventeen scenarios from
  ordinary answers to malformed frames, floods and requests that try to reach outside the project), its own check
  (`check_fake_lsp.py`, proven against two planted faults), and a script that makes the big test files in a scratch
  folder instead of keeping them in the repository (`make_corpora.py`).
- The editor's Document has gates for speed, memory, edit points, the disk conflict check and opening binary or
  non-UTF-8 files (`scripts/editor/gate_document.py`), written ahead of its move to a rope.
- The editing core has gates written ahead of it (`scripts/editor/gate_editing.py`): multiple cursors, column
  selection, undo grouping, line operations, comments, find checked against Python's `re` on a 1.5 million line file,
  a pattern that does not compile, brackets, Enter in a CRLF file and the clipboard.
- Syntax for the editor has gates written ahead of it (`scripts/editor/gate_syntax.py`): a sample with fixed colours
  for each of 25 languages, parsing off the window thread, the size limits, cancelling a parse, folds, indentation,
  the outline and structural selection.
- The editor's language server client has gates written ahead of it (`scripts/editor/gate_lsp.py`), run against the
  fake server: how it starts a server and with which arguments, requests, versions, UTF-16 positions, crashes and
  restarts, cancelling, malformed and oversized messages, floods, shutting a server down, and no async runtime. The
  fake server can now ignore SIGTERM and keep a child in its process group, to check that a stopped server leaves
  nothing behind.
- The gates no longer name a software Vulkan driver file that the system does not have: they run on the default Vulkan
  drivers unless `BOLTTY_LAVAPIPE_ICD` names a lavapipe driver file, and each says which in a `render:` line.
- The older gate scripts keep their scratch folders and build locks in the temp folder (BOLTTY_GATE_TMP, else TMPDIR),
  build into the repository's target/ and use cargo's usual home, instead of folders of a former build machine.
- The older window gates (q1 to q4, c1 to c5, a1, t2, exit, menu, mouse, the editor pane's and the design gate) each
  run in a work folder of their own unless one is named, instead of one fixed folder that two runs at once emptied
  under each other. The command input and live Settings gates expect the Agent mode: the Agent segment turns the input
  into the prompt box, and the picker opens with Ctrl+Shift+G. They draw with JetBrains Mono, which Boltty bundles,
  instead of IBM Plex Mono, which the build machine does not have, and their cell sizes are worked out again from its
  font file (25 px rows instead of 26 where a gate follows Ptyxis's rule); the config gate switches to Geist Mono and
  Inter, also bundled.
- The syntax gate's hand-worked colours are redone for the themes as retuned on 2026-11-17 (Graphite's dark background
  #141414, its light muted text #5f5f5f), and its keystroke-cost check reads the old window's source from the right
  commit.
- AI help's gates have a fake model server (`scripts/ai-help/fake_model_server.py`, speaking OpenAI-style chat and
  Anthropic Messages with streaming, in seventeen scenarios from ordinary answers to stalls, broken streams, errors
  and injected instructions), its own check (`check_fake_model.py`, proven against fifteen planted faults), a kit that
  runs the window against it with a private keyring on a private D-Bus, and the gates for the model client, the view
  model and the config and keys, written ahead of the code. The licence check accepts CDLA-Permissive-2.0
  (webpki-roots).
- More AI help gates, written ahead of the code: the model client's own HTTP client (header and chunk limits, short
  bodies, keys only over https, untrusted certificates refused) against a fake that also speaks raw HTTP and TLS, and
  the session server's side (owner only, never an agent, AI features off, masking of recent output and attached
  blocks, one conversation per pane, the stop key), with the window's attack cases (nothing runs without Enter, hidden
  text after a command, injected instructions).
- The controls gate expects the raised look of a selected segment, reads Settings a column at a time (the section
  list, then the page, then the footer's button), and measures a control's surroundings only where the scrolling
  Settings body shows them; each run gets a work folder of its own, so two runs at once no longer clash.
- Gates for the agent view, with a stand-in agent that speaks the protocol (no model or network): its own check, the
  protocol client (every tool update kept, no file access offered or served, a bad line ends the session, pending
  questions withdrawn when the agent exits, cancel reaches it, no gpui-ce, permissive licences only) and the view's
  model (rows from a transcript, tool rows closed, a long diff cut at 200 lines, control bytes shown as text, nothing
  with AI features off).
- More gates for the agent view: the fallback for agents without the protocol (the strip, 40 px high, and a question
  bar that answers through the agent's permission hook and never types into the pane); the server side (agents refused
  with AI features off, answers from the owner only, never answered by themselves, masked prompts and transcripts for
  agents, the stop key, agents that outlive the window, transcript updates as events); the Blocks view (its sizes,
  every control through the controls gate, cards answered only by a click or a key on the card, Enter in the prompt
  box never answering, no allow list of Boltty's own, nothing with AI features off, the Terminal side, copying from
  it, an open tool row's output (masked, control bytes as text, cut at 200 lines), a flood of updates, a crash, a
  multi-line prompt); and the Agent mode of the input (Enter in this pane, Alt+Enter in a split, Shell mode untouched,
  the picker, nothing with AI features off).
- `scripts/gate-agent-view.sh` runs every agent view gate and then the window, floating and Settings gates, which must
  still pass; with `--faults` it also plants each of the agent view's 74 faults and checks that the check aimed at it
  fails. It includes the gate for Settings > Agents: each agent tool's ACP command and the adapter to install.
