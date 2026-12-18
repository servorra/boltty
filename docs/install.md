# Install

Boltty runs on Linux. Packages are built for Arch (Omarchy) first. The window needs a graphical display. `boltty-cli edit FILE[:LINE[:COL]]` also works in a plain terminal.

Boltty is three programs, and they belong in the same folder. Each one finds the others as the file next to itself, not by searching `PATH`.

| Program | What it is |
| --- | --- |
| `boltty` | The window. The app menu runs this. |
| `boltty-cli` | The commands: the session server, history, agents, the editor, and the logo. |
| `boltty-server` | The session server. It owns the shells and agents that windows show. |

`boltty --help` lists the window's flags and points at `boltty-cli --help` for commands. See [the command line](cli.md).

## Arch and Omarchy

From a clone of the repository, the git packages build the checkout you have:

```sh
git clone https://github.com/servorra/boltty
cd boltty/packaging/arch-git
makepkg -si
```

That builds three packages: `boltty-git`, `boltty-cli-git` and `boltty-server-git`. `makepkg -si` installs the ones the `PKGBUILD` names. `boltty-git` depends on the other two at the same version, provides `boltty` and conflicts with the release package of that name. The git command and server packages provide and conflict with `boltty-cli` and `boltty-server` the same way, so a git install and a release install do not mix.

The release packages are `boltty`, `boltty-cli` and `boltty-server` in `packaging/arch`. Build them with `makepkg -si` in that folder. The git packages' version comes from the latest `v*` tag in the checkout (`git describe`), so it sorts before the matching release.

Then open **Boltty** from your app menu, or run `boltty`.

## What the packages install

The window package installs the window and the desktop files. The other two install their own program and man page. Licence files go in `/usr/share/licenses/<package>`.

| Package | Installed |
| --- | --- |
| `boltty` or `boltty-git` | `/usr/bin/boltty`, `/usr/share/applications/boltty.desktop`, `/usr/share/metainfo/com.servorra.Boltty.metainfo.xml`, icons under `/usr/share/icons/hicolor/`, `/usr/share/man/man1/boltty.1`, font licence texts |
| `boltty-cli` or `boltty-cli-git` | `/usr/bin/boltty-cli`, `/usr/share/man/man1/boltty-cli.1` |
| `boltty-server` or `boltty-server-git` | `/usr/bin/boltty-server`, `/usr/lib/systemd/user/boltty-server.service`, `/usr/lib/systemd/user/boltty-server@.service`, `/usr/share/man/man1/boltty-server.1` |

The desktop entry is named Boltty, runs `boltty`, uses icon `boltty`, and is a terminal emulator. Its startup class is `boltty`, the same id the window sets. Pacman refreshes the icon cache itself.

Every package also installs the project licences, the forked terminal crates' licences, the Catppuccin licence, and `SOURCES-terminal-schemes.md`. Only the window package installs the bundled fonts' licence texts: Geist, JetBrains Mono, Inter, Fira Code, Cascadia Code, Monaspace, Maple Mono, IBM Plex Mono and Iosevka (SIL Open Font License 1.1), DejaVu and Nerd Fonts symbols.

