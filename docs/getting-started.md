# Getting started

Open **Boltty** from your app menu, or run `boltty`. The window needs a graphical display. Commands such as `edit`, `history` and `server` are `boltty-cli`, not flags of the window. `boltty --help` says so.

## First start

Two things can happen the first time the window runs. Neither blocks the terminal.

**AI features.** While the settings file sets neither `post_ai` nor `ai_features_asked`, a card sits over the dimmed window:

> AI features are on: Ask, the help panel and coding agents in panes. Nothing is sent to a model until you add one.

**Keep them on** is the main button. Enter, or Escape, does the same: AI features stay on, and the card does not come back. **Turn off** writes that choice and the card does not come back. A card you leave unanswered writes nothing, AI features stay on, and the next start shows the card again. The card holds the keyboard. Tab moves between the two buttons. Nothing else you type reaches a pane until you answer.

The card does not show if you started with `--post-ai`, or if the settings file does not parse (an answer would overwrite it). You can change this later: Settings > General > **AI features**. See [AI features](ai-features.md).

**The logo.** The first time Boltty runs, the first new tab draws Boltty's logo once, above the first prompt, for 2.6 seconds, then starts the shell. The session server runs `boltty-cli +logo` for that, so `boltty-cli` has to sit next to `boltty-server`. It does this only when that tab is new (a session that already has tabs does not), when Settings > General > **Logo at first start** is on, and when the server accepts it. A marker in the state folder records that it has been shown, so later starts skip it.

`boltty-cli +logo` draws it again in any terminal. It does not open a window. With `NO_COLOR` set, or when the output is not a terminal, it prints the plain characters and does not animate. A key, Ctrl+C or a size change ends the animation at once. The key is not lost. With **Animations** off, the still picture shows at once.

## The window

Where the desktop draws no window frame, as GNOME on Wayland, Boltty draws its own: minimize, maximize and close at the right of the title bar. Drag an empty part of the bar to move the window, double-click it to maximize or restore, right-click it for the desktop's window menu, and drag the window's edges and corners to resize it. Settings > General > **Window buttons** can follow the buttons the desktop is set to show instead.

Tabs sit in the title bar by default. Each new window opens with one pane, unless a saved layout is restored (Settings > General > **Restore layout**, on by default). A new window can be set to open with two panes, one above the other.

The Boltty icon at the left of the title bar opens a menu with Settings, **Accounts & models…** (while AI features are on), About Boltty, **Restart session server**, **Update the session server**, **Stop session server** and **Connect to host…**. In a window for another machine it holds Connect to host…, **Disconnect from HOST**, **Stop server on HOST…**, New window (on this computer), Settings and (while AI features are on) **Accounts & models…**. The search field opens the command palette (`Ctrl+Shift+P`). The Settings button beside it opens Settings, and so does `Ctrl+,`.

The tools panel is on by default. With tabs at the top it sits on the left. `Ctrl+Shift+B` hides it or shows it. Settings > General chooses top or side tabs, which edge each panel uses, and grouping by project (on by default). Settings > Appearance > **Tools panel** turns the panel off.

The status line at the bottom shows the session, the server and masking. With AI features on it also has one agent item: how many agents in panes need you and how many work (the counts that are not zero), then how many agent programs have access to the window's socket, for example `Agents: 1 working · 0 with access`. Settings > Appearance > **Status line** hides it.

On Omarchy, if the settings file has not chosen a theme and Omarchy's current theme file is present, the window follows that theme. Otherwise it follows the system's light or dark setting, with Graphite as the window's theme where the file names none. See [Themes](themes.md).

## Tabs and splits

`Ctrl+Shift+T` opens a tab. `Ctrl+Shift+D` splits the focused pane to the right. `Ctrl+Shift+E` splits it below. `Ctrl+Alt+Left`, `Ctrl+Alt+Right`, `Ctrl+Alt+Up` and `Ctrl+Alt+Down` move focus between splits. Click a pane to focus it.

A new terminal uses the focused terminal's folder. When that folder is unknown, it uses the session server's home directory. The shell is `$SHELL` when that is an absolute path to a file, otherwise `/bin/sh`.

`Ctrl+Shift+W` closes the focused pane. The keyboard goes to the pane next to it, the one it was split from. If that would end a running command, a job, an agent, a compose draft or text typed into an agent's prompt, Boltty asks first. Enter and Escape keep it. A second, separate press of `Ctrl+Shift+W` closes. The last pane closes the window with it, and nothing is left running. Closing the window itself leaves every program running in the session server. Drafts in the window are the exception: those are not saved.

