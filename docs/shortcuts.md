# Keyboard shortcuts

These are Boltty controls, not shell bindings. Prefixes below name the input
context. **Ctrl+Shift+Escape is handled before every window modal**: it revokes
agent access and cancels waits, but does not kill running commands. No new agent
starts until **Resume agents** in the command palette; each pane is then allowed
again with its Agent access switch or Ctrl+Shift+A.

Turning [AI features](ai-features.md) off blocks agent requests at the server. Agent controls may remain visible
until the window's plain-terminal view is connected.

## Window

| Key | Action |
| --- | --- |
| `Ctrl+Shift+Escape` | Revoke all agents, including while a panel, search or compose prompt is open |
| `Ctrl+Shift+P` | Toggle palette |
| `Ctrl+,` | Open/close Settings; the gear at the right of the title bar does the same |
| `Ctrl+Shift+B` | Show/hide the tools panel for this window (the title bar's left button does the same; Settings › Appearance › Layout sets it at start) |
| `Ctrl+Shift+T` | New terminal tab in the focused terminal folder, or server home when unknown |
| `Ctrl+Shift+D` | Split right; with editor focus, prompt for another file |
| `Ctrl+Shift+E` | Split below; with editor focus, prompt for another file |
| `Ctrl+Shift+W` | Close focused pane. With an editor pane focused it is Hide editor instead: the editor hides at once and asks nothing, whatever is unsaved, and keeps its tabs, their order, the active tab, unsaved edits, cursors and scroll (see [Hiding the editor](terminal.md#hiding-the-editor)). Asks first when a command, job, agent, compose draft or unsent agent prompt would be lost (a second, separate press closes); unsaved editor files stop the last terminal's close until each is saved or discarded; the last terminal closes its server. See [Closing](terminal.md#closing) |
| `Ctrl+Shift+R` | Rename the active tab: a field takes the title's place, Enter saves, Esc cancels; an empty name goes back to the automatic title. With a side tab row focused, F2 renames that tab (in a pane F2 goes to the program). With the side tabs folded to icons nothing opens and the status line says they are too narrow |
| `Ctrl+Alt+Left` | Move the focus to the split to the left of the focused one; nothing moves at the tab's edge |
| `Ctrl+Alt+Right` | Move the focus to the split to the right; nothing moves at the tab's edge |
| `Ctrl+Alt+Up` | Move the focus to the split above; nothing moves at the tab's edge |
| `Ctrl+Alt+Down` | Move the focus to the split below; nothing moves at the tab's edge |
| `Ctrl+F6` | Move the keyboard from the pane into the window's controls, at the first in reading order (plain F6 goes to the program) |
| `Ctrl+Shift+A` | Toggle agent access to the focused terminal |
| `Ctrl+Shift+G` | Open the [agent picker](agent-pane.md); Enter starts the highlighted tool |
| `Ctrl+Shift+K` | The focused pane's input to Ask and back ([AI help](terminal.md)) |
| `Ctrl+Shift+H` | Open or close the help panel beside the panes |
| `Ctrl+Shift+O` | Open local file prompt |
| `Ctrl+Shift+F` | Search retained terminal text, including soft wraps |
| `Ctrl+Shift+C` | Copy the terminal selection to the clipboard |
| `Ctrl+Shift+V` | Paste the clipboard into the focused terminal (bracketed when the program asks) |
| `Ctrl+Shift+Enter` | Open the compose box under the focused terminal, give it the keyboard, or close it when it has the keyboard; never sends a draft. Ctrl+Enter in the box sends as its button says |
| `Ctrl+=` | Zoom in |
| `Ctrl++` | Zoom in |
| `Ctrl+-` | Zoom out |
| `Ctrl+0` | Reset zoom |
| `Ctrl+Tab` | Next terminal tab group; with side tabs, the switcher: Tab steps through the tabs by recent use while Ctrl is held, releasing Ctrl goes to the selected one, Ctrl+Shift+Tab steps back, Escape closes it |
| `Ctrl+Shift+Tab` | With side tabs: the switcher, stepping back; as the first press it opens on the least recently used tab |
| `Ctrl+1` to `Ctrl+9` | With side tabs: go to that tab in the list's order from the top, folded projects' tabs counted; the numbers show while Ctrl is held |
| `Side tabs:L` | While a side tab row has the keyboard: the next line style (Git graph, quiet, trace, cards, off) |
| `Side tabs:Shift+L` | While a side tab row has the keyboard: the line style before |
| `Files tree:L` | While the tools panel's Files tree has the keyboard (a click on a folder gives it): the next line style (Git graph, quiet, trace, off) |
| `Files tree:Shift+L` | While the Files tree has the keyboard: the line style before |
| `Ctrl+Alt+P` | Open the project switcher (side tabs grouped per project); Enter brings the chosen project's last-focused tab forward |
| `Ctrl+Shift+Page Up` | With side tabs: move the tab one place up in its project (from a side tab row that tab, from a pane the shown tab), or, while a project's header has the keyboard, that project; with top tabs the key goes to the program. See [moving tabs and projects](terminal.md#moving-tabs-and-projects) |
| `Ctrl+Shift+Page Down` | The same, one place down |
| `Shift+PageUp` / `Shift+PageDown` | Scroll a terminal's history a page up or down (on the alternate screen the keys go to the program) |
| `Shift+Home` / `Shift+End` | Scroll a terminal's history to the oldest or the newest row; in a command input that holds text they select instead |
| `Ctrl+Shift+F6` | Focus/cycle visible command cards; reveal block actions (plain F6 goes to the program) |

The top-bar New tab, Split, Agent and search controls are mouse alternatives to these shortcuts.
In the agent picker, Up and Down choose a tool, Tab or Left/Right switch between a split and a new tab, and Escape closes it.
Drag a pane divider to resize it; click anywhere on an agent-access row to toggle it.

## Command input

The [command input](terminal.md#command-input) at the bottom of a terminal pane takes these keys at
the shell's prompt; while a command runs, on a full-screen program or without shell marks keys go to
the program as below.

| Key in the input | Action |
| --- | --- |
| Enter | Run the text (with the completion list open: take the highlighted item, then run) |
| Shift+Enter | New line in the text |
| Tab | Complete the word, or take the highlighted completion |
| Up / Down | Recall older and newer commands; move in the completion list or between lines |
| Right, End | At the end of the line: take the grey ghost text |
| Escape | Close the completion list, or hide the ghost text |
| Ctrl+Z, Ctrl+Shift+Z or Ctrl+Y | Undo, redo |
| Ctrl+A, Ctrl+E | Start and end of the line |
| Ctrl+U, Ctrl+K | Delete to the start or the end of the line |
| Ctrl+C | Clear the text; on an empty line, interrupt the shell |
| Ctrl+D | Delete forward; on an empty line, end the shell |
| Ctrl+L | Clear the screen |
| Shift+arrows, Shift+Home/End | Select (with no text, Shift+Home/End scroll the history) |
| Shift+PageUp, Shift+PageDown | Scroll the history a page |
| Click, drag | Place the caret, select |
| Ctrl+Shift+V, middle click | Paste into the text (a multi-line paste stays one submission) |

## Mouse in a terminal pane

The mouse works as in Ptyxis (VTE). See [the terminal](terminal.md#mouse) for what programs receive.

| Mouse | Action |
| --- | --- |
| Drag | Select text; selecting copies it to the PRIMARY selection |
| Ctrl+drag | Select a rectangle |
| Double-click | Select a word: letters, digits and `-#%&+,./=?@\_~·`, so a path is one word |
| Triple-click | Select the whole line |
| Shift+click | Extend the selection |
| Click | Clear the selection |
| Middle click | Paste the PRIMARY selection |
| Wheel | Scroll the history; on a full-screen program's screen, send Up/Down keys |
| Ctrl+wheel | Zoom in and out |
| Right-click | Open the pane's menu; the selection stays |
| Shift+right-click | Open the menu while the program takes the mouse (a plain right-click goes to the program) |
| Shift + any of these | Select and paste even while the program takes the mouse (mc, vim, htop) |

The menu opens at the pointer, flipped up or left to stay in the window. Its rows, top to bottom:
Open link and Copy link (over a link); Copy, Paste, Select all; Copy command, Copy output and Run
again (over a finished command); Find…, Split right, Split below, Start an agent here…, Agent access;
Reset terminal, Reset and clear; Close pane. With AI features off the two agent rows are left out. Rows that
can't act are greyed (Copy with nothing selected). Up and Down move the highlight, Enter runs it,
Escape or a click outside closes the menu, and that click does nothing else. In an editor pane the
menu has Cut, Copy, Paste, Select all, Find, Split right, Split below and Close pane.

Block actions appear only while the card is hovered or keyboard-focused. They
fade in over 120 ms; animations off makes them immediate. Card focus consumes
ordinary typing and IME input rather than sending it to the shell underneath.


Keys a program in a pane receives follow xterm (`TERM=xterm-256color`): cursor keys send `ESC [ x`, or
`ESC O x` after the program turns on application cursor keys (`ESC [?1h`, as mc and vim do); modified
keys use xterm's forms (Shift+Up `ESC [1;2A`, Ctrl+Right `ESC [1;5C`, Ctrl+F5 `ESC [15;5~`);
Shift+Tab sends `ESC [Z`; Alt prefixes `ESC`. F1–F12 all reach the program.
The command palette (Ctrl+Shift+P) has **Hide editor**, listed while an editor pane is shown (it names Ctrl+Shift+W), and
**Show editor**, listed while a hidden editor waits. A title-bar button, also named Show editor, is drawn only while one
waits. Ctrl+W in an editor pane still closes the active tab alone.

## Text-mode editor: boltty-cli edit

| Key | Action |
| --- | --- |
| `TUI:Ctrl+S` | Save |
| `TUI:Ctrl+Z` | Undo |
| `TUI:Ctrl+Y` | Redo |
| `TUI:Ctrl+F` | Find |
| `TUI:Ctrl+Q` | Quit; ask before discarding unsaved changes |
| `TUI:Ctrl+C` | Quit with the same unsaved-change confirmation |
| `TUI:Y` | Confirm discarding unsaved changes at quit prompt (y also accepted) |
| `TUI:N` | Cancel quit prompt (n also accepted) |
| `TUI:F1` | Toggle help |
| `TUI:F5` | Accept selected hunk, or next pending hunk when none selected |
| `TUI:F6` | Reject selected hunk, or next pending hunk when none selected |
| `TUI:F7` | Accept all pending hunks |
| `TUI:F8` | Reject all pending hunks |
| `TUI:Escape` | Cancel find/quit prompt; otherwise close help and clear selected hunk |
| `TUI:Enter` | Newline; in find prompt, next match with wrap |
| `TUI:Tab` | Next review hunk when pending/stale hunks exist; otherwise insert tab |
| `TUI:Shift+Tab` | Previous review hunk when pending/stale hunks exist |
| `TUI:Backspace` | Delete selection/previous character, or erase query |
| `TUI:Delete` | Delete selection/next character |
| `TUI:Left` | Move to previous Unicode character |
| `TUI:Shift+Left` | Extend selection to previous Unicode character |
| `TUI:Right` | Move to next Unicode character |
| `TUI:Shift+Right` | Extend selection to next Unicode character |
| `TUI:Up` | Move to line above |
| `TUI:Shift+Up` | Extend selection to line above |
| `TUI:Down` | Move to line below |
| `TUI:Shift+Down` | Extend selection to line below |
| `TUI:Home` | Move to line start |
| `TUI:Shift+Home` | Extend selection to line start |
| `TUI:End` | Move to line end |
| `TUI:Shift+End` | Extend selection to line end |
| `TUI:PageUp` | Move to 20 lines above |
| `TUI:Shift+PageUp` | Extend selection to 20 lines above |
| `TUI:PageDown` | Move to 20 lines below |
| `TUI:Shift+PageDown` | Extend selection to 20 lines below |

Accept changes memory only; Ctrl+S writes disk. Stale hunks and external-file
conflicts refuse application/save. The standalone text editor does not manage
server agent permissions. See [getting started](getting-started.md).
