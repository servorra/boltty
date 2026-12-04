<h1 align="center">
  <img src="assets/icons/hicolor/scalable/apps/boltty.svg" height="48" alt="Boltty">
</h1>

<p align="center">
  <b>A calm, fast Linux terminal for working alongside coding agents.</b><br>
  Agents work in the panes you allow. Your secrets stay hidden. Every project stays in view.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Linux-93b89a?style=flat-square" alt="Linux">
  <img src="https://img.shields.io/badge/GPU-wgpu-a0978d?style=flat-square" alt="GPU rendered with wgpu">
  <img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-a0978d?style=flat-square" alt="MIT or Apache-2.0">
</p>

<p align="center">
  <img src="docs/media/hero-dark.png" alt="Boltty with side tabs drawing three projects as trees, each tab with its branch and changed lines. In the middle a coding agent shows its edit as a diff and asks to apply it, with Accept, Always accept edits and Reject. On the right: git status, cat .env with the API key shown as stars, and cargo test passing. A card in the corner says another agent needs you.">
</p>

---

## Agents in panes

Start one with **Ctrl+Shift+G**, or switch the input under a pane to **Agent**, type the task and press Enter
(Alt+Enter starts it in a split). An agent that speaks the Agent Client Protocol, directly or through an adapter you
install, is drawn as **Blocks**: your prompt, each tool it ran, every edit as a diff, and its questions as buttons.
Any other agent keeps its own screen under a strip that names it. [More](docs/agent-pane.md).

When an agent in another tab needs you, is done or has stopped, a card shows in the window's corner with its answers
on it, and a desktop notification goes out while the window is not focused.

## Agents ask first

A coding agent only sees and types in the panes you open to it. Flip **Agent access** under a pane, or press
**Ctrl+Shift+A**; an agent you start from Boltty gets its own pane and no other.
**Ctrl+Shift+Escape** takes access away from every agent at once, even in the middle of a wait.
**Resume agents** in the command palette lets them back in, pane by pane.
The tools panel shows what agents ran and which panes they can reach.

Agents connect through a local socket API or `boltty mcp`. The full reference is in [the agent API](docs/agent-api.md).

## Your secrets stay hidden

