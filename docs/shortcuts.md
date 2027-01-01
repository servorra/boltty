# Keyboard shortcuts

These are Boltty's own keys in the `boltty` window, not bindings your shell or a program in a pane sets. A key that is not listed here goes to the focused pane.

You cannot change these keys. Settings > Keys shows them, read only, and there is no config key for them. That page lists Move tab up, Move tab down and Rename tab. The one exception is what `Ctrl+R` does at a shell prompt: see [History](#history).

`Ctrl+Shift+Escape` is taken before every dialog, field, Settings page and menu. It revokes agent access and cancels waits. It does not kill a running command. No new agent starts until you pick **Resume agents** in the command palette. Each pane is then allowed again with its Agent access switch, or with `Ctrl+Shift+A`.

With AI features off, Settings > Keys and the command palette leave out the agent keys. `Ctrl+Shift+G` does not open the agent picker. `Ctrl+Shift+A` goes to the program. With Keyboard copy mode off, Settings > Keys and the command palette leave out Copy mode, and `Ctrl+Shift+X` goes to the program.

## Window

| Key | Action |
| --- | --- |
| `Ctrl+Shift+Escape` | Stop agents: revoke access and cancel waits, whatever is open |
| `Ctrl+Shift+P` | Open the command palette, or close it |
| `Ctrl+Shift+N` | [New window](terminal.md#windows) on the same session server, with a tab of its own. In a remote window, on the same host and server instance |
| `Ctrl+,` | Open or close Settings. The gear at the right of the title bar does the same |
| `Ctrl+Shift+B` | Show or hide the tools panel. The title bar button does the same |
| `Ctrl+Shift+O` | Open a file in the editor |
| `Ctrl+Shift+F` | Find in the focused pane's output |
| `Ctrl+Shift+C` | Copy |
| `Ctrl+Shift+V` | Paste into the focused pane, or into the [field](#paste-into-a-field) that has the keyboard |
| `Ctrl+Shift+X` | [Copy mode](terminal.md#copy-mode) in the focused pane. With Keyboard copy mode off the key reaches the program |
| `Ctrl+Shift+Enter` | Open the compose box under the focused terminal, give it the keyboard, or close it when it has the keyboard. It never sends the draft |
| `Ctrl+=` or `Ctrl++` | Larger text, for this window |
| `Ctrl+-` | Smaller text, for this window |
| `Ctrl+0` | Reset zoom to the saved text size |
| `Ctrl+F6` | Move the keyboard from the pane into the window's controls, at the first in reading order. Function key 6 without Ctrl goes to the program |
| `Ctrl+Shift+F6` | Give the keyboard to an open pane-command question card (on **Don't allow**) first; otherwise show the newest command block's actions and put the keyboard on the first of them. Function key 6 without Ctrl goes to the program |

Click the title bar's search box to open the palette. `Ctrl+F6` tries an agent card first, while one is showing, then the first window control.

### Edit a field

The window's one-line fields all edit the same way: the palette, Open file, Find in a pane, the history panel's search, the side tabs' filter, the project switcher, the agent and host pickers, a tab's name, the New worktree dialog, the help panel's question, the side shell's bar, Settings' one-line fields, Add a server's name, the sign-in code, ssh's question, the find in the compose box, and the editor's find, replace, Go to line, outline and rename fields.

| Key | Action |
| --- | --- |
| Left, Right | Move by one letter. An accent or a skin tone goes with its letter |
| `Ctrl+Left`, `Ctrl+Right` | Move by one word |
| Home, End | Go to the start or the end of the text |
| Shift with any of these | Select |
| `Ctrl+A` | Select all |
| Backspace, Delete | Delete the selection, or the letter before or after the caret |
| `Ctrl+Backspace`, `Ctrl+Delete` | Delete the selection, or the word before or after the caret |
| `Ctrl+C`, `Ctrl+Shift+C`, `Ctrl+Insert` | Copy the selection |
| `Ctrl+X` | Cut the selection |
| `Ctrl+Z`, `Ctrl+Shift+Z` | Undo, redo |

A click puts the caret where you click, a drag or Shift+click selects, a double click selects a word and a triple click the whole text. A middle click pastes the primary selection there. A text longer than its field scrolls with the caret.

- **Fields over a list** (the palette, the project switcher, the agent and host pickers, the history panel, the editor's outline): while the field is empty, Home and End go to the first and last row. `Ctrl+Home` and `Ctrl+End` always do. In the agent picker, Left and Right choose between a split and a new tab while the field is empty.
- **Secrets** (API keys, an endpoint's token, ssh's question): their text is never copied or cut, also while it is shown. Word keys and a double click take all of it, and there is no undo.
- **The side shell's bar**: `Ctrl+C` with nothing selected interrupts its command.

### Paste into a field

`Ctrl+V` or `Ctrl+Shift+V` pastes into every field that has the keyboard: the palette, Open file, Find in a pane, the history panel's search, the side tabs' filter, the project switcher, the agent picker, the editor's find, replace, Go to line, outline and rename fields, Settings' fields, Add a server's name, the help panel's question and the side shell's bar. `Shift+Insert` does the same in one-line fields. The text goes in at the caret, or in place of the selection; in a text area in Settings it goes at the end. A paste never presses Enter.

- Line breaks and other control characters are left out. In the help panel's question a line break becomes a space, and a text area in Settings keeps it.
- The side shell's bar holds one command: text of several lines is not pasted, and the status line says "Paste one line at a time here."
- An API key or a sign-in code loses the white space around it. Text of several lines is not pasted.
- A field holds at most 4,096 bytes after a paste (256 in the palette and in Find in a pane; a text area holds what the count under it says). Longer text is not cut: nothing is pasted, and Boltty says how much the field holds.

## Tabs

| Key | Action |
| --- | --- |
| `Ctrl+Shift+T` | New terminal tab |
| `Ctrl+Tab` | With top tabs: the next tab, wrapping. With side tabs: the switcher (below) |
| `Ctrl+Shift+Tab` | With side tabs: the switcher, stepping back. With top tabs this key is not Boltty's, so it goes to the program |
| `Ctrl+1` `Ctrl+2` `Ctrl+3` `Ctrl+4` `Ctrl+5` `Ctrl+6` `Ctrl+7` `Ctrl+8` `Ctrl+9` | With side tabs: go to that tab in the list's order from the top. Folded projects' tabs are counted. The numbers show while Ctrl is held. With top tabs these keys go to the program |
| `Ctrl+Shift+Page Up` | With side tabs: move the tab up one place, or the project whose header has the keyboard. With top tabs the key goes to the program. It does nothing while the filter has text, or while a rename field is open |
| `Ctrl+Shift+Page Down` | The same, one place down |
| `Ctrl+Shift+R` | Rename the active tab |
| `F2` | While a side tab row has the keyboard: rename that tab. In a pane, `F2` goes to the program (in the editor it starts a rename of the symbol) |
| `Ctrl+Alt+P` | Open the project switcher, when side tabs are grouped by project. Enter brings the chosen project's last-focused tab forward. With grouping off, or with top tabs, the key is not taken |
| `L` | While a side tab row has the keyboard, and not in the filter field: the next line style (Git graph, Quiet, Trace, Cards, Off), saved as `side_tab_lines` |
| `Shift+L` | The line style before, in the same place |

With the side tabs folded to icons, rename opens nothing. The status line says: Side tabs are too narrow to rename here; widen them.

The rename field replaces the title. Enter saves, Escape cancels. An empty name, or a name that matches the automatic title, clears the name (at most 64 characters; spaces at the ends are cut). `Ctrl+A` selects the field, `Ctrl+V` pastes into it.

With side tabs, `Ctrl+Tab` opens a switcher while Ctrl is held. Tab steps through tabs by recent use. The first press is already on the one before the shown tab, so two presses flip between the last two. `Ctrl+Shift+Tab` as the first press starts from the least recently used. Releasing Ctrl goes to the selected tab. Escape closes the switcher and stays. Nothing in the list changes before Ctrl is released. With fewer than two tabs, the keys do nothing.

The side tabs' filter field, while it has the keyboard: type to filter, `Ctrl+A` selects the text, `Ctrl+V` pastes, Backspace deletes, Escape clears the field (and, once it is empty, gives the keyboard back), Enter goes to the first match and opens its project.

## Splits

| Key | Action |
| --- | --- |
| `Ctrl+Shift+D` | Split right: a new terminal beside the focused pane |
| `Ctrl+Shift+E` | Split below: a new terminal under the focused pane |
| `Ctrl+Shift+W` | Close the focused pane. With an editor pane focused, it hides that editor at once, asks nothing, and keeps its tabs and unsaved edits. A key that is held down and repeats is one press. A question can ask first when it is closing a terminal: a second, separate `Ctrl+Shift+W` confirms the close, Enter keeps the pane when the keyboard is not on a button, Escape keeps it |
| `Ctrl+Alt+Left` | Focus the split to the left. Nothing moves at the tab's edge |
| `Ctrl+Alt+Right` | Focus the split to the right |
| `Ctrl+Alt+Up` | Focus the split above |
| `Ctrl+Alt+Down` | Focus the split below |

Drag a pane divider to resize it.

## Terminal

The command input at the bottom of a terminal pane takes these keys at the shell's prompt. While a command runs, on a full-screen program, or without shell marks, keys go to the program.

| Key in the input | Action |
| --- | --- |
| Enter | Run the text. With the completion list open: take the highlighted item, then run |
| Shift+Enter | New line |
| Tab | Complete the word, or take the highlighted completion |
| Shift+Tab | While a program (REPL, `read`, nested shell) reads a line: hand the typed text to the program without Enter so its own editing and completion take over until Enter, `Ctrl+C` or `Ctrl+D` |
| Up / Down | Recall older and newer commands, or move in the completion list, or between lines |
| Right, End | At the end of the line: take the grey ghost text |
| Escape | Close the completion list, or hide the ghost text |
| `Ctrl+Z` | Undo. `Ctrl+Shift+Z` or `Ctrl+Y` redo |
| `Ctrl+A`, `Ctrl+E` | Start and end of the line |
| `Ctrl+U`, `Ctrl+K` | Delete to the start or the end of the line |
| `Ctrl+C` | Clear the text. On an empty line, interrupt the shell |
| `Ctrl+D` | Delete forward. On an empty line, end the shell |
| `Ctrl+L` | Clear the screen |
| Shift+arrows, Shift+Home, Shift+End | Select. With no text, Shift+Home and Shift+End scroll the history |
| `Ctrl+R` | History. See below |

`Shift+PageUp` and `Shift+PageDown` scroll a terminal's history a page (the screen's rows). `Shift+Home` and `Shift+End` go to the oldest or the newest row. On the alternate screen (a full-screen program) these keys go to the program. In the command input, while it holds text, Shift+Home and Shift+End select instead of scrolling.

### History

`Ctrl+R` in the input's Shell mode, at a prompt, opens the history panel, searching for the text already in the input. The shell gets nothing, unless its prompt mark says it binds `Ctrl+R` itself (or it does not say). A line of several lines always opens the panel. In Agent mode and Ask mode the key does nothing.

Settings, key `history_ctrl_r`: `panel_unless_bound` (the default, as above), `panel` (always the panel), or `shell` (always the shell).

The palette's **Search history** opens the same panel.

While the panel has the keyboard, no key reaches the shell:

| Key | Action |
| --- | --- |
| Enter | Put the selected command in the pane's input |
| `Ctrl+Enter` | Put it in the input and run it, when the shell is at its prompt |
| Up, `Ctrl+R` | Move the highlight one way |
| Down | Move the highlight the other way |
| Type, Backspace, `Ctrl+V` | Change the search. `Ctrl+A` selects it all, so the next character or paste replaces it |
| `Alt+S` | Scope: Everywhere, This repository, This folder, and round again. A pane outside a repository skips This repository |
| `Alt+F` | Hide commands whose latest run failed |
| `Alt+A` | List agents' runs too (hidden until you press this) |
| `Alt+V` | This server's commands only, when the history holds another server's |
| Shift+Delete | Ask how many saved runs would go. A second Shift+Delete deletes every saved run of that command |
| Escape | Close the panel. While the delete question is up, Escape only takes the question away |

Enter does not run the command unless you hold Ctrl. Over a running program or a password read, a command you chose to run waits in the input for the next prompt.

### Find in a pane

`Ctrl+Shift+F` opens a bar over the focused pane. Typing looks for the text in the pane's history and screen. The search is literal and case-sensitive, and it joins only soft-wrapped rows. The text to find is at most 256 bytes. Enter goes to the next match, Shift+Enter to the previous. Escape closes the bar, takes the marks away, and gives the keyboard back.

### Compose

`Ctrl+Shift+Enter` opens the box, gives it the keyboard, or closes it. It never sends. The draft is memory only, at most 256 KiB of UTF-8, and is kept for that terminal after Escape or send. Closing the window can lose it. `Ctrl+S` does not save a file.

| Key | Action |
| --- | --- |
| `Ctrl+Enter` | Run the box's send button: Paste to an agent's own screen (never presses Enter), Put in input (or Run with `compose_send_enter`) at a shell prompt or line-reading program, Send to an ACP agent, or Paste (then Enter with `compose_send_enter`) to any other running program |
| Enter | New line. In the suggestion list: apply the selected row. In find: next match (Shift+Enter: previous) |
| Escape | Close the suggestion list first, then the find field, then leave one caret of several, and only then close the box and keep the draft |
| `F7` | Suggestions for the word at or after the caret |
| Up / Down | Move in the suggestion list, or move the caret |
| `Ctrl+Alt+A` | Add the current misspelling to your personal dictionary |
| `Ctrl+F` | Find in the draft |
| `Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+Y` | Undo and redo |
| `Ctrl+A` | Select all |
| `Ctrl+C`, `Ctrl+X`, `Ctrl+V` | Copy, cut, paste |
| `Ctrl+D` | Add the next match of the selection as another caret |
| Tab | Insert a tab |
| Alt+Up, Alt+Down | Move the line |
| `Ctrl+Home`, `Ctrl+End` | Start and end of the draft |

Zoom keys (`Ctrl+=`, `Ctrl++`, `Ctrl+-`, `Ctrl+0`) still change the window's text size while the box has the keyboard. Every other key stays in the box.

## Mouse in a terminal pane

The mouse works as in other VTE terminals. See [the terminal](terminal.md#mouse) for what programs receive.

| Mouse | Action |
| --- | --- |
| Drag | Select text. Selecting copies it to the PRIMARY selection |
| `Ctrl`+drag | Select a rectangle |
| Double-click | Select a word: letters, digits and `-#%&+,./=?@\_~·`, so a path is one word |
| Triple-click | Select the whole line |
| `Shift`+click | Extend the selection |
| Click | Clear the selection |
| Middle click | Paste the PRIMARY selection |
| Wheel | Scroll the history. On a full-screen program's screen, send Up and Down keys |
| `Ctrl`+wheel | Zoom in and out |
| Right-click | Open the pane's menu. The selection stays |
| `Shift`+right-click | Open the menu while the program takes the mouse. A plain right-click goes to the program |
| `Shift` with any of these | Select and paste even while the program takes the mouse (mc, vim, htop) |

The menu opens at the pointer, flipped up or left to stay in the window. Its rows, top to bottom: **Open link** and
**Copy link** (over a link); **Copy**, **Paste**, **Select all**; **Copy command**, **Copy output**, **Run again** and
**Ask about this** (under **This command**, over a finished command); **Find…**, **Compose**, **Split right**,
**Split below**, **Start an agent here…**, **Agent access**, **Classic mode**, **Start this again after a restart**; **Reset terminal**, **Reset and clear**;
**Close pane**. With AI features off, **Ask about this**, **Start an agent here…** and **Agent access** are left out. In
a Classic pane, **Start an agent here…** and **Agent access** are greyed. Rows that cannot act are greyed (Copy with
nothing selected). Up and Down move the highlight, Enter runs it, and Escape or a click outside closes the menu; that
click does nothing else.

Block actions appear only while the block is hovered or has the keyboard (at rest opacity until the pointer is over the
bar). While an action has the keyboard, typing does not reach the shell underneath; Escape gives the keyboard back to
the pane.

Keys a program in a pane receives follow xterm (`TERM=xterm-256color`): cursor keys send `ESC [ x`, or `ESC O x` after
the program turns on application cursor keys (`ESC [?1h`, as mc and vim do). Modified keys use xterm's forms (Shift+Up
`ESC [1;2A`, Ctrl+Right `ESC [1;5C`, Ctrl+F5 `ESC [15;5~`). Shift+Tab sends `ESC [Z`, and Alt prefixes `ESC`. F1 to F12
all reach the program.

## Editor

These are the editor in `boltty`. The text editor you start with `boltty-cli edit` is [below](#text-mode-editor).

| Key | Action |
| --- | --- |
| `Ctrl+S` | Save |
| `Ctrl+W` | Close the editor tab |
| `Ctrl+G` | Go to a line |
| `Ctrl+F` | Find |
| `Ctrl+H` | Find and replace |
| `F3`, `Shift+F3` | Next or previous match, when the find query is not empty |
| `Ctrl+Z` | Undo. `Ctrl+Shift+Z` or `Ctrl+Y` redo |
| `Ctrl+X`, `Ctrl+C`, `Ctrl+V` | Cut, copy, paste. Copy with no selection copies the line |
| `Ctrl+A` | Select all |
| `Ctrl+D` | Add the next match of the selection as another caret |
| `Ctrl+Shift+L` | Select all matches |
| `Ctrl+L` | Select lines |
| `Ctrl+U` | Undo the last added cursor |
| `Ctrl+/` | Toggle a line comment |
| `Ctrl+]`, `Ctrl+[` | Indent or outdent the lines |
| `Ctrl+Shift+[`, `Ctrl+Shift+]` | Fold or unfold the block at the caret |
| `Ctrl+K Ctrl+0`, `Ctrl+K Ctrl+J` | Fold or unfold every block |
| `Ctrl+Shift+.` | Go to symbol (the outline menu) |
| `Ctrl+Enter` | Insert a line below |
| Shift+Tab | Outdent |
| Alt+Up, Alt+Down | Move the line |
| `Ctrl+Alt+Shift+Up`, `Ctrl+Alt+Shift+Down` | Copy the line up or down |
| `Alt+Shift+Up`, `Alt+Shift+Down` | Add a cursor on the line above or below |
| `Alt+Shift+Right`, `Alt+Shift+Left` | Grow or shrink the selection |
| `Ctrl+Left`, `Ctrl+Right` | By word |
| `Ctrl+Home`, `Ctrl+End` | Start and end of the file |
| `Ctrl+Up`, `Ctrl+Down` | Scroll one line, without moving the caret |
| `Ctrl+Backspace`, `Ctrl+Delete` | Delete the word before or after the caret |
| Escape | Collapse the selection to the caret, or close a language-server popup |
| `F7` | Next change in the review band (an agent's edits, or uncommitted changes). `Shift+F7` steps back |
| Enter, Escape | While the review band has the keyboard: accept or reject that change. Nothing is written until you save. On your own uncommitted changes, Enter does not throw the lines away |
| Alt+click | Add a cursor |
| Shift+click | Extend the selection |
| Drag | Select |

Home moves to the first non-space on the line when you are not already there.

`Ctrl+K` starts a two-key chord. `Ctrl+K` then `Ctrl+D` skips a match. `Ctrl+K` then `Ctrl+I` shows hover from the language server. `Ctrl+K` then `S` saves every dirty editor tab. `Ctrl+K` then `Ctrl+R` puts HEAD's lines back for the marks the selection touches, in the buffer only.

Language servers, when you have installed one for the file:

| Key | Action |
| --- | --- |
| `Ctrl+Space` | Completions |
| `Ctrl+Shift+Space` | Signature help |
| `F2` | Rename the symbol. Enter applies it, Escape cancels, `Ctrl+A` selects the new name |
| `F8`, `Shift+F8` | Next or previous problem |
| `F12` | Go to definition |
| `Alt+Left` | Back from a jump |
| `Ctrl+Shift+M` | Show or hide the problems list |
| `Ctrl+.` | Code actions |

In a completion list, Up and Down move, Enter or Tab inserts the selected item, Escape closes it.

The tools panel's Files tree, while it has the keyboard: `L` and `Shift+L` step its line style (Git graph, Quiet, Trace, Off), saved as `files_tree_lines`. Cards is not a Files style.

### Text-mode editor

`boltty-cli edit` uses these keys. Accept changes the buffer only. `Ctrl+S` writes the file.

| Key | Action |
| --- | --- |
| Arrows, Home, End, Page Up, Page Down | Move. Shift plus the same key extends the selection |
| Type, Enter, Tab | Replace the selection |
| Backspace, Delete | Erase |
| `Ctrl+Z` | Undo |
| `Ctrl+Y` | Redo |
| `Ctrl+S` | Save |
| `Ctrl+Q` | Quit. Asks before discarding unsaved changes |
| `Ctrl+C` | Quit, and asks if there are unsaved changes |
| `Ctrl+F` | Find. Type the query, Enter finds the next match and wraps, Escape closes find |
| `F1` | Help |
| Tab, Shift+Tab | Next or previous review hunk, when hunks are pending and find is closed. Otherwise Tab inserts a tab |
| `F5` | Accept the selected hunk, or the next pending hunk |
| `F6` | Reject the selected hunk, or the next pending hunk |
| `F7` | Accept all pending hunks |
| `F8` | Reject all pending hunks |
| Escape | Cancel find or the quit question. Otherwise close help and clear the selected hunk |
| `Y` or `y` | At the quit question: discard unsaved changes |
| `N` or `n` | At the quit question: stay |

## Agents

| Key | Action |
| --- | --- |
| `Ctrl+Shift+G` | Open the agent picker, or close it. Enter starts the highlighted tool. With AI features off, nothing opens |
| `Ctrl+Shift+A` | Toggle agent access for the focused terminal. With AI features off, the key goes to the program |
| `Ctrl+Shift+K` | The focused pane's input to Ask and back |
| `Ctrl+Shift+H` | Open or close the help panel beside the panes; while it is in its own window, bring that window to the front |
| `Ctrl+Shift+S` | Over a running program (an agent or any other): open the side shell's bar with the keyboard in it, give it the keyboard, or hide it. At a shell prompt, nothing |
| `Ctrl+Shift+Escape` | Stop agents. See the top of this page |
| `Ctrl+Shift+F6` | The newest block's actions |

In the agent picker, the arrows move, Enter starts the selected tool in a new pane, and Left or Right switches between a split to the right and a new tab. Typing narrows the list. A tool that is not installed is greyed, not hidden. Backspace edits the filter.

In a Classic pane, `Ctrl+Shift+G`, `Ctrl+Shift+A` and `Ctrl+Shift+K` do nothing and show the notice: Not in a Classic pane: turn Classic off first. In a remote window, `Ctrl+Shift+K`, `Ctrl+Shift+H` and `Ctrl+Shift+O` show why they are not available there.

## Settings

`Ctrl+,` opens and closes Settings. While Settings is open, its keys come first. `Ctrl+F6` still reaches the window's controls. Other window commands wait.

| Key | Action |
| --- | --- |
| Escape | Close an open sign-in dialog or cancel a Remove or Sign out question, close an edit without saving, put a theme preview back, or close Settings. In Add agent, Escape closes the editor and writes nothing |
| Tab, Shift+Tab | Move between controls |
| `Ctrl+PageDown`, `Ctrl+PageUp` | Next or previous Settings page |
| Enter | In a one-line field: apply the value. In a multiline text area (such as a system prompt): insert a new line (`Ctrl+Enter` applies the value). On a theme card you have moved to: save that theme. In Add agent: Done |
| `Ctrl+A` | In a field: select all, so the next character replaces it. One-line fields have the other [field keys](#edit-a-field) too |
| Backspace | In a text area: delete the last character, or the whole text when it is selected |
| Left, Right, Up, Down | On a theme card: preview another theme. On a slider: step it (Left and Down one way, Right and Up the other) |

## Attached terminal

These keys work in a terminal attached with `boltty-cli attach NAME`, or with `boltty-cli connect HOST NAME` where there
is no display (see [attaching from another terminal](terminal.md#attaching-from-another-terminal)). Everything else goes
to the pane as typed. The prefix is `Ctrl+Space` by default (`attach_prefix`; any Ctrl chord with a letter, Space or
`\`, or none).

| Key | Action |
| --- | --- |
| prefix, then the prefix again | Send the prefix to the program |
| prefix, then `d` | Detach |
| prefix, then `s` | Open the picker of sessions and their panes |
| prefix, then `[` | Open [copy mode](terminal.md#copy-mode) |
| prefix, then `o`, or Right or Down | The session's next pane (with **Keys after the prefix** set to tmux's) |
| prefix, then Left or Up | The session's previous pane (the same setting) |
| prefix, then `?` | Show these keys (the same setting) |
| prefix, then any other key | Nothing, and the prefix ends |
| `Ctrl+\` | Detach, only while the prefix is none (`attach_detach_key`) |
| Up, Down or `k`, `j` | In the picker: move |
| Enter | In the picker: choose |
| Escape or `q` | In the picker or the keys screen: close |

While the picker is open, nothing you type reaches a pane.

## Command palette

`Ctrl+Shift+P` opens the palette, or closes it. You can also click the title bar's search box. The query is at most 256 bytes. Matching ignores case. An empty query lists every command, in the order below. Otherwise a command is listed when its name starts with what you typed, when one of its words does, or when the text appears inside the name. Letters scattered through a name do not match: `spl` finds Split right, not Show or hide the tools panel. A query that is not empty also offers, last, to run that text in the pane that had the keyboard.

Up and Down move. Enter runs the row. Escape closes the palette. Backspace erases. Typing filters and selects the first row again.

Commands, in list order. A key in the last column is the same command's shortcut. **Larger text** is also `Ctrl++`. The palette shows the first key only.

| Command | Key |
| --- | --- |
| New tab | `Ctrl+Shift+T` |
| Split right | `Ctrl+Shift+D` |
| Split down | `Ctrl+Shift+E` |
| Close pane | `Ctrl+Shift+W` |
| Hide editor | `Ctrl+Shift+W`, while an editor is shown. Hides it at once and keeps its tabs and unsaved edits. Offered only then, just after Close pane |
| Show editor | none. Offered while an editor on the active tab is hidden |
| Show or hide the tools panel | `Ctrl+Shift+B` |
| Switch to side tabs, or Switch to top tabs | none. The label follows the layout you have. The choice is saved |
| Settings | `Ctrl+,` |
| Accounts & models… | none. Left out when AI features are off. Also found by searching keys, api keys, sign in, chatgpt or providers |
| Servers… | none. Also in the app menu. Opens Settings on its Servers page |
| Compact the conversation | none. Left out when AI features are off or in a remote window. Also found by searching compact, summarise, summarize, context window, ask or help |
| Search history | `Ctrl+R` |
| New worktree tab | none. Left out in a remote window |
| Start an agent in a new worktree | none. Left out when AI features are off or in a remote window |
| Worktrees | none. Left out in a remote window |
| Connect to host… | none. Also in the app menu. Opens a window for the session server on another machine over ssh (see [the terminal](terminal.md#a-window-for-another-machine)) |
| About Boltty | none |
| Next session | `Ctrl+Tab` |
| Rename tab | `Ctrl+Shift+R` |
| Move tab up | `Ctrl+Shift+Page Up` |
| Move tab down | `Ctrl+Shift+Page Down` |
| New window | `Ctrl+Shift+N` |
| Switch project | `Ctrl+Alt+P` |
| Pane to the left | `Ctrl+Alt+Left` |
| Pane to the right | `Ctrl+Alt+Right` |
| Pane above | `Ctrl+Alt+Up` |
| Pane below | `Ctrl+Alt+Down` |
| Copy | `Ctrl+Shift+C` |
| Paste | `Ctrl+Shift+V` |
| Copy mode | `Ctrl+Shift+X`. Left out when Keyboard copy mode is off |
| Find | `Ctrl+Shift+F` |
| Open file | `Ctrl+Shift+O`. Greyed in a remote window |
| Compose | `Ctrl+Shift+Enter` |
| Larger text | `Ctrl+=` |
| Smaller text | `Ctrl+-` |
| Reset zoom | `Ctrl+0` |
| Block cards | `Ctrl+Shift+F6` |
| Window controls | `Ctrl+F6` |
| Start an agent | `Ctrl+Shift+G`. Left out when AI features are off; greyed in a Classic pane |
| Ask for a command | `Ctrl+Shift+K`. Left out when AI features are off; greyed in a Classic pane or remote window |
| Help panel | `Ctrl+Shift+H`. Left out when AI features are off; greyed in a remote window |
| Open in its own window | none. Moves the help panel into a window of its own. Left out when AI features are off; greyed in a remote window |
| Side shell | `Ctrl+Shift+S`. Does nothing at a shell prompt |
| Pane agent access | `Ctrl+Shift+A`. Left out when AI features are off; greyed in a Classic pane |
| Stop agents | `Ctrl+Shift+Escape`. Left out when AI features are off |
| Resume agents | none. Left out when AI features are off |
| Pane Classic mode | none. Switches Classic mode for the pane that had the keyboard |
| Move project up | none. The shown tab's project. With top tabs, with grouping off, or while the filter has text, the status line says: Projects move in the side tabs, with grouping per project on. |
| Move project down | none. The same, one place down |
| Restart session server | none. Local windows only; also in the app menu. Hands the shells over to the installed build, so they keep running and it asks nothing, or says why not. With no server it starts one |
| Reset session server… | none. Local windows only; also in the app menu. Ends every shell and starts the server afresh. Asks first: Reset the session server?, with a line for each shell the server holds, those of other windows too. Keep it holds the keyboard, so Enter and Escape keep; the other button is Reset server. With no server it starts one at once |
| Update the session server | none. Local windows only; also in the app menu. Moves the running server to the installed build and keeps its shells, or says why not. With `keep_shells_on_upgrade` off, it says how many would end and the window asks |
| Stop session server | none. Local windows only. Asks first: Stop the session server?, with a line for each shell the server holds, those of other windows too. Keep it holds the keyboard; the other button is Stop server. Afterwards the window has no server. Editor tabs stay |
| Disconnect from HOST | none. Remote windows only; also in the app menu. Closes the window and leaves everything on HOST running |
| Stop server on HOST… | none. Remote windows only; also in the app menu. Asks first, then stops the session server on HOST and ends its shells |
| Move tab to project… | none. Lists the window's other projects and groups, and New group…, to put the shown tab in. Listed while tabs are grouped by project |
| Move tab back to its folder's project | none. Only for a tab that was put elsewhere |
| Move tab to new window | none. Moves the shown tab into a window of its own. Left out, as the rows for windows below are, while each window shows every tab or the server is an older one |
| Move tab to window: TITLE | none. One row for each other open window, the most recently used first |
| Move project to new window | none. Moves the shown tab's project, with all its tabs and open files, into a window of its own. Listed while tabs are grouped by project and the shown tab is in one |
| Move project to window: TITLE | none. The same into another open window, one row for each |
| Merge all windows into this one | none. Also in the app menu, as Merge all windows. Moves the tabs of every other open window here |
| Reopen closed window… | none. Also in the app menu. Lists the closed windows, to reopen one or end its shells |
| Go to a tab | none. One row for each tab except the one you are on |

Picking a shortcut command presses that key, so it does what the key does in the layout you have. With side tabs, **Next session** opens the switcher, because that is what `Ctrl+Tab` does there. The palette's own key is not a row: it would only close the palette.

While any popover is open (the palette, a menu, the picker), Escape closes it, and Tab and Shift+Tab move between its controls and wrap. They do not leave it.

## Menus and questions

A pane menu, the app menu, and the other popovers take Up, Down, Home, End and Enter on their rows, once a row has the keyboard. Escape closes the popover. A click outside closes it and does nothing else.

The close question takes the keyboard. `Ctrl+Shift+W` again confirms. Escape keeps the pane. Enter keeps it when the keyboard is not on a button. Tab, the arrows, Enter and Space activate a button that has the keyboard. A repeating close key is ignored.

<!-- sources: crates/boltty-state/src/keys.rs (BINDINGS, Action), crates/boltty-state/src/command_palette.rs (commands, SHORTCUT_COMMANDS, QUERY_LIMIT, rank), crates/boltty-state/src/context_menu.rs, crates/boltty/src/main_window.rs (shortcut, controls_key), crates/boltty/src/main_window/side_tabs.rs, crates/boltty/src/main_window/tab_switcher.rs, crates/boltty/src/main_window/tab_rename.rs, crates/boltty-core/src/tab_name.rs, crates/boltty-core/src/engine.rs (tab_rename), crates/boltty-core/src/shell/boltty.fish, crates/boltty/src/main_window/command_palette.rs, crates/boltty/src/main_window/context_menu.rs, crates/boltty/src/main_window/classic_pane.rs, crates/boltty/src/main_window/copy_mode.rs, crates/boltty/src/main_window/help_panel.rs, crates/boltty/src/main_window/help_window.rs, crates/boltty/src/main_window/remote_link.rs, crates/boltty/src/main_window/find_bar.rs, crates/boltty-state/src/pane_find.rs, crates/boltty/src/main_window/history_panel.rs, crates/boltty-state/src/history_panel.rs, crates/boltty/src/pane/command.rs, crates/boltty-state/src/config.rs (history_ctrl_r, LineStyle), crates/boltty/src/pane.rs (history scroll, zoom), crates/boltty-state/src/pane_input.rs, crates/boltty/src/pane/compose.rs, crates/boltty/src/main_window/compose_box.rs, crates/boltty-state/src/compose_box.rs (LIMIT), crates/boltty/src/editor_pane.rs, crates/boltty-editor/src/lib.rs (key), crates/boltty/src/editor_pane/lsp.rs, crates/boltty/src/editor_review.rs, crates/boltty/src/editor_git.rs, crates/boltty-cli/src/tui.rs (HELP), crates/boltty-cli/src/attach/keys.rs, crates/boltty/src/settings.rs (key, field_key), crates/boltty/src/main_window/settings_window.rs (settings_key), crates/boltty/src/settings/pages/keys.rs, crates/boltty/src/main_window/close_question.rs, crates/boltty/src/main_window/server_control.rs, crates/boltty/src/main_window/editors.rs, crates/boltty/src/main_window/side_drag.rs (move_side_by_key), crates/boltty/src/main_window/agent_picker.rs, crates/boltty/src/main_window/project_switcher.rs, crates/boltty/src/main_window/floating.rs, crates/boltty/src/popover.rs, crates/boltty-state/src/list_selection.rs, crates/boltty/src/pane/actions.rs, crates/boltty/src/main_window/tools.rs (Files L) -->