## The input under a pane

By default each pane has an editor under it (Settings > Appearance > **Command input**, Editor). What you type waits there. At a shell prompt, Enter runs it.

Each terminal pane also has a **Classic** switch beside **Agent access** (also **Classic mode** in the pane's menu and **Pane Classic mode** in the palette). Turning it on drops the editing line for that pane and sends keys straight to the shell, which shows its own prompt, live and without restarting the shell; a slim row with the folder, the branch and the two switches stays under the pane. A Classic pane has no agent support: Agent access stays off, and Ask, Agent mode and starting an agent are greyed there. Setting Settings > Appearance > **Command input** to Classic starts new panes in Classic mode with that slim row.

While AI features are on, the switch under the input is **Shell**, **Agent** and **Ask**. Shell runs a command. Agent takes a task: Enter starts it in this pane, Alt+Enter in a split. Ask turns a sentence into a command and puts it in the input. Nothing runs until you press Enter in the input. With AI features off, Agent and Ask are not offered.

Bash, zsh and fish are started with Boltty's shell integration, so commands become blocks and this input can see the prompt. Other shells need to emit OSC 133 markers themselves. See [Shell integration](troubleshooting.md#shell-integration).

## Settings and the config file

Open Settings with `Ctrl+,`, the title bar's Settings button, the Boltty menu, or **Settings** in the command palette. `Ctrl+,` and Escape close it. The footer says changes apply and save as you go. **Open settings file** opens the file in an editor pane.

The file is `$XDG_CONFIG_HOME/boltty/config.xml`, or `~/.config/boltty/config.xml` when `XDG_CONFIG_HOME` is unset or empty. A missing file means the defaults. You do not have to edit it by hand. `boltty --config PATH` selects another file.

An unknown key is ignored and named on the status line. A value Boltty cannot read does not stop the window: it uses the defaults (or the last good settings, once it has them) and the status line and Settings show the problem. See [Configuration](config.md) and [Troubleshooting](troubleshooting.md#the-config-file).

## The session server

`boltty-server` owns the shells. Closing the window leaves it, and those shells, running. Open Boltty again and you are back in the same session. Closing the last pane ends the server about 200 ms later. Shells do not survive a reboot, or a server that has exited.

If nothing is listening, the window starts the `boltty-server` beside it, unless `boltty-server.service` is enabled, the socket is the default one, and you did not pass `--config` or `--post-ai`. Then it runs `systemctl --user start boltty-server.service` and waits for the socket. The unit is installed and left off. Turn it on only if you want the server at login: `systemctl --user enable --now boltty-server`. See [Install](install.md#the-session-server-unit).

The server listens on `$XDG_RUNTIME_DIR/boltty/server.sock`. If `XDG_RUNTIME_DIR` is unset, that is `/run/user/<uid>/boltty/server.sock`.

After an upgrade, a server that is still running is the old program until you update or restart it. The status line says so. `boltty-cli update-server`, or **Update the session server** in the palette, moves it to the new build and keeps its shells. `boltty-cli server restart` or **Restart session server** does the same and keeps the shells too; `boltty-cli server reset` or **Reset session server…** starts a new one and ends them. See [Install](install.md#upgrade).

A session can be shown in any terminal with `boltty-cli attach NAME`, and a server on another machine in a window with
`boltty-cli connect HOST` (see [Sessions and remote machines](sessions.md)).

`boltty-cli server status` prints the running server's version, pid and pane count, or `No session server is running.` When that server is the unit's main process, it adds `Run by boltty-server.service.`

## Agents and safety

Agents are denied by default. `Ctrl+Shift+A` grants or revokes agent access to the focused terminal. `Ctrl+Shift+Escape`
revokes every agent and cancels pending agent waits, even in a prompt. It does not kill running commands. **Resume
agents** in the command palette lets agents start again, and you grant each pane again with its switch or
`Ctrl+Shift+A`. What an agent reads is masked, and so are your terminal view, block copies, scrollback search and OSC 52
text. See [Start an agent in a pane](agent-pane.md#agent-access-and-the-stop-key) and [Secrets](secrets.md), and read the
limits before you allow access to a sensitive session. `boltty-cli mcp` is an agent-only MCP server, and the
[socket API](agent-api.md) serves direct clients.

## Blocks, images and links

Boltty starts bash and zsh with its own OSC 133 prompt marks (after your own `~/.bashrc` or `~/.zshrc`), so commands
become blocks and the [command input](terminal.md#command-input) works with no setup. Hover a block, or press
`Ctrl+Shift+F6`, to show its actions: Copy, Rerun and Ask agent on a card, and more on a quiet block (see
[Command blocks](terminal.md#command-blocks)). Copy gives the masked text.

Programs can draw images in a pane with the Kitty graphics protocol or iTerm2's inline images (see
[Images](terminal.md#images)). `Ctrl+Shift+F` searches the scrollback, soft wraps included, and Enter and Shift+Enter
step through the matches. `Ctrl+click` opens a link or a `path:line`. OSC 52 clipboard writes are on by default and reads
need an opt-in (`osc52_write`, `osc52_read`).

## Edit and review

`Ctrl+click` a `path:line[:col]` in terminal output, choose Open file, or press `Ctrl+Shift+O`. A relative path is
resolved against that pane's folder, and an unknown folder is an error, not a guess. Editor panes have selection, find,
undo and redo, and `Ctrl+S` saves; a change on disk is noticed before an overwrite. See [the editor](editor.md).

Where there is no display, `boltty-cli edit src/main.rs:20:3` opens the same editing core in the terminal, and
`boltty-cli edit src/main.rs --review proposal.json` reviews an agent's proposal there. Its review file is
`{"hunks":[{"start":0,"end":3,"replacement":"new"}]}`: UTF-8 byte ranges in the file you opened. That differs from the
window's import format, which takes `base` and `edits` with `start`, `end` and `text`.

## Compose prompts

`Ctrl+Shift+Enter`, or **Compose** in the command palette, opens a box for long text at the bottom of the pane.
`Ctrl+Enter` does what its button says for the program the box is over. See [the compose box](terminal.md#compose-box).

## Sessions, restoration and notifications

Closing the window leaves the session server and its shells running, and the next window attaches to them. A session
can also be shown in any terminal with `boltty-cli attach NAME`, and a server on another machine in a window with
`boltty-cli connect HOST` (see [Sessions](terminal.md#sessions) and
[A window for another machine](terminal.md#a-window-for-another-machine)). Running programs do not survive a reboot or
a stopped server, but with **Restore layout** on (the default) the server brings back every tab and split in its folder
with the last 2,000 lines of output, masked, and starts only the programs you listed and the agents that have a resume
command. See [restore after a restart](terminal.md#restore-after-a-restart).

A command that runs longer than `notify_after_seconds` (10 by default, 0 turns it off) gives a desktop notice when its
terminal was not focused at the end. Reattaching does not replay old notices, and a notice holds the exit status, never
the command or its output.

## Next

[Install](install.md) · [Sessions and remote machines](sessions.md) · [Keyboard shortcuts](shortcuts.md) · [Settings](settings.md) · [Configuration](config.md) · [The command line](cli.md) · [Troubleshooting](troubleshooting.md) · [AI features](ai-features.md) · [Themes](themes.md)

<!-- sources: crates/boltty/src/main.rs, crates/boltty/src/window_frame.rs, crates/boltty/src/main_window/first_start.rs, crates/boltty-cli/src/logo.rs, crates/boltty-cli/src/main.rs, crates/boltty-server/src/lib.rs, crates/boltty-core/src/shell.rs, crates/boltty-core/src/engine.rs, crates/boltty/src/settings/pages/general.rs, crates/boltty/src/settings/pages/appearance.rs, crates/boltty-state/src/config.rs, crates/boltty-state/src/omarchy.rs, crates/boltty/src/omarchy_follow.rs, crates/boltty-state/src/themes.rs, crates/boltty-state/src/keys.rs, crates/boltty/src/main_window/app_menu.rs, crates/boltty/src/main_window/settings_window.rs, crates/boltty/src/main_window/command_bar.rs, crates/boltty/src/main_window/classic_pane.rs, crates/boltty/src/main_window/agent_picker.rs, crates/boltty/src/main_window/ask.rs, crates/boltty-client/src/window_tools.rs, crates/boltty/src/main_window/close_question.rs, crates/boltty-state/src/platform.rs, crates/boltty-core/src/platform/linux.rs, crates/boltty-client/src/session.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-client/src/lifecycle.rs, packaging/linux/boltty-server.service, crates/boltty/src/tokens.rs -->
