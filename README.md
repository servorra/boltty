<h1 align="center">
  <picture>
    <source media="(prefers-reduced-motion: reduce) and (prefers-color-scheme: dark)" srcset="docs/media/boltty-logo-3d-still-dark.svg">
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/media/boltty-logo-3d-still-light.svg">
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/boltty-logo-3d-dark.svg">
    <img src="docs/media/boltty-logo-3d-light.svg" width="640" alt="Boltty: a turning 3D amber lightning bolt and a cursor drawn in ASCII characters">
  </picture>
</h1>

<p align="center">
  <b>A calm, fast Linux terminal for working alongside coding agents.</b><br>
  Agents work in the panes you allow. Your secrets stay hidden. Every project stays in view.
</p>

<p align="center">
  <img src="docs/media/badge-release.svg" alt="Release 2.11.0">
  <img src="docs/media/badge-platform.svg" alt="Platform: Linux, Arch (Omarchy) first">
  <img src="docs/media/badge-license.svg" alt="Licence: MIT or Apache-2.0">
</p>

<p align="center">
  <a href="#install"><b>Install</b></a> ·
  <a href="#agents-in-panes">Agents</a> ·
  <a href="#your-secrets-stay-hidden">Secrets</a> ·
  <a href="#every-project-in-view">Projects</a> ·
  <a href="#your-shells-live-on-a-server">Sessions</a> ·
  <a href="#learn-more">Docs</a>
</p>

<p align="center"><sub>From <a href="https://servorra.com">Servorra</a>, the makers of Larra</sub></p>

<p align="center">
  <img src="docs/media/demo.gif" alt="A 20 second recording of Boltty. In the right pane, cat .env prints a token as stars. An agent starts in the left pane, searches, reads and tests, shows its edit as a diff and asks to apply it. A card says an agent in another project wants to push. The edit is accepted and the agent says it is done, while the side tabs show each project's state.">
</p>

## Your shells live on a server

A session server, `boltty-server`, owns every shell and agent, and the window only shows them. Close the window and
they keep running. There is nothing to set up: a window starts the server when none is running. It does the work you
would give `tmux`, on this machine or on one you reach over `ssh`.