Fonts are not installed as font files. They are compiled into the window. Your settings, history and running session are not part of any package. See [Uninstall](#uninstall).

The user unit is installed and left off. It does not start at login until you turn it on. See [The session server unit](#the-session-server-unit).

## Dependencies

Required to build: `cargo`, `sqlite`, `libxkbcommon`, `wayland`, `fontconfig`, `freetype2`, `libxcb` and `libxkbcommon-x11`. The git packages also need `git`. The package build uses the stable Rust toolchain (`RUSTUP_TOOLCHAIN=stable`), fetches with `cargo fetch --locked`, and builds the window first, then the other two programs together, each with `cargo build --frozen --release -j 8`. They are separate builds so the server and the commands do not link the window's graphics libraries.

The window needs, as its package declares:

- `glibc`, `libgcc`, `sqlite`
- `hicolor-icon-theme`
- `libxkbcommon`, `libxkbcommon-x11`, `libxcb`
- `vulkan-icd-loader`, `wayland`
- `fontconfig`, `freetype2`
- `hunspell-en_us` (spell-check in the compose box)
- `boltty-cli` and `boltty-server` at the same package version (the git package names the `-git` packages)

Optional for the window:

- `libx11`: X11 sessions
- `libxcursor`: mouse cursors on X11
- `libglvnd`: EGL when Vulkan is not available

The window opens libxkbcommon, Vulkan or EGL, and Wayland or X11 at run time.

`boltty-cli` and `boltty-server` need `glibc`, `libgcc` and `sqlite`. The command package names the server package as optional: the commands talk to it, and a window install already pulls it in.

## Build from source

From the top of the clone, with Rust and Cargo:

```sh
scripts/build-programs.sh --release
./target/release/boltty
```

That script builds `boltty`, then `boltty-cli` and `boltty-server`, with at most 8 jobs. The workspace is Rust edition 2024. If `CARGO_TARGET_DIR` is set, the binaries are under that directory instead of `./target`. A source build does not install the desktop file, icons, man pages, unit file or licence files. You still need the libraries in [Dependencies](#dependencies) to run the window.

Keep the three binaries side by side. When the window starts a server of its own, it uses the `boltty-server` next to itself. If that file is missing, the message names the path and says it is not installed. An enabled user unit is the exception: see [The session server unit](#the-session-server-unit).

## A server on another machine

A VPS or any other Linux machine needs only `boltty-server` and `boltty-cli`, not the window. `boltty-cli connect HOST`
and `boltty --connect HOST` reach the server there over your own `ssh`, and they look for `boltty-server` in
`~/.local/bin` or on `PATH` on that machine, where it starts a server if none runs. See
[a window for another machine](terminal.md#a-window-for-another-machine). To install the release's ready-made
programs there instead of building them, see [Sessions and remote machines](sessions.md#install-it-there).

Those two programs also build as static programs for x86_64 Linux (musl), with no shared library needed, so one build runs
on any distribution:

```sh
rustup target add x86_64-unknown-linux-musl
scripts/build-programs.sh --release --static
```

The build needs a C compiler for that target: `musl-gcc` (package `musl` on Arch, `musl-tools` on Debian), or the one
`CC_x86_64_unknown_linux_musl` names. The programs are in `target/x86_64-unknown-linux-musl/release/`. SQLite is bundled in
that build. The window needs the system's graphics libraries, so it has no static build. Copy `boltty-server` and
`boltty-cli` to `~/.local/bin` on the host.

## The session server unit

`boltty-server` ships a systemd user unit, `/usr/lib/systemd/user/boltty-server.service`. It is not enabled. The package does not start it.

To start it at login:

```sh
systemctl --user enable --now boltty-server
```

The unit runs `/usr/bin/boltty-server`. `systemctl --user reload boltty-server` moves it to the installed build and keeps the shells (`boltty-cli update-server`); a restart of the unit ends them. `Restart=on-failure` starts it again only when it fails. Stopping the unit ends the server. Its panes end with it. Programs that had already left their pane keep running (`KillMode=process`).

Each other session server instance has the template unit `/usr/lib/systemd/user/boltty-server@.service`: `boltty-server@agents.service` runs `boltty-server --instance agents`. `boltty-cli instance enable agents` turns it on at login. `main` runs only as `boltty-server.service`.

You do not need the unit for a normal window. If nothing is listening, the window starts the `boltty-server` beside it. It does that unless `boltty-server.service` is enabled, the socket is the default one, and you did not pass `--config` or `--post-ai`. In that case it runs `systemctl --user start boltty-server.service` and waits for the socket. See [Getting started](getting-started.md#the-session-server).

## Upgrade

Installing a new package replaces the binaries. It does not replace a session server that is already running. That process keeps the binary it was started from. A newer window attaches to it and shows this on the status line:

`Session server is another v<version> build. Restart it to update (boltty-cli server restart or the palette); its shells keep running.`

A server older than 2.1 cannot hand its shells over: for it, and for a server that reports no version (`an older build`), the line says `Reset it to update (boltty-cli server reset or the palette); that ends its shells.`

Update it, which keeps its shells:

```sh
boltty-cli update-server
```

The server replaces itself in its own process and runs the installed build. Its pid, its shells and the programs in them
stay, and open windows reconnect by themselves. It prints `The session server runs VERSION. N shells kept running.`
**Update the session server** in the command palette and the Boltty menu does the same. The update is refused, and
changes nothing, when the new build cannot read the old one's state, or while a coding agent runs in Blocks view (update
between its turns). A server from before 2.1 cannot keep its shells: `boltty-cli update-server --end-shells` restarts it.
With **Keep shells across a server upgrade** (`keep_shells_on_upgrade`) off, the command says how many shells would end
and changes nothing until you add `--end-shells`.

`boltty-cli server restart` is the same handover. Or reset it, which ends every shell:

```sh
boltty-cli server reset
```

It prints `Session server reset (version <version>). Its shells were ended.` Every shell and agent on the old server ends. Open windows find the new server and open a new tab on it.

A server the window started itself is replaced by the `boltty-server` next to `boltty-cli`. A server that is the main process of `boltty-server.service` is stopped and started again through `systemctl --user` (`stop` and `restart` of that unit). `boltty-cli server status` then adds a line: `Run by boltty-server.service.`

The same restart is **Restart session server** in the command palette and in the Boltty menu. It asks first. The card says `This ends 1 shell or agent.` or `This ends N shells and agents.` Enter and Escape keep the server.

On an upgrade from a release before the three programs, pacman prints a short note that Boltty is now these three programs, that the old window command names are gone, and that a server started before the upgrade keeps running until `boltty-cli server restart`.

Closing the window does not restart the server. Closing the last pane does end a server that has no tabs left (about 200 ms after that close). The next window then starts a server again, by the rule in [The session server unit](#the-session-server-unit). `boltty-cli server restart` is the step the upgrade note names.

`boltty-cli server stop`, `restart` and `reset` from inside one of the server's own panes are refused. Run them from another terminal, or use the palette. See [Troubleshooting](troubleshooting.md#an-old-session-server-after-an-update).

## Uninstall

Remove the packages you installed:

```sh
pacman -R boltty-git boltty-cli-git boltty-server-git
```

or `pacman -R boltty boltty-cli boltty-server` for the release packages. The window package depends on the other two, so removing only the window leaves the commands and the server.

That removes the files under `/usr` listed above, including the unit file. It does not remove:

- settings: `$XDG_CONFIG_HOME/boltty/config.xml`, or `~/.config/boltty/config.xml`
- saved layout: `boltty/layout.json` beside that file
- history: `$XDG_DATA_HOME/boltty/history.sqlite3`, or `~/.local/share/boltty/history.sqlite3`
- state, including saved AI conversations, the first-start logo marker, open project folds and the help window's size: `$XDG_STATE_HOME/boltty`, or `~/.local/state/boltty`

A session server that is still running keeps going until you stop it (`boltty-cli server stop`) or its last pane is closed. If you had enabled the user unit, disabling it is your own step: the package script does not do it.

## Licence

Boltty is MIT or Apache-2.0, at your option. Copyright (C) 2026 Servorra LLC. Boltty and its logo are trademarks of Servorra LLC. Dependencies keep their own licences. The window package's licence list is `MIT OR Apache-2.0`, `OFL-1.1`, `Bitstream-Vera`, `MIT`, `Apache-2.0`, `CC-BY-4.0` and `Unlicense`. The command and server packages list `MIT OR Apache-2.0` and `MIT`.

<!-- sources: packaging/arch/PKGBUILD, packaging/arch-git/PKGBUILD, packaging/arch/boltty.install, packaging/linux/boltty.desktop, packaging/linux/boltty-server.service, README.md, scripts/build-programs.sh, Cargo.toml, crates/boltty/src/main.rs, crates/boltty-cli/src/main.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-server/src/main.rs, crates/boltty-server/src/lib.rs, crates/boltty-client/src/programs.rs, crates/boltty-client/src/session.rs, crates/boltty-client/src/lifecycle.rs, crates/boltty/src/main_window/server_control.rs, crates/boltty/src/main_window/app_menu.rs, crates/boltty/src/fonts.rs, crates/boltty-api/src/lib.rs, crates/boltty-core/src/engine.rs, crates/boltty-state/src/platform.rs, crates/boltty-state/src/layout_store.rs, crates/boltty-core/src/platform/linux.rs -->
