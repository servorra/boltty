# Changelog

## Unreleased (1.8.0)

The new window, built on gpui-ce, becomes usable for daily work.

### Fixed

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
- Every Settings row takes effect at once: status line, opacity, interface and terminal font, size, line height,
  cell width, cursor blink, command input and new agent pane access.
- The selected option of a segmented Settings row shows.
- A failed start of the session server says why, instead of "server startup timed out".

### Added

- Shift+PageUp and Shift+PageDown scroll the history a screen at a time; Shift+Home and Shift+End go to the top and
  the bottom (in the command input they still select while it holds text). Typing in the command input jumps back
  to the bottom.
- The sticky line at the top of a pane names the command whose output is showing.
- Ctrl+Alt+arrows move focus between splits. Clicking a pane also moves the session's focus.
- In a narrow window a pane keeps at least 60 columns: the tools panel hides first, then the side tabs fold to
  icons. Both come back as the window widens.
- Settings > Appearance: dark and light theme lists with preview (Up, Down, Enter, Escape), the window's colour
  tokens with Reset, and Save as new theme, Import and Export.
- Settings > Terminal: 40 built-in colour schemes.
- Programs in the terminal can copy to and read from the clipboard (OSC 52), following the Clipboard switches.
- A command that runs longer than Notify after gets a desktop notice and a line in the status line.
- Middle click in the command input pastes the primary selection.

### Changed

- Settings has no Blocks row until the new window draws card-style blocks; a block_style in the file is kept.

### Checks

- The themes gate finds its coloured terminal sample by its pixels, since block headers in Classic input now have
  rows of their own.
