# Troubleshooting

Start `boltty` from a terminal when you want to see what it prints. Lines on standard error begin with `boltty:`, `boltty-cli:` or `boltty-server:`. The status line shows the same notices the window collected at start (a problem in the settings file, a missing font, ignored settings, an old session server), joined with ". ". Settings shows a problem with the settings file in a banner at the foot of the page.

Boltty does not write a log file, and it does not install a system service that is on. The user unit `boltty-server.service` is shipped off and names no log path. A session server that fails before its socket appears reports why to the program that started it: that launcher reads up to the last 2 KiB of the server's standard error, then the temporary file is gone. A server that is already running does not keep a file you can open.

`boltty-cli server status` prints `Session server version <version>, pid <pid>, <N> pane.` or `panes.`, or `No session server is running.` (exit status 3) when none is. When the server is the main process of `boltty-server.service`, it adds `Run by boltty-server.service.` Stop and restart of that server go through `systemctl --user`.

## The config file

The file is `$XDG_CONFIG_HOME/boltty/config.xml`, or `~/.config/boltty/config.xml`. `boltty --config PATH` selects another file. A missing default file is not an error. A missing file named with `--config` is: the window does not start, and the message is `config <path>: <the system's reason>`.

**Unknown keys.** A top-level key Boltty does not read is ignored. The rest of the file applies. The status line and standard error say, for one key:

`Unknown setting "<name>" (line N) in the config file is ignored; remove it or check its spelling`

Several keys are named the same way, up to three, then `and N more`. A name longer than 64 characters is cut. Remove the element, or fix the spelling. Saving from Settings keeps an unknown element as you wrote it. A field Boltty does not read inside an entry of `agents`, `ai_models` or `language_servers` is still an error.

**A bad value or a file that does not parse.** The window still opens. The status line says:

`config.xml line 4: <the problem>. Boltty goes on with the settings it had, or with the defaults if it has just started`

The same notice comes up when the file changes while the window is open, and goes once the file is right again. A file that ends in the middle is named as such, with the last setting that could be read:

`config.xml line 6: the file is not complete: it ends inside command_input, and the last setting that could be read is tools_panel. ...`

For a setting that falls back on its own, the notice ends with `The file's other settings are in use` instead. Standard error says at start:

`boltty: config <path>: <the problem>; using the default settings`

Settings' banner shows the problem with its line too. The file is left as it is until you change something in Settings. That change writes a well-formed file. Until then, a cold start uses the defaults. If the file is removed while Boltty is open, Settings says `settings file was removed; keeping last good settings`.

A file that does not parse also skips the first-start AI card, because answering it would overwrite the file. Fix the file, or change a setting in Settings, then start again if you still want the card.

**Others can change your settings.** The settings name commands that Boltty runs, so only you should be able to write to `config.xml` and its folder. When others can, the status line and standard error say, for example:

`Others can change your settings: <path> is writable by its group or other users; fix it with: chmod go-w <path>`

The settings stay in use, and the notice goes once you have run the command. Nothing is said about a group that only you are in, which is what a umask of `002` gives on most systems.

**Other file problems Settings names:**

- `settings path must be a regular file (not a symlink)`
- `settings file exceeds 1 MiB`

**An old JSON file.** If `config.json` is present and `config.xml` is not, the first start writes `config.xml` and renames the JSON file to `config.json.migrated`. `--config` does not migrate. If the JSON is not valid, standard error names the file and says it was not migrated.

## An old session server after an update

Installing a new package replaces the binaries. It does not replace a session server that is still running. That process keeps the binary it was started from. The new window attaches to it. You get the old server's behaviour, not the new build's.

The status line says:

`Session server is another v<version> build. Restart it to update (boltty-cli server restart or the palette); its shells keep running.`

A server older than 2.1 cannot hand its shells over: for it, and for a server that reports no version (`an older build`), the line says `Reset it to update (boltty-cli server reset or the palette); that ends its shells.`

Update it from another terminal, not from inside a pane of that server. This keeps its shells:

```sh
boltty-cli update-server
```

**Update the session server** in the command palette or the Boltty menu does the same. It is refused, with the reason
printed, when the new build cannot read the old state or while a coding agent runs in Blocks view. A server from before
2.1, or `keep_shells_on_upgrade` off, needs `--end-shells`, which ends the shells.

`boltty-cli server restart` does the same handover and prints `Session server restarted (version <version>). N shells kept running.` To start afresh instead:

