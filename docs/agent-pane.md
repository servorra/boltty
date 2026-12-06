# Start an agent in a pane

One action opens a new pane running an agent's own command-line tool, with agent
access already on for that pane only. Boltty makes no AI calls of its own and stores
no keys or logins: it starts the tool you installed, the same as typing its name.

## In the window

- The **Agent** button next to Split, **Start an agent…** in the command palette, or
  **Ctrl+Shift+G** opens the picker. The palette also lists **Start agent NAME** for
  each installed tool.
- The picker lists the tools from the config. A tool whose command is not on `PATH`
  is shown greyed as "not installed" and cannot be started.
- **Enter** starts the highlighted tool. **Open in** is a split to the right of the
  focused pane (the default) or a new tab: Tab, Left or Right switches it, or click it.
  The pane opens in the focused pane's folder.
- The new pane runs your normal shell, and the tool's command is typed into it. When
  the tool exits you are back at a prompt in the same pane. A tool with an `acp_command` instead starts in
  Blocks: the session server runs that command as the pane's agent over the Agent Client Protocol.
- The input under a pane starts one too: its **Agent** half of the Shell | Agent switch takes a task, Enter
  starts the tool named in its chip in this pane with the task as its first prompt, Alt+Enter in a split
  ([command input](terminal.md#command-input)).
- Agent access is on for the new pane alone (`agent_pane_access`, default
  `read+run`). While the tool runs, the pane is drawn as an agent pane (amber edge and
  chip) and its title starts with the tool's name. Ctrl+Shift+Escape still revokes
  every agent at once.
- Recent credits commands an agent ran to the agent by name, not to the pane.
- The **New git worktree** row is shown as "Coming next".
- While the tool runs, a strip over the pane names it, with the pane's branch or folder and its state (working,
  needs you, done).
- Turning [AI features](ai-features.md) off removes the button, the palette entries, the shortcut, the strip and the question bar.

## Blocks

A pane whose agent speaks the Agent Client Protocol shows **Blocks**: the agent's turn drawn by Boltty instead of
its terminal screen. A strip over the pane names the tool, the pane's branch or folder and the agent's state, with a
**Blocks | Terminal** switch.

- One row for each prompt you sent and for each thing the agent wrote; a 30 px row for each tool it ran, which opens
  to show its output; a card for each file it edited, with the diff; and a card for a permission request, with one
  button per option the agent offers. An answered, cancelled or withdrawn request shrinks to one line.
- Only a click on a card's button, or Enter or Space on the button that has the keyboard, answers the agent. A card
  never takes the keyboard from the prompt box under the rows.
- The prompt box holds several lines: Shift+Enter starts a new one, Enter sends. A prompt sent while the agent's turn
  runs waits and goes out when the turn ends.
- **Terminal** shows the whole transcript as plain text. Select it with the mouse and copy with Ctrl+Shift+C, or
  copy all of it with **Copy all**.
- An open tool row shows the tool's output in the terminal font, masked like everything else an agent shows: the
  first 200 lines, then **Show N more lines**.
- With AI features off, the pane shows its terminal and nothing of the agent.

## Questions from an agent's permission hook

An agent that runs a hook before it acts (a permission hook) can ask through Boltty instead of its own menu:

```sh
boltty-cli hook ask --pane "$TAB_ID" --text "Run cargo test?" --options yes,no --timeout 60
```

The question shows as a bar on that pane, with one button per option. The hook prints one word and exits 0:
`allow` after a click on Yes, `deny` after a click on No, and `ask` when nobody clicks before the timeout (default
60 s, at most 600 s), with AI features off, or with no Boltty to ask. `ask` means "leave it to the agent's own menu". The
hook never answers `allow` without a click, and the bar never types anything into the pane. It finds Boltty through
`BOLTTY_SOCKET`, which Boltty sets for every program in its panes, and only a program running in that pane can ask
there. `--pane` is the pane's tab id as the socket API names it.

## From the command line

```sh
boltty-cli agent claude              # split right of the focused pane, in the current folder
boltty-cli agent codex ~/git/weather # in a given folder
boltty-cli agent pi --tab            # in a new tab
boltty-cli agent --list              # "name<TAB>command<TAB>found|not installed", in config order
```

`NAME` matches a tool's name (case ignored) or its command. `boltty-cli agent` asks the
running Boltty (`--socket PATH`, default the usual socket) to open the pane; with no
Boltty on the default socket it starts one first. It exits 0 when the pane opened,
1 when the tool is not installed (no pane opens) or another error, and 2 for bad
arguments or with AI features off. It needs owner rights, so run it from a terminal
outside Boltty's panes; inside Boltty use Ctrl+Shift+G.

## Config

```json
"agents": [
  {"name": "Claude Code", "command": "claude"},
  {"name": "Codex",       "command": "codex"},
  {"name": "Pi",          "command": "pi"}
],
"agent_pane_access": "read+run"
```

Those are the defaults. `command` is typed into the shell as written, so it may carry
arguments. `agent_pane_access` is `read+run` or `off`.
