<p align="center">
  <img src="docs/media/robot.webp" width="420" alt="Boltty the robot rolls in, looks around and waves">
</p>

<h1 align="center">
  <img src="assets/icons/hicolor/scalable/apps/boltty.svg" height="48" alt="Boltty">
</h1>

<p align="center">
  <b>A calm, fast Linux terminal for working alongside coding agents.</b><br>
  Agents work in the panes you allow. Your secrets stay hidden. Every command becomes a card.
</p>

<p align="center">
  <img src="https://img.shields.io/badge/platform-Linux-93b89a?style=flat-square" alt="Linux">
  <img src="https://img.shields.io/badge/GPU-wgpu-a0978d?style=flat-square" alt="GPU rendered with wgpu">
  <img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-a0978d?style=flat-square" alt="MIT or Apache-2.0">
</p>

<p align="center">
  <img src="docs/media/hero-dark.png" alt="Boltty with two panes: on the left you run git and cat .env with the API key shown as stars; on the right an agent named rusty runs cargo test, applies a fix, and the tests pass. Command cards show timings and exit codes; the right column shows agent activity, recent commands and agent access switches.">
</p>

---

## Agents ask first

A coding agent only sees and types in the panes you open to it. Flip the switch next to a pane, or press **Ctrl+Shift+A**.
**Ctrl+Shift+Escape** takes access away from every agent at once, even in the middle of a wait.
**Resume agents** in the command palette lets them back in, pane by pane.
The right column shows which agent is connected, what it ran, and which panes it can reach.

Agents connect through a local socket API or `boltty mcp`. The full reference is in [the agent API](docs/agent-api.md).

## Your secrets stay hidden

Look at the left pane above: `cat .env` printed an API key, and Boltty shows it as stars.
Common API keys, tokens and private keys are masked in what agents read, and in copy, search and the clipboard.
Masking recognises known formats; [its exact coverage and limits](docs/agent-api.md#masking-and-its-limits) are documented.

## Every command is a card

Each command you or an agent runs gets a header with its run time and exit code: a green ✓ 0 or a red ✕ 101.
Hover a card to **Copy** it, **Rerun** it, or hand it to an agent.

## Calm by design

Warm greys, the Geist fonts, no text under 12 px, and no glow outside the joke themes. Nothing moves once the window is idle.
An idle Boltty window draws **0 frames**, and a key press is drawn and presented in about **2 ms** on a desktop GPU ([measured](docs/design-m11-idle.md#re-measured-2026-11-09)).

<p align="center">
  <img src="docs/media/hero-light.png" width="49%" alt="The same scene in Catppuccin Latte, a light theme">
  <img src="docs/media/palette.png" width="49%" alt="The command palette: typing split offers Split right, Split down, and running split in the focused pane">
</p>

## 14 themes, and your own

Stone, Paper and Graphite in dark and light, **Ink** (near-black, for late nights), the four official Catppuccin flavours, and three for fun: **AI Bedazzled**, **Unicorn Tears** and **Unicorn Vomit**.
Pick one for dark and one for light, and Boltty follows your system. Save, import and export your own themes as JSON.

<p align="center">
  <img src="docs/media/themes.png" alt="Eight of the themes side by side: Stone, Stone light, Paper light, Graphite, Catppuccin Mocha, Catppuccin Latte, AI Bedazzled and Unicorn Vomit">
</p>

<p align="center">
  <img src="docs/media/settings.png" width="80%" alt="Settings, Appearance page: mode Light, Dark or System, theme previews, and per-theme colours">
</p>

## Everything else

- **Tabs and splits.** Ctrl+Shift+T opens a tab; Ctrl+Shift+D and Ctrl+Shift+E split right and down.
- **Side tabs.** Tabs along the top, or stacked down the left (`tab_style` vertical): each row shows which agent or
  program runs there, whether it is working, needs you, finished or failed, and its branch, grouped by project.
  Ctrl+Shift+P, "Switch to side tabs", or Settings, Appearance, Tabs switches and remembers it. [More](docs/config.md).
- **Sessions that survive.** A background server keeps your shells running when you close the window. Reopen it to reattach, or attach over SSH with `boltty attach HOST`.
- **A command palette.** Ctrl+Shift+P runs any action, or types a command into the focused pane.
- **Start an agent in a pane.** The Agent button or Ctrl+Shift+G opens Claude Code, Codex, Pi or any tool you configure in a split beside you, with agent access for that pane only; also `boltty agent NAME`. [More](docs/agent-pane.md).
- **Find** with Ctrl+Shift+F searches everything still on screen and in scrollback, including wrapped lines.
- **An editor with change review.** Ctrl+Shift+O opens a file. When an agent proposes changes, you accept or reject each one.
- **Compose** with Ctrl+Shift+Enter: a spell-checked box for long prompts at the bottom of the pane. Ctrl+Enter pastes it into an agent (you press Enter there), puts it in the shell's input, or holds it while the program asks a question or a password ([details](docs/terminal.md#compose-box)).
- **AI features, switched off in one click.** They are on by default and nothing is sent to a model until you add one; the first start says so once, and the "AI features" switch in Settings turns them off. Off (or with `boltty --post-ai`), Boltty is a plain terminal: agents are refused and every agent control disappears. [More](docs/ai-features.md).
- **Saved history.** Every command, who ran it and its masked output are kept in one SQLite file you can search, export and edit: `boltty history`. [More](docs/history.md).
- **Boltty the robot** says hello the first time you start (7 s; any key skips it). `boltty +hello` brings him back. [More](docs/robot.md).

## Install

**Fedora:** download the RPM from the [latest release](https://git.servorra.com/servorra/boltty/releases/latest), then

```sh
sudo dnf install ./boltty-*.x86_64.rpm
```

**Debian 13 and Ubuntu 26.04:** download the .deb from the [latest release](https://git.servorra.com/servorra/boltty/releases/latest), then `sudo apt install ./boltty_*_amd64.deb`.

**Arch Linux:** `boltty` in the AUR (coming).

**From source** (Rust and Cargo):

```sh
cargo build --release -p boltty
./target/release/boltty
```

The window needs a graphical display. `boltty edit FILE[:LINE[:COL]]` also works in a plain terminal.
Packaging details are in [Linux packages](docs/release-linux.md).

## Learn more

[Getting started](docs/getting-started.md) ·
[Keyboard shortcuts](docs/shortcuts.md) ·
[Settings](docs/settings.md) ·
[Configuration](docs/config.md) ·
[Themes](docs/themes.md) ·
[Agent API](docs/agent-api.md)

Boltty is built on forks of Alacritty's terminal and parser, wgpu, cosmic-text and winit.

## Licence

Boltty is licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
Copyright (C) 2026 Servorra LLC. Created by Marc Mironescu (@rustytensor).
Dependencies keep their own licences, including MPL-2.0 for spellbook.
The Boltty icon (`assets/icons`, `assets/brand`) is under the same licence.
The bundled Geist, Geist Mono, JetBrains Mono and Inter fonts are under the SIL Open Font License 1.1.
See [NOTICE](NOTICE) for attributions.