```sh
boltty-cli server reset
```

It prints `Session server reset (version <version>). Its shells were ended.` The old shells and agents end. Open windows find the new server and open a new tab. A server the window started itself is replaced by the `boltty-server` next to `boltty-cli`. A server run by `boltty-server.service` is stopped and started again with `systemctl --user stop` and `systemctl --user restart`.

**Restart session server** in the command palette, or in the Boltty menu, asks first. The card says `This ends 1 shell or agent.` or `This ends N shells and agents.` **Keep it** holds the keyboard, so Enter and Escape keep the old server.

From inside one of the server's panes, `boltty-cli server stop`, `restart` and `reset` are refused:

`only the session server's owner may do this, and a program inside one of its panes is not the owner: run it from another terminal, or use Restart session server or Stop session server in Boltty's command palette`

Closing the window does not restart the server. The question for a window close says your panes keep running and come back with the next window. Closing the last pane (`Ctrl+Shift+W`) does end the server, about 200 ms after that close, because nothing is left. The next `boltty` then starts a server again: `systemctl --user start boltty-server.service` when that unit is enabled, the socket is the default one, and you did not pass `--config` or `--post-ai`; otherwise the `boltty-server` beside the window. `boltty-cli server restart` is the step the status line names.

If the server goes away while the window is open, the window says `The session server stopped, and its shells and agents have ended. Restart session server in the command palette starts a new one.` It looks for a new server at the same socket. It does not start one by itself after that. **Stop session server** leaves the window without a server. Editor tabs stay. The notice then says to use **Restart session server** in the palette.

A server you started with `--post-ai` keeps AI features off until that server restarts, even if you edit the config. Settings > General shows the switch off and locked, and says: `Restart the server without --post-ai to turn AI features on: run boltty-cli server restart.`

## Connecting to another machine

`boltty-cli connect HOST` and the window's **Connect to host…** use your own `ssh`. If `ssh HOST` does not sign in by
itself in a terminal, fix that first: your ssh config decides the user, the port, the keys and the jumps.

- A host without `boltty-server` says so, and shows how to install it there. The far side looks in `~/.local/bin` and on
  `PATH`.
- A new host key starts on Cancel. Only Connect answers yes. A changed host key is ssh's own refusal, and Boltty gives no
  way to accept it. Boltty never edits `known_hosts`.
- A server on the host older than the window works with what it has, and a banner names what is missing. One too new says
  so and asks you to update Boltty on this computer. Your shells on the host keep running.
- When the link is lost the window says so at once. The panes stay, dimmed, and what you type is not sent. It tries again
  after 1, 2, 4 and 8 seconds, then every 30 seconds. When ssh needs an answer to sign in again, the banner says so and
  **Reconnect** brings it back. A server that was restarted meanwhile means the old shells ended, and the banner says so.
- ssh's shared connections live in `$XDG_RUNTIME_DIR/boltty/ssh`, which must be private to you (mode 0700).
- With no display, `boltty-cli connect HOST SESSION` attaches the session in your terminal and ends with
  `[lost the connection to HOST]` when the link drops.

## Attaching from a terminal

`boltty-cli attach NAME` and `boltty-cli connect HOST NAME` print one of these when they cannot start:

| Message | Meaning |
| --- | --- |
| `no session named NAME` | There is no session with that exact name. `boltty-cli ls` lists them |
| `no sessions: no session server runs` | No server runs. Start a window, or `boltty-cli new` |
| `attach needs a terminal for its input and output` | It was run with its input or output redirected |
| `attach takes one session name` | More than one name was given |
| `from inside a pane, attach needs a session name: it switches this pane's window` | Inside one of the server's panes `attach` switches the window, so it needs a name |