- **They outlive the window, updates and reboots.** `boltty-cli update-server` moves the running server to a newly
  installed version and keeps your shells and what runs in them, and so does `boltty-cli server restart`. After a reboot, tabs and splits come back in their
  folders with their last 2,000 lines of output, secrets masked. Running programs end with the machine: only those you
  list, and agents with a resume command, are started again. [More](docs/sessions.md#updates-keep-your-shells).
- **Sessions, as in tmux.** A tab with a name is a session. Start one from any terminal, and come back to it from
  another terminal or an `ssh` login:

  ```sh
  boltty-cli new -s work       # Ctrl+Space, then d, detaches
  boltty-cli attach work
  ```

  `ls`, `send`, `capture` and `wait` script sessions, and copy mode is **Ctrl+Shift+X** in the window and the prefix
  then `[` in an attached terminal. [For people who know tmux](docs/sessions.md#sessions-as-in-tmux).
- **A server on another machine.** A VPS or a build machine needs only `boltty-server` and `boltty-cli`, which the
  release ships as static programs for any x86_64 Linux. They go in `~/.local/bin`, so you need no root there. Then
  choose **Connect to host…** in the window, or run:

  ```sh
  boltty-cli connect HOST work
  ```

  It goes over your own `ssh`, with your keys and config, and attaches the session in this terminal when there is no
  display. If a window's link drops, its panes stay on screen and it reconnects by itself.
  [Step by step](docs/sessions.md#a-server-on-another-machine).

- **More than one server.** Run named instances beside `main`, each with its own socket, sessions and settings, for
  example one for agents and scripts: `boltty-cli instance new agents`. A server is Full or Light; a Light one keeps
  sessions, `run`, logs and updates and has no AI help and no agent API. Settings > Servers manages them, and a
  program in one server's panes is never the owner of another. [More](docs/sessions.md#more-than-one-server).
- **Logs, and commands that wait for their result.** A server can log every command and its output, masked, per
  session. `boltty-cli run SESSION -- COMMAND` runs a command in a session of its own and returns its output and exit
  status, as a script would get them. [More](docs/sessions.md#logs).

All of it is in [Sessions and remote machines](docs/sessions.md), also on
[boltty.org](https://boltty.org/docs/sessions/).

<p align="center">
  <img src="docs/media/settings-servers.png" width="70%" alt="Settings, Servers page: two running servers, main (Full) and agents (Light), each with its state, version, pid and panes, and Open window, Stop and Restart buttons, and Add a server below">
</p>

## Install

Boltty runs on Linux and is packaged for Arch (Omarchy) first:

```sh
git clone https://github.com/servorra/boltty
cd boltty/packaging/arch-git
makepkg -si
```

Then open **Boltty** from your app menu, or run `boltty`. To build it yourself with Rust and Cargo, from the top
of the clone:

```sh
scripts/build-programs.sh --release
./target/release/boltty
```

The window needs a graphical display. `boltty-cli edit FILE[:LINE[:COL]]` also works in a plain terminal. A machine
without a desktop needs only `boltty-server` and `boltty-cli`, which
[also build as static programs](docs/install.md#a-server-on-another-machine).

## Agents in panes

Start one with **Ctrl+Shift+G**, or switch the input under a pane to **Agent**, type the task and press Enter
(Alt+Enter starts it in a split). An agent that speaks the Agent Client Protocol, directly or through an adapter you
install, is drawn as **Blocks**: your prompt, each tool it ran, every edit as a diff, and its questions as buttons.
Any other agent keeps its own screen under a strip that names it. [More](docs/agent-pane.md).

A program that asks for Kitty's keyboard protocol or xterm's modifyOtherKeys gets Shift+Enter, Ctrl+Enter and
Alt+Enter as keys of their own, so a coding agent can take Shift+Enter for a new line without tmux.
[More](docs/terminal.md#extended-keys).

A coding agent only sees and types in the panes you open to it. Flip **Agent access** under a pane, or press
**Ctrl+Shift+A**; an agent you start from Boltty gets its own pane and no other. **Ctrl+Shift+Escape** takes access
away from every agent at once, even in the middle of a wait. The tools panel shows what agents ran and which panes
they can reach. Agents connect through a local socket API or `boltty-cli mcp`, described in
[the agent API](docs/agent-api.md).

When an agent in another tab needs you, is done or has stopped, a card shows in the window's corner with its answers
on it, and a desktop notification goes out while the window is not focused.

While an agent, or any program, runs in a pane, **Ctrl+Shift+S** opens a shell of the pane's own at its foot, for the
commands you would rather not hand to the agent, `sudo` among them. A password is never shown, logged or sent, and the
agent sees nothing of it unless you paste a result to it. [More](docs/agent-pane.md#commands-behind-an-agent-the-side-shell).

<p align="center">
  <img src="docs/media/side-shell.png" width="80%" alt="A coding agent at work in Blocks view; under it the side shell's drawer holds three commands: cd /etc/systemd/system, sudo systemctl restart nginx with its password prompt, and sudo journalctl output, each with Send to agent">
</p>

## Your secrets stay hidden

Common API keys, tokens and private keys are masked in what agents read, in what is sent to a model, and in copy,
search and the clipboard. In the recording above, `cat .env` printed a token and Boltty shows it as stars. Masking
recognises known formats; [its exact coverage and limits](docs/secrets.md) are documented.

## Every project in view

Side tabs group your terminals by the **Git repository** they are in and draw each project as a tree: the project,
its tabs, and the panes of a split. Each row shows its program, its branch, the lines added and removed since the last
commit, and whether it is working, needs you, finished or failed. A folded project still shows the tabs that need you.
Draw the lines as a Git graph, quiet, trace or cards, or turn them off. **Ctrl+Alt+P** switches project,
**Ctrl+Shift+R** renames a tab, and you can drag a tab within its project, or a whole project, to a new place.
[More](docs/projects.md).

<p align="center">
  <img src="docs/media/hero-dark.png" alt="Boltty with side tabs drawing three projects as trees. In the middle a coding agent shows its edit as a diff and asks to apply it, with Accept, Always accept edits and Reject. On the right: git status, cat .env with the token shown as stars, and cargo test passing. A card in the corner says an agent in another project needs you.">
</p>

Each window shows its own tabs. **Ctrl+Shift+N** opens another, a tab moves to another window from its menu or, on
Wayland, by dragging it there, and a closed window keeps its tabs until you reopen it.
[More](docs/terminal.md#windows).

<p align="center">
  <img src="docs/media/drag-windows.gif" width="90%" alt="Two Boltty windows of one server side by side; a tab is dragged from the left window's side tabs into the right window, where a line shows where it lands, and it moves there">
</p>

## Changes and an editor beside your agents

The tools panel's **Changes** tab lists what differs from the last commit. Open a file there and **F7** steps through
the changed places; Revert puts one back in the buffer, and nothing is written until you save. Boltty reads the
repository itself and never runs `git` or a program the repository has set up. [More](docs/terminal.md#changes).

**Ctrl+click** a `path:line` in any output, or press **Ctrl+Shift+O**, and the file opens next to your terminal.
Tree-sitter colours 26 languages, folds code, shows the symbols around the caret in a breadcrumb and lists them in
**Go to symbol** (Ctrl+Shift+.). The language servers you install work with it. When an agent proposes edits, F7
steps through them, Enter accepts one and Esc rejects it. **Ctrl+Shift+W** puts the editor out of the way with its
unsaved edits kept. [More](docs/editor.md).

## Commands as blocks, long prompts in a box

With bash, zsh or fish 4 each command is a block: its folder and start time, its duration, and its exit status when it
failed. Hover a block to copy its output or command, run it again, or hand it to an agent. **Ctrl+R** searches your
history. **Ctrl+Shift+Enter** opens the **compose box**, a spell-checked editor for long prompts at the bottom of the
pane. [More](docs/terminal.md#compose-box).

<p align="center">
  <img src="docs/media/hero-light.png" width="49%" alt="A light theme: a follow-up being written in the compose box under a finished agent, and the Changes tool listing the two changed files">
  <img src="docs/media/palette.png" width="49%" alt="The command palette: typing split offers Split right, Split down, and running split in the focused pane">
</p>

## A light server

The server is far lighter on busy panes since 2.2: it reads each pane's output once and sends screens to the window as
compact rows. Under the same heavy redraw load it went from about 180% of a core to between 28% and 42%. How sessions
behave is set on **Settings > Sessions**. [More](docs/sessions.md).

<p align="center">
  <img src="docs/media/settings-sessions.png" width="80%" alt="Settings, Sessions page: what a session name may be, what session lists show, which client sets a pane's size, the most terminals, what a detached window does, and what commands typed in a pane may do">
</p>

## Your own models, when you want them

**Ask** (Ctrl+Shift+K) turns a sentence into a command and puts it in your input; nothing runs until you press Enter.
The **help panel** (Ctrl+Shift+H) explains why a command failed and offers a fix to put in the input or copy. It
never runs anything, and it can open in a window of its own. Both use a model you set up in **Settings > Accounts & models**: one on your own machine
through LM Studio, Ollama or another OpenAI-compatible server, or a cloud provider. Sign in to your Anthropic, xAI or
ChatGPT account, use an API key, or both; models are named by how they are reached (`signin/xai/<model>`,
`key/anthropic/<model>`, `local/<model>`), and keys and sign-ins stay in your system keyring. Secrets are masked
before anything is sent.

Boltty treats the providers the way they want to be treated: the conversation is only ever added to, so the prompt
cache keeps working; each model's context window is read from the provider or set by you; and a long conversation
is compacted into a summary instead of trimmed, by itself or when you press Compact now. Conversations survive a
restart of the server and a reboot. Boltty's own short system prompt is yours to change, globally, per provider,
per model, and for Ask and the panel apart. Your coding agents keep their own models, prompts and sign-ins: Boltty
never touches them. One switch in Settings turns AI features off: then Boltty is a plain terminal, agents are
refused and every agent control is gone. [More](docs/ai-features.md).

<p align="center">
  <img src="docs/media/settings-accounts.png" width="80%" alt="Settings, Accounts & models page with the Anthropic card open: Sign in with Claude, a field for an API key with Show and Save key, and the system prompt for Anthropic models">
</p>

## 18 themes, and your own

Stone, Paper, Graphite, Neutral and Zinc in dark and light, **Ink** (near-black, for late nights), the four official
Catppuccin flavours, and three for fun: **AI Bedazzled**, **Unicorn Tears** and **Unicorn Vomit**. Pick one for dark
and one for light, and Boltty follows your system; on Omarchy it can follow Omarchy's theme. Save, import and export
your own themes as JSON, and give the terminal its own colour scheme from 40 built in.

<p align="center">
  <img src="docs/media/themes.png" alt="Eight themes side by side: Stone, Stone light, Paper light, Graphite, Catppuccin Mocha, Catppuccin Latte, AI Bedazzled and Unicorn Vomit">
</p>

## Everything else

- **Windows with their own tabs.** Each window shows its own tabs. `Ctrl+Shift+N` opens another; a tab moves to
  another window from its menu or, on Wayland, by dragging it there; a closed window keeps its tabs until you reopen
  it. [More](docs/terminal.md#windows).
- **Commands behind your agent.** While an agent, or any program, runs in a pane, `Ctrl+Shift+S` opens a shell of the
  pane's own at its foot, for what you would rather not ask the agent, `sudo` among them. The agent sees none of it
  unless you paste a result to it. [More](docs/agent-pane.md#commands-behind-an-agent-the-side-shell).
- **Classic panes.** A pane's Classic switch drops the editing line and agent support, so keys go straight to the
  shell, as in any terminal. [More](docs/terminal.md#classic-panes).
- **Smooth and calm.** Switches slide, menus and dialogs fade, and the wheel glides; the terminal still comes to rest
  on a whole line. Animations and Smooth scrolling are settings, and a window with nothing moving draws nothing.
- **Tabs and splits.** Ctrl+Shift+T opens a tab; Ctrl+Shift+D and Ctrl+Shift+E split right and down;
  Ctrl+Alt+arrows move between splits.
- **A git worktree per tab,** with the command it runs shown before it runs.
- **Copy mode.** Ctrl+Shift+X (in `boltty-cli attach`, the prefix, then `[`) moves through a pane's history with vi
  or emacs keys, to search, select and copy. [More](docs/terminal.md#copy-mode).
- **No surprises on close.** Closing a pane that would end a running command or agent asks first.
- **A command palette** (Ctrl+Shift+P) and **find** (Ctrl+Shift+F) through everything still on screen and in
  scrollback.
- **Images.** Programs can draw pictures with the Kitty graphics protocol or iTerm2's inline images.
- **Saved history.** Every command, who ran it and its masked output are kept in one SQLite file you can search,
  export and edit: `boltty-cli history`. [More](docs/history.md).

## Learn more

[Getting started](docs/getting-started.md) ·
[Install](docs/install.md) ·
[The terminal](docs/terminal.md) ·
[Sessions and remote machines](docs/sessions.md) ·
[The editor](docs/editor.md) ·
[Command line](docs/cli.md) ·
[Keyboard shortcuts](docs/shortcuts.md) ·
[Settings](docs/settings.md) ·
[Configuration](docs/config.md) ·
[Themes](docs/themes.md) ·
[Agent API](docs/agent-api.md) ·
[Troubleshooting](docs/troubleshooting.md) ·
[Changelog](CHANGELOG.md) ·
[Contributing](CONTRIBUTING.md)

The same documentation, with search, is at [boltty.org](https://boltty.org).

## Licence

Boltty is licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Copyright (C) 2026 Servorra LLC. Created by Marc Mironescu (@rustytensor).
Boltty and its logo are trademarks of Servorra LLC.
Dependencies keep their own licences, including MPL-2.0 for spellbook.
The Boltty icon (`assets/icons`, `assets/brand`) is under the same licence.
The bundled fonts (Geist, Geist Mono, JetBrains Mono, Inter, and six coding fonts: Fira Code, Cascadia Code,
Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka) are under the SIL Open Font License 1.1, DejaVu Sans Mono
(the test font in `assets/fonts`) under the Bitstream Vera licence, and the bundled Nerd Fonts symbols keep their own
licences.
See [NOTICE](NOTICE) for attributions.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as
defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
[CONTRIBUTING.md](CONTRIBUTING.md) has the rules for pull requests, including those for AI tools.