Look at the right pane above: `cat .env` printed an API key, and Boltty shows it as stars.
Common API keys, tokens and private keys are masked in what agents read, and in copy, search and the clipboard.
Masking recognises known formats; [its exact coverage and limits](docs/agent-api.md#masking-and-its-limits) are documented.

## Every project in view

Side tabs group your terminals by the **Git repository** they are in and draw each project as a tree: the project,
its tabs, and the panes of a split. Each row shows its program, its branch, the lines added and removed since the last
commit, and whether it is working, needs you, finished or failed. A folded project still shows the tabs that need you.
Draw the lines as a Git graph, quiet, trace or cards, or turn them off.

Tabs start along the top; Ctrl+Shift+P, "Switch to side tabs", moves them down the side.
**Ctrl+Alt+P** switches project, and **Ctrl+Shift+R** renames a tab.

## Changes and an editor beside your agents

The tools panel's **Changes** tab lists what differs from the last commit. Open a file there and **F7** steps through
the changed places; Revert puts one back in the buffer, and nothing is written until you save. Boltty reads the
repository itself and never runs `git` or a program the repository has set up. [More](docs/terminal.md#changes).

Click a `path:line` in any output, or press **Ctrl+Shift+O**, and the file opens next to your terminal. Tree-sitter
colours the code and the language servers you install work with it. When an agent proposes edits, F7 steps through
them, Enter accepts one and Esc rejects it.

## Commands as blocks, long prompts in a box

With bash, zsh or fish each command is a block: its folder and start time, its duration, and its exit status when it
failed. Hover a block to copy its output or command, run it again, or hand it to an agent. The input under the pane
colours what you type, completes with Tab, and **Ctrl+R** searches your history.

**Ctrl+Shift+Enter** opens the **compose box**, a spell-checked editor for long prompts at the bottom of the pane.
Over an agent's own screen Ctrl+Enter pastes and you press Enter there. The text is held while a program asks for a
password or Boltty shows the agent's question. [More](docs/terminal.md#compose-box).

<p align="center">
  <img src="docs/media/hero-light.png" width="49%" alt="In Catppuccin Latte: a follow-up being written in the compose box under a finished agent, and the Changes tool listing the two changed files">
  <img src="docs/media/palette.png" width="49%" alt="The command palette: typing split offers Split right, Split down, and running split in the focused pane">
</p>

## Your own models, when you want them

**Ask** (Ctrl+Shift+K) turns a sentence into a command and puts it in your input; nothing runs until you press Enter.
The **help panel** (Ctrl+Shift+H) explains why a command failed and offers a fix to put in the input or copy. It
never runs anything. Both use a model you set up: one on your own machine through LM Studio, Ollama or another
OpenAI-compatible server, or a cloud provider with its key in your system keyring. Secrets are masked before
anything is sent.

AI features are on by default and nothing goes to a model until you add one. One switch in Settings turns them off:
then Boltty is a plain terminal, agents are refused and every agent control is gone. [More](docs/ai-features.md).

## 18 themes, and your own

Stone, Paper, Graphite, Neutral and Zinc in dark and light, **Ink** (near-black, for late nights), the four official
Catppuccin flavours, and three for fun: **AI Bedazzled**, **Unicorn Tears** and **Unicorn Vomit**.
Pick one for dark and one for light, and Boltty follows your system; on Omarchy it can follow Omarchy's theme.
Save, import and export your own themes as JSON, and give the terminal its own colour scheme.

<p align="center">
  <img src="docs/media/themes.png" alt="Eight of the themes side by side: Stone, Stone light, Paper light, Graphite, Catppuccin Mocha, Catppuccin Latte, AI Bedazzled and Unicorn Vomit">
</p>

<p align="center">
  <img src="docs/media/settings.png" width="80%" alt="Settings, Appearance page: Follow the system on, and the dark and light themes as preview cards, Graphite chosen in both">
</p>

## Everything else

- **Tabs and splits.** Ctrl+Shift+T opens a tab; Ctrl+Shift+D and Ctrl+Shift+E split right and down;
  Ctrl+Alt+arrows move between splits.
- **Sessions that survive.** A background server keeps your shells running when you close the window; open it again
  and carry on. Closing a pane that would end a running command or agent asks first.
- **A command palette.** Ctrl+Shift+P runs any action.
- **Find** with Ctrl+Shift+F searches everything still on screen and in scrollback, including wrapped lines.
- **Images.** Programs can draw pictures in a pane with the Kitty graphics protocol or iTerm2's inline images.
- **Saved history.** Every command, who ran it and its masked output are kept in one SQLite file you can search,
  export and edit: `boltty history`. [More](docs/history.md).

## Install

Boltty runs on Linux, and Arch (Omarchy) is packaged first. From a checkout:

```sh
cd packaging/arch-git && makepkg -si
```

Or build it with Rust and Cargo:

```sh
cargo build --release -p boltty --bin boltty -p boltty-gpui --bin boltty-gpui
./target/release/boltty-gpui
```

The window needs a graphical display. `boltty edit FILE[:LINE[:COL]]` also works in a plain terminal.

## Learn more

[Getting started](docs/getting-started.md) ·
[Keyboard shortcuts](docs/shortcuts.md) ·
[Settings](docs/settings.md) ·
[Configuration](docs/config.md) ·
[Themes](docs/themes.md) ·
[Agent API](docs/agent-api.md)

Boltty is built on gpui-ce, with forks of Alacritty's terminal engine and parser.

## Licence

Boltty is licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Copyright (C) 2026 Servorra LLC. Created by Marc Mironescu (@rustytensor).
Dependencies keep their own licences, including MPL-2.0 for spellbook.
The Boltty icon (`assets/icons`, `assets/brand`) is under the same licence.
The bundled fonts (Geist, Geist Mono, JetBrains Mono, Inter, and six coding fonts: Fira Code, Cascadia Code,
Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka) are under the SIL Open Font License 1.1, DejaVu Sans Mono
(used by the classic window) under the Bitstream Vera licence, and the bundled Nerd Fonts symbols keep their own
licences.
See [NOTICE](NOTICE) for attributions.
