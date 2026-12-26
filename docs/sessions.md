# Sessions and remote machines

Your shells do not live in the Boltty window. A session server holds them, so you can close the window and come back,
reach a shell from any other terminal, as with tmux, and keep the work running on another machine that you connect to
over `ssh`.

## The session server

Boltty is three programs:

| Program | What it is |
| --- | --- |
| `boltty-server` | The session server. It owns your shells and agents |
| `boltty` | The window, one of the server's clients |
| `boltty-cli` | The commands, for any terminal |

You do not have to start the server: a window starts one when none is running. Closing the window leaves the server and
everything in it running, and the next window shows it again. When you close the last pane yourself, the server exits.

```sh
boltty-cli server status     # version, pid and number of panes
boltty-cli server stop       # ends the server, and every shell with it
boltty-cli server restart    # the installed build takes over, every shell keeps running
boltty-cli server reset      # stops it and starts a new one
```

`stop` and `reset` end your shells without asking. All three are refused from inside a Boltty pane. The window's command
palette has both too, and asks first. See [the session server](terminal.md#the-session-server).

A program that left its pane (`setsid`, `nohup`, a double fork) keeps running when its server stops, and it never
becomes the owner of another server: a server run by a systemd unit of its own marks that unit's cgroup, which the
program stays in, and any other server runs below a small `boltty-server --reaper` process that holds such programs
until the last one ends. Both stop accidents and leftovers, not a same-user program that means harm: one can remove
the mark from its own cgroup.

### More than one server

`main` is the server you get by default. You can run others beside it, each with its own socket, sessions and a few
settings of its own, for example one for scripts and agents:

```sh
boltty-cli instance new agents              # listed in the config; not started yet
boltty-cli --instance agents new -d -s job  # starts it and makes a session there
boltty-cli instance list                    # main first, then the others
```

Every command takes `--instance NAME`, before or after its own word, and a program in a pane talks to its own server
without it. See [Command line](cli.md#which-server) and [Config](config.md#server-instances). A program in one
server's panes is never the owner of another server: from inside a pane of `main`, `boltty-cli --instance agents server
stop` is refused.

### Full and Light

Each server is Full or Light. `main` is Full unless you make it Light (`profile` in the config, or `boltty-cli instance
profile main light`); a new instance is Light unless you ask for Full (`boltty-cli instance new NAME --profile full`).

- **Full** has everything: AI help, coding agents in Blocks view, agent cards and the agent API.
- **Light** has sessions, `attach`, `capture`, `send`, `wait`, [`run`](cli.md#run), logs, updates that keep the shells
  and restore after a reboot, and nothing of AI: AI help, the agent API, Blocks and agent cards are off, and no
  window or setting turns them on while it is Light. An agent that connects gets nothing but the reason:
  `This server is a Light instance (NAME): the agent API and AI help are off. Settings > Servers changes its profile.`
  `boltty-cli mcp` exits 2 with it, and `boltty-cli hook ask` answers `ask` at once.

`boltty-cli instance profile NAME light` (or `full`) switches a running server at once, with no restart. Going Light
ends what turning AI features off ends: agents in Blocks view, agent access given to panes, and answers still coming
from a model. Shells keep running. Going back to Full, agent access stays off until you give it again.

### Driving one server from another

A program in a pane of one instance may run session commands on another, if that one lists it under `driven_from`
([Config](config.md#server-instances)). With `agents` driven from `main`, a script in a `main` pane can run:

```sh
boltty-cli --instance agents run build --new -- make
boltty-cli --instance agents capture build
```

A driver may use every session command (`new`, `ls`, `has`, `value`, `rename`, `send`, `capture`, `wait`, `detach`, `run`,
`kill`) and may start the server when it is stopped, and nothing else: no `server stop`, no profile, no AI help,
no windows. It must still be in a live pane: a program that left its pane, or whose pane closed, gets nothing.
A connection belongs to the program that opened it: when that program ends or its pane closes, the connection is refused
from the next request on.
The instance also asks the pane's own server whether the pane was started with the program that leads the caller's
session. When that server gives no answer within a second, the request is refused with "try again", and it is asked again
for the next one. Only a server older than 2.6.6 does not know the question, and then what the kernel says counts alone.
With such a server one case is not told apart: a program that left its pane's session, kept the pane's terminal open and
took it over when the pane's first program ended still counts as in that pane. Update every instance to close it.
Driving does not pass through: `c` driving `b` driving `a` does not let `c` drive `a`. Taking an instance off
`driven_from` takes effect at once, also for a connection already open.

### Values on a session

A script that manages sessions can keep small notes on them, such as which conversation or task a session belongs to:

```sh
boltty-cli value build task 1234
boltty-cli value build task          # prints 1234
boltty-cli value build task ""       # takes it away
```

A key has 1 to 64 letters, digits, `.`, `_` and `-` and starts with a letter or digit. A value has at most 4,096 bytes and
no control characters, and a session holds 32. `ls --json` lists them all under `values`. They stay when the session is
renamed and when the server is updated, and go when the session ends; a restart of the computer or `server reset` drops
them. Boltty only keeps them: it never types, runs or logs a value, and no program in a pane is given one.

### Logs

A server can keep a log of what its sessions ran and printed, as `script` or `tmux pipe-pane` would. `main` logs
nothing until you turn it on (`log` in the config); a Light instance logs commands and their output from the start.
The logs go under `$XDG_STATE_HOME/boltty/logs/INSTANCE/` (or `log_folder`), one folder per session:

```text
logs/agents/
  2026-12-14-0932-work/          the session's creation time and name
    commands.log                 one record per command
    raw/t7.log                   everything the pane printed, as it printed it
```

A record in `commands.log` reads:

```text
== 2026-12-14 09:32:05 /home/you/project (t7, typed by owner)
$ cargo build -j 4
   Compiling ...
== exit 0 in 61.2 s
```

`typed by` names who ran it: `owner`, `agent NAME`, or `run` for [`boltty-cli run`](cli.md#run). A shell without
Boltty's prompt marks has no commands to tell apart: its output is written as `(output without a command)` once the
pane has been quiet for 2 s, and when its program ends. `raw/` keeps the escape sequences, so `cat` shows the output as
the pane did.

- Everything is masked before it is written, with the same masker the panes' output goes through for agents. A secret
  the masker does not recognise is written as printed.
- Folders are made 0700 and files 0600, and a link anywhere on the way is never followed.
- A file that reaches `log_file_mib` moves aside as `.1` (then `.2`, and so on) and a new one starts. Boltty deletes
  nothing, unless `log_keep_days` is set: then session folders older than that are removed when the server starts.
- With less than 1 GiB free on the logs' disk, logging pauses and says so (`logging paused` in the server's log); it
  goes on above 2 GiB. The server and its shells are not affected.
- Renaming a session renames its folder, and the log goes on there. An update of the server (`update-server`,
  `server restart`) goes on writing in the same folders and files.

### Runner sessions

`boltty-cli run` runs one command at a time in a session of its own and waits for it, so a script or an agent gets the
output and the exit status back:

```sh
boltty-cli --instance agents run build --new -- cargo build -j 4
echo 'make test' | boltty-cli --instance agents run build -
```

A runner session has no shell: each run is its pane's program. It stays a runner session through `update-server` and
`server restart`: the run that goes keeps going, the ones that wait follow, and their callers get their results. Watch
one with `boltty-cli attach build`. See
[Command line](cli.md#run).

### Start it with your login

The `boltty-server` package installs a systemd user unit, switched off. To have the server start when you log in:

```sh
systemctl --user enable --now boltty-server
```

On a machine where it should start at boot, before anyone logs in, also run `loginctl enable-linger`. Panes of a server
run by the unit get the user manager's environment, not your login shell's. See
[running the server as a systemd unit](terminal.md#running-the-server-as-a-systemd-unit).

## Sessions, as in tmux

A session is a tab with a name. Rename a tab in the window (`Ctrl+Shift+R`) and it is one, or make one from any
terminal:

```sh
boltty-cli new -s work       # a new session, shown in this terminal
boltty-cli ls                # the sessions
boltty-cli attach work       # show it again, here or in an ssh login
```

Press `Ctrl+Space`, then `d`, to detach. The shell keeps running.

Inside a Boltty pane, `new -s` and `attach` switch that window to the session instead, and commands that reach
into other sessions are refused: run those from another terminal ([why](terminal.md#sessions)).

### If you know tmux

| tmux | Boltty |
| --- | --- |
| `tmux new -s work` | `boltty-cli new -s work` |
| `tmux new -d -s work` | `boltty-cli new -d -s work` |
| `tmux ls` | `boltty-cli ls` |
| `tmux attach -t work` | `boltty-cli attach work` |
| `tmux attach -d -t work` | `boltty-cli attach work -d` |
| `tmux has-session -t work` | `boltty-cli has work` |
| `tmux rename-session -t work api` | `boltty-cli rename work api` |
| `tmux detach-client -s work` | `boltty-cli detach work` |
| `tmux kill-session -t work` | `boltty-cli kill work` |
| `tmux kill-server` | `boltty-cli server stop` |
| `tmux send-keys -t work 'make' Enter` | `boltty-cli send work --text 'make' --keys Enter` |
| `tmux capture-pane -p -t work` | `boltty-cli capture work` |
| `tmux capture-pane -p -S -100 -t work` | `boltty-cli capture work --history 100` |

For scripts there is also `boltty-cli wait`: `wait work --exit` waits until the pane's command ends and prints its exit
code, and `wait work --input` waits until the program waits for input. Every command and its options are in
[session commands](cli.md#session-commands).

Where it differs from tmux:

- A session is one tab, and its panes are that tab's splits. There is no level of windows inside a session.
- An attached terminal shows one pane at a time, with a status line. It makes no splits or tabs: do that in a Boltty
  window, or start another session with `boltty-cli new`.
- What a session prints is masked before an attached terminal or `capture` shows it, as in the window (see
  [secrets](secrets.md)).

### In the window

Every window keeps its own current tab, so two windows can look at different sessions of one server. When both show the
same pane, it takes the size of the one that typed in it last. A side tab's menu has **Copy attach command** and
**Detach other clients**. See [sessions](terminal.md#sessions), also for what a command typed inside a Boltty pane may
do.

### Keys in an attached terminal

Everything you type goes to the program, except the prefix, `Ctrl+Space`:

| After the prefix | What it does |
| --- | --- |
| `d` | Detach |
| `s` | Pick a session or a pane |
| `[` | Copy mode |
| `o`, the arrows | The session's other panes |
| `?` | Show these keys |
| `Ctrl+Space` again | Send `Ctrl+Space` to the program |

The prefix is a setting (`attach_prefix`), so it can be tmux's `Ctrl+B`. See
[attaching from another terminal](terminal.md#attaching-from-another-terminal).

### Copy mode

Copy mode moves a cursor over a pane's history with the keyboard, to search, select and copy. Open it with
`Ctrl+Shift+X` in the window, or with the prefix and `[` in an attached terminal. The keys are vi's (`v` selects, `y`
copies, `q` leaves), or emacs's with `copy_keys`. All of them are in [copy mode](terminal.md#copy-mode).

### Extended keys

A program in the window's panes can ask to tell `Shift+Enter` from `Enter`, or `Ctrl+I` from `Tab`, which coding agents
use for a new line in their prompt. An attached terminal is asked for the same keys while it shows
such a pane, if it knows them. See
[extended keys](terminal.md#extended-keys).

## Updates keep your shells

Installing a new Boltty does not touch a running server. Move it to the new build with:

```sh
boltty-cli update-server
```

Your shells, the programs in them, their screens and their history stay, and open windows reconnect by themselves,
each to its own tabs; closed windows stay closed, with their shells running. What you type meanwhile reaches the program
once the new build has it. In the one update from a server before 2.7 a key can get lost, so do not type during it. The
palette's **Update the session server** does the same. The update is refused, and changes nothing, while a coding agent
runs in Blocks view (update between its turns). Commands started by `boltty-cli run` go on, with those that wait.
A server from before 2.7 would lose those commands. While there are any it is not updated, unless you add `--drop-runs`:
the one that runs then goes on without its result and its log record, and those that wait never start. Use the new
`boltty-cli` or a new window for that update: a window from before the upgrade does not look. A command that starts at
that very moment is lost.
`boltty-cli server restart` does the same handover; `boltty-cli server reset` is the other way, and it ends every
shell.
See [update-server](cli.md#update-server).

## After a reboot

No program survives a reboot, a crash or a stopped server. With **Restore layout** on, which it is by default, the
server brings back what it can when it starts again:

| Comes back | Does not |
| --- | --- |
| Every tab and split, with its name and Classic mode, in its folder, with a new shell | The processes that ran in them |
| The windows: each open one waits for a window to show it, each closed one stays in Reopen closed window | |
| Each pane's last 2,000 lines of output, with known secrets masked | A full-screen program's screen |
| Programs on your **Programs to start again** list | Any command that is not on the list |
| Agents that have a **Resume command**, started from Boltty or typed by you | Agents without one: their pane comes back as a shell |

Listed programs and agents start when you first connect, so nothing runs unseen; those in a window that was closed wait
until you reopen it. A secret that Boltty does not
recognise is saved as it was printed. The settings are in Settings > Sessions, and the details in
[restore after a restart](terminal.md#restore-after-a-restart).

## A server on another machine

Run the server on a VPS or a build machine, and your shells and agents stay there while your own computer sleeps or
moves. Boltty reaches it over your own `ssh`: your keys, your `~/.ssh/config` and your jump hosts work as they always
do. The server listens on a socket in your own folder, not on the network: whatever reaches it from outside comes
through ssh.

### Install it there

The host needs `boltty-server` and `boltty-cli`, not the window. On any x86_64 Linux, without root, download
`boltty-server-VERSION-x86_64-linux-static.tar.zst` and `SHA256SUMS` from the
[latest release](https://github.com/servorra/boltty/releases/latest) to the host, then (the host needs `zstd`):

```sh
version=VERSION    # the number in the file's name
sha256sum -c --ignore-missing SHA256SUMS
tar --zstd -xf boltty-server-$version-x86_64-linux-static.tar.zst
mkdir -p ~/.local/bin
install boltty-server-$version-x86_64-linux-static/boltty-{server,cli} ~/.local/bin/
```

Boltty looks for the server in `~/.local/bin` and on `PATH`. To update the host later, run the same steps with the new
release, then `~/.local/bin/boltty-cli update-server` there.

On an Arch host you can install the release's two packages instead, which include the systemd unit:

```sh
sudo pacman -U boltty-cli-VERSION-1-x86_64.pkg.tar.zst boltty-server-VERSION-1-x86_64.pkg.tar.zst
```

To build the programs yourself, see [a server on another machine](install.md#a-server-on-another-machine).

### Open a window for it

Choose **Connect to host…** in the command palette or the Boltty menu, or run:

```sh
boltty --connect HOST
```

HOST is whatever you would give to `ssh`. A new window opens for it, and ssh's questions (a password, a passphrase, a
new host key) appear in Boltty's own dialogs. You do not start anything on the host: the connection starts the server
there if none is running.

The window's tabs, shells, history and agents are the host's: Ctrl+R searches the commands saved there, and deleting one
deletes it there. That needs a boltty-server of 2.6.6 or later on the host; with an older one the panel says so. The
window's fonts, themes, settings and clipboard are yours.
What would read your own computer's disk is off in such a window: Files and Changes, the editor, opening `path:line`
and worktrees. Ask and the help panel are off there too, for now. See
[a window for another machine](terminal.md#a-window-for-another-machine).

### Or stay in the terminal

Log in with `ssh` and use the session commands on the host, as you would tmux:

```sh
boltty-cli new -s work       # start; Ctrl+Space then d detaches
boltty-cli attach work       # come back later
```

With the static install, write `~/.local/bin/boltty-cli` if that folder is not on your `PATH`.

From your own computer, `boltty-cli connect HOST SESSION` shows a session of the host: in a window where there is a
display, and in this terminal where there is none. See [connect](cli.md#connect).

### When the link drops

Nothing on the host stops. A window says so, keeps the panes readable but dimmed, and tries again by itself; what you
type meanwhile is not sent. A terminal attached with `connect` ends with `[lost the connection to HOST]`, and the same
command attaches again. Closing a remote window only disconnects. **Stop server on HOST…** is the one that ends the
shells there, and it asks first.

As with tmux, a host that is set to end your processes when you log out (systemd's `KillUserProcesses=yes`) ends the
server too, unless it runs as the unit with lingering on.

<!-- sources: crates/boltty-cli/src/attach.rs, crates/boltty-cli/src/attach/keys.rs, crates/boltty-cli/src/connect.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-cli/src/sessions.rs, crates/boltty-cli/src/update_command.rs, crates/boltty-client/src/remote.rs, crates/boltty-state/src/restore.rs, crates/boltty/src/main_window/remote_link.rs, docs/terminal.md, docs/cli.md, docs/config.md -->
