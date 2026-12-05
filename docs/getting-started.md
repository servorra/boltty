# Getting started

Start `boltty` on Linux with a graphical display. Ctrl+Shift+T opens a tab;
Ctrl+Shift+D/E splits right/below. Click a pane to focus it. New terminals use
the focused terminal's folder, falling back to the server's home only when unknown.
See [shortcuts](shortcuts.md) and [configuration](config.md).

## The calm window

The Boltty icon at the left of the title bar opens a menu with Settings and About Boltty (the version, the
credit, the copyright and the licence).
The first time Boltty runs, its logo plays once above the first prompt in the first tab (Settings > General, "Logo
at first start"); `boltty-gui +logo` draws it again in any terminal. With the editor input, what you type waits for
the prompt and runs after the logo; with the classic input, or in another terminal, a key ends it at once and is not
lost. With `NO_COLOR` set, or into a pipe or a file, it prints the plain characters.
Tabs sit in the title bar, each named for its folder, with a green dot while a command runs
and an amber one on an agent's tab (the agent's tab stays amber while its program runs); **+** opens a tab and the mark beside the active tab
closes it. The search field opens the command palette, and the gear opens [Settings](settings.md)
(or Ctrl+,). The tools panel on the left lists the focused pane's folder (Files), recent events
(Recent) and agent activity with each pane's agent access (Agents); above the Files list, the
search icon opens the command palette and **+** opens a tab; Ctrl+Shift+B or the title
bar's left button hides it. Drag the hairline between panes to resize them. The status line at
the bottom names the session, the tabs, the server and masking. Settings › Appearance › Layout
moves tabs down the left, hides the status line or brings back the older command cards.

[Themes](themes.md) describe the built-in
palettes and user files; [AI features](ai-features.md) describes turning them off for a plain terminal.

## Agents and safety

GUI terminals deny agents by default. Ctrl+Shift+A grants/revokes the focused
terminal; Ctrl+Shift+Escape revokes all agents and cancels pending agent waits,
even in a prompt. It does not kill running commands. **Resume agents** in the
command palette lets agents start again; grant each pane again with its switch or
Ctrl+Shift+A. Agent output reads are
masked, as are your terminal view, block copies, scrollback search and OSC 52 text.
Owner raw-output archives remain available through the socket.
[Read the limits](agent-api.md#masking-and-its-limits)
before allowing access to sensitive sessions. `boltty mcp [--socket PATH]` is an
agent-only MCP server; the [socket API](agent-api.md) also supports direct clients.

## Blocks, images and links

Boltty starts bash and zsh with its own OSC 133 prompt marks (after your own `~/.bashrc` or `~/.zshrc`),
so commands become blocks and the [command input](terminal.md#command-input) works with no setup. Other
shells need to emit OSC 133 markers themselves.
Hover a card, or focus it with Ctrl+Shift+F6, to show Copy, Rerun and Ask agent. Copy gives the
masked text, including stars. Rerun opens a new terminal; Ask agent queues selected
text as a task, not a new agent process. The palette also offers block selection
and collapse. Large/truncated blocks need an explicit API selection.
Ctrl+Shift+P or the search field opens the palette.

Kitty direct-transfer PNG/RGB/RGBA images are clipped to panes. File/shared-memory
transport, cropping, animation and z-order are not supported. See [image details](design-m2.md).
Ctrl+Shift+F searches scrollback, including soft wraps; Enter/Shift+Enter navigates.
Hover underlines a complete visible-row HTTP/HTTPS URL; only Ctrl+click opens it.
OSC 52 clipboard writes are enabled by default; reads require an explicit config opt-in.

## Edit and review

Click `path:line[:col]`, choose Open file, or press Ctrl+Shift+O. Relative paths
use that terminal's directory; an unknown directory is an error, not a guess.
Remote terminal file clicks are refused. Editor panes support selection, find,
undo/redo and Ctrl+S save; file changes on disk are detected before overwriting.
Load changes imports proposal JSON with an exact `base` and `edits` containing
`start`, `end`, `text`. Accept/reject each hunk or all pending hunks; accepting
changes memory only until save. Stale hunks cannot apply. See [editor API](editor-panel-api.md).

For a terminal without a display server, run:

```sh
boltty edit src/main.rs:20:3
boltty edit src/main.rs --review proposal.json
```

The text-mode editor uses the same file/edit/review core. Its review JSON format
is `{"hunks":[{"start":0,"end":3,"replacement":"new"}]}`: UTF-8 byte ranges in
the opened file. This differs from the GUI import format. Ctrl+S saves; Ctrl+Q
quits with confirmation for unsaved changes. F1 lists its controls.

## Compose prompts

Focus a terminal and press Ctrl+Shift+Enter or choose Compose. (In the new window,
`boltty-gui`, the box opens at the bottom of the pane and Ctrl+Enter does what its
button says: see docs/terminal.md, "Compose box".) Enter adds a line;
Ctrl+Enter sends one bracketed paste to the captured terminal, with no extra Enter
unless configured. Drafts are limited to **256 KiB UTF-8**; the window sends large
pastes in ordered 64 KiB pieces. A failed send keeps the draft but may have delivered
a prefix: inspect the target before retrying. Escape and successful send retain
the draft for that terminal. Closing the window can lose these memory-only drafts.

Misspellings are underlined. F7 requests suggestions, arrows select, Enter replaces;
Ctrl+Alt+A adds a personal word. Paths, flags, code identifiers, URLs and backtick
spans are excluded. Dictionaries come from the system's Hunspell directory.

## Sessions, restoration and notifications

Closing a window leaves the server and shells running; reopen to reattach.
Explicitly closing the last terminal ends its server. Running sessions and history
do not survive server loss or reboot. With `restore_layout` enabled, a fresh local
server can create new shells in saved folders and restore splits/focus/sizes;
it never reruns saved commands or restores old output. An existing workspace wins.
`boltty attach HOST` uses key-based SSH and requires Boltty on the remote host.

`notify_after_seconds` defaults to 10; 0 disables notices. Completed OSC 133 blocks
at or above that duration notify only when their terminal was unfocused at the
completion marker. Reattaching does not replay old notices. Notifications contain
exit status only, not command text or output. See [Linux packaging](release-linux.md).