When it ends it puts your terminal back and prints one last line, such as `[detached from NAME]` or `[lost the session
server]`. See [attaching from another terminal](terminal.md#attaching-from-another-terminal).

## No display or no GPU

The window needs a graphical session: Wayland or X11. It opens libxkbcommon, and Vulkan or EGL, at run time.

The Arch window package requires `vulkan-icd-loader` and `wayland`. It also requires `libxkbcommon`, `libxkbcommon-x11` and `libxcb`. Optional packages:

- `libglvnd`, for EGL when Vulkan is not available
- `libx11`, for an X11 session
- `libxcursor`, for mouse cursors on X11

If the window cannot start, `boltty` prints `boltty: <reason>` and exits with status 1. A failure while opening the window is `opening the window: <reason>`. The exact words of a GPU failure come from the window toolkit, not from a sentence Boltty writes itself.

`boltty-server` does not need a display. `boltty-cli` does not open a window. Without a display, `boltty-cli edit FILE` opens a file in a plain terminal. `boltty-cli --help` lists the other commands.

## Fonts

The window's fonts are compiled into `boltty`. You do not install them separately. The default terminal font is JetBrains Mono at 16 px, with lines 1.2 times the font height. The interface font is Inter. Symbols Nerd Font Mono is the fallback after the terminal font.

If `font_family` names a family that is neither installed nor one of the bundled fonts, the terminal uses JetBrains Mono instead. Standard error and the status line say:

`font_family "<name>" is not installed, so the terminal uses JetBrains Mono; install that font, or choose an installed one in Settings > Appearance`

An empty `font_family` (the default, when the file does not set it) is JetBrains Mono. It is not the system's monospace font.

The font menu lists monospace faces from fontconfig, plus the bundled ones. The window package depends on `fontconfig` and `freetype2`. Where fontconfig is not available, the menu offers only the eight bundled families: Geist Mono, JetBrains Mono, Fira Code, Cascadia Code, Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka. Inter is the interface font, not a menu entry. Symbols Nerd Font Mono is the glyph fallback, not a menu entry.

Ligatures are off unless you turn them on in Settings.

## The keyring

Cloud model keys are stored in the system keyring (Secret Service), never in the config file. Local endpoints, such as LM Studio or Ollama, do not need a key.

If no keyring is available and a cloud model is asked, the answer is:

`No keyring: Boltty keeps keys in the system keyring. Install and start a Secret Service (GNOME Keyring or KeePassXC), then enter the key again`

If you save a key and the keyring refuses it, Settings says: `The key could not be put in the system keyring.`

Enter the key again in Settings > Accounts & models after the keyring is running. A model with no key stored says: `No key is stored for this endpoint: enter it again in Accounts & models`.

### Locked, or not answering

Boltty starts without waiting for the keyring. If it holds a sign-in or key of Boltty's, or may hold one, masked text waits until the keyring has answered: Boltty cannot hide a token it does not know. The terminal itself works as usual. The window says once which of the two it is:

`The system keyring is locked. Unlock it, or turn AI features off.`

`The system keyring does not answer. Restart it or log in again, or turn AI features off.`

Until then:

- agents, `boltty-cli run`, Ask and the help panel are refused with that sentence (error code `secrets_pending`);
- search and block copy are refused;
- saved history, the logs and a pane's saved output are not written. They catch up afterwards, masked. Each pane keeps at most 8 MiB waiting; a notice says when finished commands were dropped.

The hold does not end by itself with time, or when you close the password prompt. Boltty asks for the password once, then looks again every few seconds. If you turn AI features off, Boltty no longer reads the keyring, nothing waits, and a token a pane printed is not masked in saved history or the logs.

Boltty remembers in `~/.local/state/boltty/keyring.json` which of its entries the keyring held, never a secret. Once the keyring has said that nothing is stored, a keyring that does not answer holds nothing back.

## Shell integration

Command blocks and the editor input need prompt marks. Boltty adds them for bash and zsh. fish 4 writes its own marks. Boltty only adds, for fish, the mark that says whether `Ctrl+R` is still fish's own history search.

This happens only when the pane's program is a single command whose file name is `bash`, `zsh` or `fish`. The shell is `$SHELL` when that is an absolute path to a file, otherwise `/bin/sh`. If that program is not bash, zsh or fish (a common case is `/bin/sh` pointing at something else), the pane starts as given and there are no marks. Set `$SHELL` to the shell you want, then open a new tab.

The scripts are written to `$XDG_RUNTIME_DIR/boltty/shell-<version>-<uid>`, mode `0700`. If `XDG_RUNTIME_DIR` is unset or not an absolute path, they go in the temporary directory. If that folder cannot be created, the shell starts without the integration, and Boltty does not say so.

**bash.** The pane starts as `bash --init-file <scripts>/boltty.bash -i`. That file reads `/etc/bash.bashrc` and `~/.bashrc`, then adds the marks. Marks are added only on bash 4.4 or newer. A bash you start inside the pane does not get them unless `~/.bashrc` contains:

```sh
[ -n "$BOLTTY_SHELL_DIR" ] && . "$BOLTTY_SHELL_DIR/boltty.bash"
```

That line is safe when Boltty's own bash reads `~/.bashrc`: the file does not load twice.

**zsh.** Boltty sets `ZDOTDIR` to its own `zsh` folder, which reads your `~/.zshenv` and `~/.zshrc` (or the ones in your previous `ZDOTDIR`) and then adds the marks. A nested zsh does not get this unless it is itself started the same way.

**fish.** The pane starts as `fish --init-command 'source <scripts>/boltty.fish'`, after your own config, so a `Ctrl+R` binding of yours is already there. fish older than 4 does not write OSC 133 marks, and Boltty does not add those marks for fish. Blocks and the editor input then do not see prompts. Use fish 4, or bash or zsh.

A prompt setup that replaces `PS1` or `PROMPT_COMMAND` after Boltty's functions run can drop the marks. Boltty sets them after it reads your rc files. If blocks never appear and the shell is bash, zsh or fish 4, check that nothing later clears `PROMPT_COMMAND` (bash) or the precmd hook (zsh).

## The session socket

The default socket is `$XDG_RUNTIME_DIR/boltty/server.sock`, or `/run/user/<uid>/boltty/server.sock` when `XDG_RUNTIME_DIR` is unset. The runtime directory must be yours, and not writable by the group or by other users. If it is not, Boltty refuses to start and the message says how to fix it, for example:

`<path> is writable by its group or other users; fix it with: chmod go-w <path>`

The socket's own folder must be a real folder (not a link), yours, and private (mode `0700`). A message that names `chmod 700` or `mkdir -m 700` is that check. Boltty never deletes a socket path that is a link, not a socket, or another user's. The message says to move it away, or to start with another `--socket`.

`finding the session socket: ...` means the runtime directory could not be used. `cannot connect to session server <path>: ...` means a server did not appear. If the server exited before it was ready, the message includes what it printed, or `the session server stopped before it was ready` with its exit status. `server startup timed out` means nothing answered within 10 seconds and the server did not say why.

If two servers try to take the same socket, the one that loses says `cannot lock session server for <path>: another session server for it is starting or running` and names the lock file.

The window, the commands and the server find each other as files in the same folder, not through `PATH`. If `boltty-server` is not next to `boltty`, the window says that path is not installed.

## Tabs and output are not saved

`Tabs and output are not saved for a restart: <path> is writable by its group or other users; fix it with: chmod go-w <path>`, or `The saved tabs did not come back, and nothing is saved: ...`, means that other users could change what Boltty would bring back after a restart. Run the command it names. With `No space left on device` or another reason of the system, the disk is full or cannot be read or written. What was saved stays as it was, and saving goes on by itself a few seconds after the cause is gone. See [restore after a restart](terminal.md#restore-after-a-restart).

## The logo did not show

The logo runs once, in the first new tab, when **Logo at first start** is on, the server accepts it, `boltty-cli` is next to `boltty-server`, and the state folder can hold a marker. The marker is `first-start-logo` in `$XDG_STATE_HOME/boltty`, or `~/.local/state/boltty`. If that file exists, later starts skip the logo. `boltty-cli +logo` draws it again. An older session server, a session that already has tabs, a missing `boltty-cli`, or a state folder that cannot be created, also skips it, without a separate error.

<!-- sources: crates/boltty-state/src/config.rs, crates/boltty-state/src/unknown_keys.rs, crates/boltty-state/src/config_xml.rs, crates/boltty-state/src/settings.rs, crates/boltty/src/main.rs, crates/boltty/src/settings.rs, crates/boltty/src/settings/pages/general.rs, crates/boltty-client/src/session.rs, crates/boltty-client/src/lifecycle.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-core/src/platform/linux.rs, crates/boltty-core/src/engine.rs, crates/boltty-api/src/lib.rs, crates/boltty/src/main_window/close_question.rs, crates/boltty/src/main_window/server_control.rs, crates/boltty/src/fonts.rs, crates/boltty/src/tokens.rs, crates/boltty-core/src/ai_help.rs, crates/boltty/src/main_window/settings_window.rs, crates/boltty-core/src/shell.rs, crates/boltty-core/src/shell/boltty.bash, crates/boltty-core/src/shell/boltty.fish, crates/boltty-core/src/shell/zshenv, crates/boltty-core/src/shell/zshrc, crates/boltty-cli/src/logo.rs, crates/boltty-server/src/lib.rs, crates/boltty-client/src/programs.rs, packaging/arch/PKGBUILD, packaging/linux/boltty-server.service -->
