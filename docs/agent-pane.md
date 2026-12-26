# Start an agent in a pane

Boltty starts a tool you installed. It makes no calls of its own for that tool, and it stores no keys or logins for it. A pane you open for an agent is the only pane that agent can use, unless you grant another.

Turning [AI features](ai-features.md) off hides all of this. The picker does not open, the input has no Agent mode, and the strip, question bar, Blocks view and agent cards are not drawn.

## From the input

The input under a pane has a Shell | Agent | Ask switch. In **Agent**, you type a task. A chip on the switch names the tool that will run. Enter starts that tool in this pane with the task as its first prompt. Alt+Enter starts it in a split to the right of this pane.

If the config has no tools, the status line says `No agent tools in the config ("agents").`

A tool with an `acp_command` starts in [Blocks](#blocks). The session server runs that command as the pane's agent, in the focused pane's folder, then sends the task. Any other tool has its command typed into the shell, with the task quoted as one argument behind it. Control characters are left out of the task first (a newline stays, inside the quotes). A task that starts with `-` is refused, because the tool would read it as an option: the status line says to start it with a word, and the task stays in the input. Boltty quotes for bash, zsh and fish. For any other shell it refuses and says to start the agent from one of those three.

## The picker

**Ctrl+Shift+G** opens the picker, and closes it if it is already open. **Start an agent** in the command palette does the same. With AI features off, the shortcut is taken and the picker does not open.

The picker lists the tools from the config, in that order. Typing narrows the list. A tool whose `command` is not on `PATH` is shown greyed as "not installed" and cannot be started. It is never hidden. Up and Down move the highlight. Enter starts the highlighted tool. Left and Right switch where it opens: a split to the right of the focused pane (the default) or a new tab. The footer names that choice, the focused pane's folder, and the agent access the new pane will get.

A **New git worktree** switch sits under the list. With it on, Enter does not start the tool. It opens the New worktree dialog with the selected tool. The command palette's **Start an agent in a new worktree** opens that dialog with the first tool chosen. It is not listed while AI features are off.

The new pane opens in the focused pane's folder. A tool without `acp_command` runs in your normal shell: Boltty waits for the shell's prompt (up to 15 seconds, then types anyway) and types the command. When the tool exits you are back at a prompt in the same pane. A tool with `acp_command` does not type into the shell. The session server runs that command. If its program is not on `PATH`, or a quote in `acp_command` is not closed, nothing starts and the status line says why. The list's "not installed" mark follows `command`, not `acp_command`, so a tool can look installed and still fail to start, or look missing while its protocol command is the one Boltty would run.

## Blocks

A pane whose agent speaks the Agent Client Protocol shows **Blocks**: the agent's turn drawn by Boltty, not the terminal grid. A strip over the pane names the tool, the pane's branch or folder and the agent's state, with a **Blocks | Terminal** switch. The strip's **Compose** button is as high as the switch, and **Needs you** shows as a small chip.

- One row for each prompt you sent and for each thing the agent wrote.
- A 30 px row for each tool it ran: an icon for the kind of tool (search, read, edit, run and the rest), the verb in a muted colour ("Searched", "Read", "Edited", "Ran") and its target in the terminal font, with a hairline between rows. A row opens to show the output, in the terminal font, masked like everything else an agent shows. A long text draws its newest 200 lines and says how many earlier lines are not shown (`12 earlier lines not shown`).
- A card for each file it edited, with the diff.
- A card for a permission request, with one button per option the agent offers. An answered, cancelled or withdrawn request shrinks to one line.

Only a click on a card's button, or Enter or Space on the button that has the keyboard, answers the agent. A card never takes the keyboard from the prompt box under the rows. Enter there sends the prompt.

The prompt box holds several lines. Shift+Enter starts a new line. Enter sends. A prompt sent while the agent's turn runs waits, and the waiting prompts go out together as one prompt when the turn ends. While the compose box is open under the pane, it is the only input: the prompt box steps aside, and comes back when the compose box closes. The compose box sends to the same agent.

**Terminal** shows the whole transcript as plain text. Select it with the mouse and copy with Ctrl+Shift+C, or copy all of it with **Copy all**.

With AI features off, the pane shows its terminal and nothing of the agent.

## Other agents: the strip and the question bar

A tool without `acp_command` keeps its own screen. While it runs, a strip over the pane names it, with the pane's branch or folder and its state. There is no Blocks switch.

An agent that runs a hook before it acts can ask through Boltty instead of its own menu:

```sh
boltty-cli hook ask --pane "$TAB_ID" --text "Run cargo test?" --options yes,no --timeout 60
```

`--pane` is the pane's tab id, as the socket API names it. `--text` is the question. `--options` is a comma-separated list (the default is `yes,no`). `--timeout` is how many seconds to wait: 1 to 600, default 60.

The question shows as a bar on that pane, on the oldest open question for a pane of the active tab, with one button per option. The first letter of each option is shown in capitals. A click sends that option. The bar never types anything into the pane.

The hook prints one word and a newline, and exits 0:

- `allow` after a click on `yes` or `allow`
- `deny` after a click on `no` or `deny`
- `ask` for every other case: another option, no click before the timeout, bad arguments, AI features off, no session server, or a refusal

`ask` means "leave it to the agent's own menu". The reason is printed on stderr. The hook never prints `allow` without a click.

It finds Boltty through `BOLTTY_SOCKET`, which Boltty sets for every program in its panes, or the usual socket if that is unset. Only a program running in that pane can ask there. The server accepts a question of 1 to 500 characters with no control characters, and 1 to 4 options made of lower-case letters, digits, `-` and `_`. The question text is masked before it is shown.

With AI features off, the strip and the bar are not drawn, and the hook prints `ask`.

## Commands behind an agent: the side shell

While an agent, or any other program, runs in a pane, `Ctrl+Shift+S` (or **Shell** on an agent's strip) opens a bar
at the pane's foot with a shell of the pane's own, started in the program's folder. Commands typed there run in that
shell, apart from the program's terminal: use it for what you would rather not ask the agent to do, `sudo` among
them. The program sees nothing of it, and no agent can list, read or type into it through Boltty's socket.

- `Ctrl+Shift+S` opens the bar with the keyboard in it; with the bar open, it gives the bar the keyboard; with the
  keyboard in the bar, it hides it. Esc gives the keyboard back to the pane and leaves the bar open. At a shell
  prompt, with nothing running, the key does nothing. The side shell works with AI features off too, and in
  Classic panes.
- Each command becomes a block in a drawer above the bar: the command, its exit status and the last lines of its
  output, masked as an agent would see them. **Fold** folds the drawer into a 30 px strip that counts the blocks and
  names the last failure (`2 blocks · last: exit 7`); a click on the strip or **Open drawer** opens it again.
- `Ctrl+C` in the bar, or **Stop** on a running block, interrupts the side shell's command, never the agent.
  Hiding the bar leaves a running command running, and the strip's button reads **Shell · running**. Closing the
  pane asks first, naming the command.
- When `sudo` (or any program) reads a password with echo off, the field shows nothing while you type, the bar says
  "Hidden · not logged · not sent", and the keys go straight to the program: the password is never drawn, logged,
  saved in history or sent to the agent.
- **Send to agent** on a block pastes the command, `exit N` when it failed, and the masked output into the agent's
  terminal as one bracketed paste, and never presses Enter; in the Blocks view it goes into the prompt box, unsent.
  Over a program that is not an agent (and over every program with AI features off) the same button reads **Paste
  into pane** and does the same paste. It is greyed while an agent's question bar shows, while a password is being
  typed, and when the program's terminal does not take a bracketed paste.
- The bar starts with the side shell's folder, the home folder written as `~`, as the pane's folder chip does.
- When the program moves to another folder, the side shell stays where it is and **Sync folder** offers to follow.
- **Log** is off by default, per pane. On, each finished block is appended, masked, to
  `$XDG_STATE_HOME/boltty/side-shell/<pane>.log` (folder mode 0700, file 0600). Typed keys are never logged.
  In a window connected to another host this log is written on this computer, not on the host.
- When the agent or program exits, the drawer stays as its folded strip until **Dismiss**, which ends the side
  shell. Closing
  the pane ends it too. Side commands are not written to saved history, and the side shell is not restored after a
  server restart.

## Cards and desktop notifications

When an agent in another tab, split or hidden pane needs you, is done, or has stopped, a card can show in the window's corner. The focused pane's agent shows its own notice in that pane, and a card goes when its pane becomes the focused one. A card never takes the keyboard from the prompt box.

A needs-you card carries the permission's or the question's own answers. A click answers through the same path as a Blocks card or the question bar. It never types keys. The card stays until the request is over, however it was answered. A pane has at most one needs-you card, its newest.

A done or stopped card leaves after the time you set (8 seconds by default, from 2 to 60). The timer pauses while the pointer is on the card. A stopped card whose agent can start again has **Restart**, which starts it again as it was started.

Every card has **Open** (that pane comes forward) and **Dismiss**. At most three cards show, the newest nearest the corner, then "+N more".

A desktop notification can go out as well, only while the window is not focused. It has no buttons: you answer in the window. Its text is masked, and `&`, `<` and `>` are escaped for the notification server. Each pane sends at most one notification of a kind every 10 seconds. If more than eight notification helpers are already running, further ones are dropped.

Settings > Agents > Notifications sets this, one row per event:

| Row | Key | Default |
| --- | --- | --- |
| Needs you | `notify_needs_you` | card and desktop |
| Done | `notify_done` | card and desktop |
| Stopped | `notify_stopped` | card and desktop |
| Card stays for | `notify_card_seconds` | 8 (2 to 60) |
| Cards in | `notify_corner` | `bottom-right` (or `top-right`) |

Each event is `card-and-desktop`, `card`, `desktop` or `nothing`. With AI features off, none of this is shown.

Needs you is a permission request or a hook question. Done is a protocol turn that ended normally, or an agent or its watched command that exited with status 0. Stopped is any other end: a non-zero exit, a signal, or the stop key. A protocol agent that stopped can be started again. A command that was only typed into a shell cannot.

## Agent access and the stop key

A coding agent only sees and types in the panes you allow. **Agent access** under a pane, or **Ctrl+Shift+A**, grants or revokes that pane. The tools panel has an Agent access section for the same switches. A Classic pane has no agent support: turning **Classic** on turns Agent access off and keeps it off, and Agent mode, **Ctrl+Shift+G** and **Ctrl+Shift+A** are greyed there (`Not in a Classic pane: turn Classic off first.`).

A pane started for an agent gets the access in `agent_pane_access`: `read+run` (the default) or `off`. Changing the setting does not change panes already started.

**Ctrl+Shift+Escape** stops every agent at once, even while Settings, a dialog, search or a prompt is open. The session server takes access from every pane, cancels pending waits, agent turns and model answers, and lets no new agent start until you choose **Resume agents** in the command palette. Running commands are left alone. The status line says `Agent access revoked; pending waits cancelled`. After you resume, the status line says `New agents allowed; grant pane permissions separately`: each pane stays off until you allow it again with its switch or Ctrl+Shift+A.

## From the command line

```sh
boltty-cli agent claude              # split right of the focused pane, in the current folder
boltty-cli agent codex /path/to/project # in a given folder
boltty-cli agent pi --tab            # in a new tab
boltty-cli agent --list              # name, command, found or not installed, in config order
```

The full form is:

```text
boltty-cli agent [--socket PATH] [--config PATH] [--tab] NAME [DIR]
boltty-cli agent [--config PATH] --list
```

`NAME` matches a tool's name (case ignored), its command, or the program that command starts. `--list` prints one line per tool, `name`, then a tab, `command`, then a tab, `found` or `not installed`. It takes no other arguments. `--help` prints the usage and exits 0.

`boltty-cli agent` asks the running window to open the pane. `--socket` selects another socket. With no window on the default socket it starts `boltty` and waits up to 15 seconds. That window starts the session server if none is running. On the default socket, with the user unit `boltty-server.service` enabled and no `--config`, that start is `systemctl --user start boltty-server.service`. Otherwise it is the `boltty-server` beside the window. It needs owner rights, so run it from a terminal outside Boltty's panes. Inside a pane, use Ctrl+Shift+G. If you are not the owner, the message says to run `boltty-cli agent` from outside Boltty's panes, or press Ctrl+Shift+G in the window.

The folder must exist. It is the current folder when you omit `DIR`. If the focused pane is not wide enough for a split, the new pane stays a tab.

This command always types the tool's `command` into a new shell. It does not use `acp_command`, and it does not open Blocks. To start a protocol agent in Blocks, use the window.

It exits 0 when the pane opened. It exits 1 when the tool is not installed (no pane opens), when Boltty cannot be started, or on another error. It exits 2 for bad arguments, an unknown name, a folder that is not a folder, or with AI features off. The message then is `agents are off (AI features are turned off)`.

## After a restart

An agent comes back after a restart only if its tool has a **Resume command** (`resume_command`, for example
`claude --continue`). The command is typed in the pane that ran the agent, also when you had typed the agent's command
into a shell yourself. Without one, the pane comes back as a shell, and Boltty never guesses a resume command. An agent you had quit stays quit. An agent shown in Blocks comes back as a
shell showing the conversation's text, and you start it again yourself. Programs and agents start when you first connect
after the restart, unless **Start programs and agents** is set to As the server starts.
See [restore after a restart](terminal.md#restore-after-a-restart).

`boltty-cli update-server` is refused while an agent runs in Blocks view, because its connection cannot be carried to the
new server. Update between its turns.

## Config

```xml
<boltty version="1">
  <agents>
    <agent><name>Claude Code</name><command>claude</command></agent>
    <agent><name>Codex</name><command>codex</command></agent>
    <agent><name>Pi</name><command>pi</command></agent>
  </agents>
  <agent_pane_access>read+run</agent_pane_access>
</boltty>
```

Those are the defaults. None of the default tools has an `acp_command`.

You can list up to 32 tools. `name` and `command` are required: nonempty text of at most 256 bytes, with no control characters. `command` is typed into the shell as written, so it may carry arguments. An optional `acp_command` (at most 4096 bytes) is the command that starts the tool over the Agent Client Protocol, usually through an adapter you install. Boltty never installs or downloads an adapter. The command is split into words as a shell splits them: on blanks, with single and double quotes and backslash escapes, and nothing expanded. An unclosed quote does not start the tool. An optional `resume_command` (nonempty text of at most 256 bytes, with no control characters) is typed in the pane to resume the tool after a restart. An optional `resume_conversation_command` (the same limits) is typed instead when Boltty knows which conversation the pane had open; it holds `{conversation}` once, as a word of its own. `conversation_file` and `conversation_field` say where the tool names that conversation: a file with `{pid}` in its path (absolute, or from `~/`) and the top-level field of its JSON. A tool whose command is `claude` needs neither, and neither does one that reports its conversation itself (OSC 7577), as Pi does. See [restore after a restart](terminal.md#restore-after-a-restart).

Settings > Agents lists the tools, with Remove on each row and Add agent. A change applies to the open window at once, including the picker. `agent_pane_access` is the **New agent panes** row: Read + run, or Off.

<!-- sources: crates/boltty/src/main_window/agent_picker.rs (picker, Enter, Alt+Enter, acp start), crates/boltty/src/main_window/agent_fallback.rs (strip, question bar), crates/boltty/src/main_window/agent_blocks.rs (Blocks | Terminal), crates/boltty/src/pane/agent.rs (rows, 200 lines, prompt box, Copy all), crates/boltty-cli/src/hook.rs (hook ask), crates/boltty-core/src/question.rs (ask limits), crates/boltty/src/main_window/agent_cards.rs (cards, notify-send), crates/boltty/src/main_window/tools.rs (stop, resume, Agent access), crates/boltty/src/main_window.rs (Ctrl+Shift+Escape first), crates/boltty/src/main_window/command_bar.rs (Agent access switch), crates/boltty/src/main_window/classic_pane.rs (Classic pane refusal), crates/boltty-state/src/config.rs (AgentTool, agents, agent_pane_access, notify_*), crates/boltty/src/settings/pages/agents.rs (notification rows), crates/boltty-state/src/keys.rs (Ctrl+Shift+G, Ctrl+Shift+A, Ctrl+Shift+Escape), crates/boltty-state/src/command_palette.rs (Start an agent, Start an agent in a new worktree, Stop agents), crates/boltty/src/main_window/worktree_tabs.rs (palette opens the dialog), crates/boltty-cli/src/agent_cli.rs, crates/boltty-client/src/agent_launch.rs, crates/boltty-client/src/programs.rs (starts the window), crates/boltty-client/src/session.rs (unit or sibling server), crates/boltty-state/src/config_xml.rs (config.xml), crates/boltty-core/src/platform/linux.rs (notify-send), crates/boltty-core/src/agent_events.rs (needs you, done, stopped) -->
