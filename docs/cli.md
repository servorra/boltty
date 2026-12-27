# Command line

Boltty is three programs. `boltty` is the window. `boltty-cli` is every command. `boltty-server` is the session server. They do not take each other's commands. When none is running, a window starts the copy of `boltty-server` beside it. It does not look the server up on `PATH`. If the user unit `boltty-server.service` is enabled, you did not pass `--config` or `--post-ai`, and the socket is the default one, it starts that unit with `systemctl --user` instead.

A flag that needs a value, with nothing after it, is an error. Paths below follow the XDG variables when those are set, and the usual folders under your home directory when they are not.

## boltty

```text
boltty [--config FILE] [--socket PATH | --instance NAME] [--post-ai] [--size WxH] [--exec CMD]
boltty --connect HOST [--instance NAME] [--session NAME] [--config FILE] [--size WxH]
boltty --version
boltty -V
boltty --help
boltty -h
```

With no command, it opens a window. If no session server is running, the window starts one and waits for it: the enabled user unit `boltty-server.service`, through `systemctl --user`, when you did not pass `--config` or `--post-ai` and the socket is the default one; otherwise the `boltty-server` beside the window. It joins the server's first tab when the server already has one, otherwise it opens a shell tab.

| Flag | Meaning |
| --- | --- |
| `--config` | Read this config file instead of the usual one |
| `--socket` | Use this session socket instead of the default |
| `--instance` | Open a window for [server instance](sessions.md#more-than-one-server) NAME, started when it does not run; with `--connect`, for that instance on the host. Not with `--socket`. A name the config does not list is refused, as in `boltty-cli`. See [a window for a server instance](terminal.md#a-window-for-a-server-instance) |
| `--size` | Window size in logical pixels, `WIDTHxHEIGHT`. Each side is a whole number from 200 to 16384. The default is 1240 by 760. Example: `--size` `1240x760` |
| `--exec` | Run `bash -c` on the text that follows, in the pane, instead of your shell. The pane stays open after the command ends. The working directory is the server's home |
| `--post-ai` | Turn AI features off for this run. It is not written to the config file. Agents are refused |
| `--connect` | Open a window for the session server on another machine, over ssh. ssh's questions come up in Boltty's own dialogs. See [a window for another machine](terminal.md#a-window-for-another-machine). A host that is empty, starts with `-` or holds a space or a control character is refused |
| `--session` | With `--connect`: the session to show first. A name that is empty, starts with `-` or holds a control character is refused |
| `--version` | Print `boltty` and the build version, and exit 0. `-V` is the same |
| `--help` | Print the usage on standard output and exit 0. The first line is `usage:`. `-h` is the same |

The build version is `git describe` of this tree, without a leading `v`, or the name in `BUILD-VERSION` when there is no git history, or the Cargo version when neither is there.

There is no command on `boltty` itself. An unknown argument prints `boltty: unknown argument: ...` and `Commands are in boltty-cli (boltty-cli --help).` and exits 2. A flag that needs a value and has none exits 2. `--size` that is not `WIDTHxHEIGHT`, or a side outside 200 to 16384, exits 2. A window that cannot open prints `boltty: ...` and exits 1. A window that opens and later closes exits 0. A window started inside a Boltty pane does not open: it prints `boltty: cannot open a window inside a Boltty pane (session server at SOCKET). Open Boltty from your desktop's app menu, or from a terminal outside Boltty.` and exits 1 (see [a window inside a pane](terminal.md#a-window-inside-a-pane)).

If the running server is not the `boltty-server` installed beside the window, the window says `Session server is another vVERSION build. Restart it to update (boltty-cli server restart or the palette); its shells keep running.` A server older than 2.1 cannot hand its shells over, so for it the window says `Reset it to update (boltty-cli server reset or the palette); that ends its shells.` instead, and so does a hello with no version, which says `an older build`.

## boltty-cli

```text
boltty-cli [--instance NAME] COMMAND ...
boltty-cli server status [--socket PATH]
boltty-cli server start [--socket PATH]
boltty-cli server stop [--socket PATH]
boltty-cli server restart [--end-shells] [--drop-runs] [--socket PATH]
boltty-cli server reset [--socket PATH]
boltty-cli instance list [--json]
boltty-cli instance new NAME [--profile full|light]
boltty-cli instance remove NAME
boltty-cli instance profile NAME full|light
boltty-cli instance enable NAME
boltty-cli instance disable NAME
boltty-cli windows [--json]
boltty-cli windows move SESSION ID|new
boltty-cli windows merge ID
boltty-cli windows end ID
boltty-cli connect HOST [SESSION]
boltty-cli update-server [--end-shells] [--drop-runs] [--socket PATH]
boltty-cli attach [NAME] [-d] [--socket PATH]
boltty-cli new [-d] [-s NAME] [--title TITLE] [-c DIR] [--size WxH] [--window ID] [-- COMMAND...]
boltty-cli has NAME
boltty-cli ls [--json]
boltty-cli value NAME KEY [VALUE]
boltty-cli rename OLD NEW
boltty-cli kill NAME
boltty-cli detach NAME
boltty-cli send NAME [--text TEXT] [--keys KEY...]
boltty-cli capture NAME [--history N] [--json]
boltty-cli wait NAME (--exit | --input) [--timeout S]
boltty-cli close PANE
boltty-cli switch NAME
boltty-cli access
boltty-cli run SESSION [--new [--size WxH]] [-c DIR] [-t SECONDS] [--no-wait] (-- COMMAND [ARG...] | -)
boltty-cli run --result SESSION [ID]
boltty-cli history [path|list|search|show|export|delete|clear]
boltty-cli agent [--tab] NAME [DIR]
boltty-cli mcp [--socket PATH] [--config PATH] [--post-ai]
boltty-cli hook ask --pane TAB_ID --text QUESTION
boltty-cli edit FILE[:LINE[:COL]] [--review FILE]
boltty-cli import-colors [--config PATH] FILE
boltty-cli terminal-colors import FILE.palette
boltty-cli --print-defaults
boltty-cli +logo
boltty-cli --version
```

With no argument it prints the usage to stderr and exits 2. `--help` and `-h` print the usage on standard output and exit 0, on `boltty-cli` itself and on every command, including `server stop --help`. The first line starts with `usage:`. Nothing is started and no file is read. `--version` and `-V` print `boltty-cli` and the build version, and exit 0. `--print-defaults` prints one JSON object, `{key: default}`, of every setting's default, and exits 0. An unknown argument prints `boltty-cli: unknown argument: ...` and exits 2.

### connect

`connect HOST [SESSION]` reaches the session server on another machine over the system's `ssh`. The far side runs
`boltty-server --stdio --lanes`, from `~/.local/bin` or `PATH`, which starts a server there when none runs. Your ssh
config decides the user, the port, the keys and the jumps. Boltty never answers a host-key question and never edits
`known_hosts`.

- **With a display** (`WAYLAND_DISPLAY` or `DISPLAY` is set), it opens a window for the host: it starts the `boltty`
  program found on `PATH` as `boltty --connect HOST`, with SESSION shown first when you name one. The window signs in
  with Boltty's own dialogs. `boltty-cli` itself opens no window.
- **Without a display and without SESSION**, it prints one line, `Session server on HOST: version VERSION, pid PID, N pane.`
  or `N panes.`, and disconnects. The shells there keep running.
- **Without a display and with SESSION**, it attaches that session in this terminal, as `attach` does on the host, over
  one ssh connection. ssh signs in first and asks its questions as usual, and only then does the client take over the
  terminal. The status line shows HOST. The keys and the prefix are this computer's settings, and whether copies pass to
  your terminal is HOST's **Pass copies to the outer terminal**. If the connection drops, the client puts your
  terminal back and ends with `[lost the connection to HOST]`. The shells on HOST keep running, and `connect` attaches
  again. A server older than 2.1.0 is refused before anything is drawn.

HOST must not be empty, must not start with `-`, and must not hold a space or a control character. With no host or too many arguments it prints
`boltty-cli connect: say which host, and at most one session` and the usage, and exits 2. A bad host exits 2. A connection that fails prints
`boltty-cli: ...` and exits 1. Success exits 0.

### update-server

`update-server [--end-shells] [--drop-runs] [--socket PATH]` moves a running session server to the `boltty-server` installed now, and
keeps its shells. The server replaces itself in its own process, so its pid, its shells and the programs in them, their
screens and history, and the recent events all stay. Windows reconnect by themselves. It prints `The session server
runs VERSION. N shells kept running.` When no server runs it says so and exits 0.

- The new build first checks that it can read the old one's state. If it cannot, the update is refused, nothing changes,
  and the reason is printed.
- An update is refused while a coding agent runs in Blocks view, since its connection cannot be carried. Update between
  its turns.
- Commands started by [`run`](#run) go on: the one that goes keeps going, the ones that wait their turn start on the new
  build, and every `run` that waits for one gets its output and exit status. `--end-shells` ends the ones that go.
- A server from before 2.7 cannot hand such commands over. While there are any, `update-server`, `server restart` and the
  window's update change nothing and say how many and in which sessions: `3 commands started by run have not ended
  (build: 1 running, 1 waiting; main: 1 running). Nothing changed. Wait for them or interrupt them, then try again.`
  `--drop-runs` goes ahead: a command that runs goes on without its result and its log record, and those that wait never
  start. A window that was open before the upgrade is still the old program and does not look, so update with the new
  `boltty-cli` or a new window. A command that starts between the look and the update is lost.
- While saved tabs wait because the state folder is refused, the update is refused with the reason and the command that
  fixes it (see [restore after a restart](terminal.md#restore-after-a-restart)).
- A server from before 2.1 cannot keep its shells. `--end-shells` restarts it instead.
- With `keep_shells_on_upgrade` off, the command says how many shells would end, what comes back, and `Nothing was
  changed. To go ahead: boltty-cli update-server --end-shells`. With `--end-shells` the panes come back as after any
  restart (see [restore after a restart](terminal.md#restore-after-a-restart)).

An update forgets what was granted to commands run in panes. Exit status: 0 done, 1 refused or failed, 2 bad use. Without
`--socket` it takes the server of the pane it runs in (`BOLTTY_SOCKET`), else the default one.

### attach

`attach [NAME] [-d] [--socket PATH]` shows a session in the terminal it runs in, outside Boltty or in an ssh login, as
tmux's attach does. It draws one pane at a time with a status line. With no NAME it opens the picker of sessions. `-d`
detaches the other clients of the session first. The keys, the prefix and the last line it prints when it ends are in
[attaching from another terminal](terminal.md#attaching-from-another-terminal), and the settings are `attach_prefix`,
`attach_detach_key`, `attach_split_pane`, `attach_status_line`, `attach_prefix_keys` and `attach_forward_clipboard`
([configuration](config.md#sessions)).

- It needs a terminal for its input and output: `attach needs a terminal for its input and output`, exit 2.
- A NAME that is not a session prints `no session named NAME` and exits 1. With no server running it prints `no sessions:
  no session server runs` (or the name error) and exits 1.
- It takes one name: `attach takes one session name`, exit 2.
- Inside one of the server's panes it does not nest. It switches that pane's window to the session, as `switch NAME`
  does, and needs a NAME there: `from inside a pane, attach needs a session name: it switches this pane's window`.
- A config file it cannot read stops it: `the config file: ...`.
- An update of the server (`update-server`, `server restart`) does not end it: it comes back to the same pane by itself,
  and what you typed meanwhile is sent then. It tries for 5 seconds; a server that stopped, another one in its
  place, or an update that ended the shells (`--end-shells`) ends it with `[lost the session server]` and exit 1. `connect HOST SESSION` does not come back.

### Session commands

A session is a tab with a name. These commands work on a session by its exact name, never by the start of one. A name
may start with `-` after `--`. They need the session server's owner, so they are refused from inside one of its panes,
except the few listed under [sessions](terminal.md#sessions). Exit status: 0 done, 1 refused or not found, 2 bad use.
Every one takes `--socket PATH` (before or after the command name; `attach` accepts it before its name too); without it, the server of the pane it runs in (`BOLTTY_SOCKET`), else the default one.

| Command | What it does |
| --- | --- |
| `new [-d] [-s NAME] [--title TITLE] [-c DIR] [--size WxH] [-- COMMAND...]` | Starts a new session, in `DIR` (the current folder by default), running `COMMAND` or your shell, and prints its id. From a terminal, and without `-d`, it then attaches. With no server running it starts `boltty-server`, never a window. `--title` goes with `-s` and needs `session_names` set to `title_and_handle`. `--size 200x50` makes it 200 columns wide and 50 rows high until a window or a terminal shows it, 80x24 without it; each side is 1 to 1000, with at most 250000 cells |
| `has NAME` | Exits 0 when the session exists, 1 when it does not. Never starts a server |
| `ls [--json]` | Prints the sessions, one name per line (an unnamed session as `(ID) TITLE`), or the server's JSON with `--json`: for each session `tab_id`, `name`, `attached` (how many terminals `attach` or `connect` show it in), `program` and `cwd` (the program in the foreground of its focused pane and its folder, null when none runs), `log_folder` (null while nothing is logged) and `values`. Inside one of the server's own panes it has `tab_id` and `name` only. With no server it prints nothing and exits 0 |
| `value NAME KEY [VALUE]` | Prints the value the session keeps under KEY, or keeps VALUE there and prints nothing. `value NAME KEY ""` takes it away; put `--` before a VALUE that starts with `-`. Exit 1 when there is none. See [Values](sessions.md#values-on-a-session) |
| `rename OLD NEW` | Renames a session |
| `kill NAME` | Ends every pane of the session |
| `detach NAME` | Detaches every window showing the session. The shells keep running |
| `send NAME [--text TEXT] [--keys KEY...]` | Types into the session's focused pane. One of `--text` and `--keys` is needed. During an update of the server it waits, and types once the new build is there; from inside a pane it exits 1 then |
| `capture NAME [--history N] [--json]` | Prints the session's screen as the window shows it, masked, after `N` lines of history (0 to 100000). `--json` prints `{"history": [...], "screen": [...]}` |
| `wait NAME (--exit | --input) [--timeout S]` | Waits until the pane's command ends and prints its exit code (`signal N` when a signal ended it), or until the program waits for input. `--timeout` takes 1 to 3600 seconds (default 30) and ends with `timed out` and exit 1 |
| `close PANE` | Closes a pane by its id. Inside a pane it closes another pane of its session, with the rights `access` gives |
| `switch NAME` | Inside a pane, shows the session in that pane's window. From a terminal it exits 2: use `attach` |
| `access` | Inside a pane, asks the window for rights over the pane's session and prints `granted` (exit 0) or `refused` (exit 1). From a terminal it exits 2: the owner has the rights already |

Key names for `send --keys`: Enter, Tab, Escape, Backspace, Space, Up, Down, Left, Right, Home, End, PageUp, PageDown,
Insert, Delete, BTab (Shift+Tab), F1 to F12, C-a to C-z, C-Space, C-\, C-] and M- with one character (Alt). An unknown key
exits 2 with `unknown key KEY`.

### run

`run` runs a command in a runner session and waits for it, as a script would run it itself: the command's output,
masked, on standard output, and its exit status as `run`'s own (128 + N when signal N ended it). A runner session is a
session whose pane has no shell: each run is that pane's program in turn, so `attach SESSION` or a window can watch it.

```text
boltty-cli run SESSION [--new [--size WxH]] [--tty] [-c DIR] [-t SECONDS] [--no-wait] -- COMMAND [ARG...]
boltty-cli run SESSION [--new [--size WxH]] [--tty] [-c DIR] [-t SECONDS] [--no-wait] -
boltty-cli run --result SESSION [ID]
```

- `-- COMMAND [ARG...]` runs COMMAND as it is, with no shell. `-` reads a script from standard input (at most 1 MiB)
  and runs it with `bash -c`, with no keyboard: the script's standard input is `/dev/null`.
- `--new` makes SESSION a runner session first when there is no session of that name. `run` on a session that is not
  a runner, such as one with your shell, is refused with `SESSION is a shell session; run needs a runner session
  (boltty-cli run SESSION --new makes one)` and exit 2; that shell is never touched.
- `--size WxH` goes with `--new`: the session it makes is W columns wide and H rows high, 80x24 without it (each 1 to
  1000, at most 250000 cells), until a window or a terminal shows it. A session that exists already keeps its size and
  the command runs, so a script can pass the same line every time. `--size` without `--new` exits 2.
- It runs in DIR, the current folder by default, and passes on only `PATH`, `HOME` and `LANG` from your environment;
  the server's panes add `BOLTTY_SOCKET`, `BOLTTY_INSTANCE` and `TERM`.
- A run has no keyboard, so nothing in it may wait in a pager: it gets `TERM=dumb`, and `PAGER`, `GIT_PAGER`,
  `MANPAGER`, `SYSTEMD_PAGER` and `GH_PAGER` set to `cat`. `git log` and `man` then print everything and return, and
  programs that colour only on a terminal they know print plain text. `--tty` keeps the full terminal instead
  (`TERM=xterm-256color` and no pager variables), for a program that needs one; a pager in it then waits for keys
  that never come.
- Runs in one session wait their turn, in the order they came. Runs in different sessions do not wait for each other.
- An update of the server ([update-server](#update-server)) does not disturb a run: `run` connects again by itself, for up
  to 10 seconds, and goes on waiting. A `run` that comes while an update is on its way starts on the new build. When the
  server ends instead, `run` prints `the session server went away; whether the command ended is not known` and exits 1;
  it never starts the command a second time.
- At most 256 runs wait in one session, and their words may take 16 MiB together. One more is refused, with nothing
  queued, and exits 1.
- `-t SECONDS` (1 to 86400) stops waiting after that long: it prints `[still running after S s; last line: TEXT;
  boltty-cli run --result SESSION]` and exits 124, and the command goes on. TEXT is the last line the run has printed
  so far, as a terminal would show it (escape sequences left out, at most 200 characters); a run that has printed
  nothing yet gets `[still running after S s; boltty-cli run --result SESSION]`. `--no-wait` queues the run and exits 0 at once.
- With `--no-wait`, and when `-t` gives up, the run's id is the one line on standard error, so a script can keep it:
  `id=$(boltty-cli run build --no-wait -- make 2>&1)`. `--result SESSION ID` waits for that run and prints its output and
  status as if `run` had waited, by the name the session has now. `--result SESSION` does the same for the session's latest run. The server keeps the last 16 runs of a
  session, also through an update, until it is stopped; an id it does not have prints `no run ID in session SESSION` and exits 1.
- At most 8 MiB of output is printed. Past that, the last line is `[output cut at 8 MiB; the whole of it is in
  FILE]`, the run's log, when the server logs (see [Logs](sessions.md#logs)).
- A line end the pane's terminal wrote as CR LF comes out as the LF the program wrote.

Exit status: the command's own; 124 on `-t`; 1 when the session does not exist (`no session named SESSION`), has no
run (`no run in session SESSION`), the run could not start or the server went away; 2 for bad use, a script over 1 MiB, or a session that
is not a runner. `run` needs the session server's owner: from inside a pane it exits 1 with `permission_denied`.

### Which server

Every command that talks to a session server takes `--instance NAME`, before or after its own word (`boltty-cli --instance agents ls` and `boltty-cli ls --instance agents` are the same). The server is:

1. the one at `--socket PATH`, when that is given,
2. else instance NAME, at `instance-NAME.sock` beside the default socket (`main` is the default socket itself),
3. else the one named by `BOLTTY_SOCKET` when that is set and not empty (the session server sets it for every program it starts in a pane),
4. else `main`.

`--socket` and `--instance` together print `boltty-cli: give --socket or --instance, not both` and exit 2. A name has 1 to 32 lower-case letters, digits and `-`, and starts with a letter; any other prints `boltty-cli: an instance name has 1 to 32 lower-case letters, digits and '-', and starts with a letter` and exits 2, before any file is read. A name other than `main` that the config does not list prints a line that names `boltty-cli instance new NAME` and exits 1; no server is started. `BOLTTY_INSTANCE`, which the server sets in its panes too, is for scripts and prompts to read; no command takes it as an input.

`history --instance NAME` lists, searches and exports only that instance's commands. `connect HOST --instance NAME` reaches instance NAME on the host: the name is checked here before `ssh` runs, and the far side runs `boltty-server --stdio --lanes --instance NAME`.

### instance

`instance` lists and changes the session server instances: `main`, and up to 15 more, listed under `<instances>` in the config ([Config](config.md#server-instances)).

| Command | What it does | Exit |
| --- | --- | --- |
| `list` | One line per instance, `main` first and the others by name: `NAME  PROFILE  running pid N, M panes` (`1 pane`), or `NAME  PROFILE  stopped`. `--json` prints an array of objects with `name`, `profile`, `running`, `pid`, `panes`, `version`, `installed_version`, `uptime_secs`, `enabled` and `socket_error` | 0 |
| `new NAME` | Lists a new instance in the config, Light unless `--profile full` is given. It does not start | 0, or 1 for a name already listed (the line names it) and past 16 instances (`at most 16 instances`) |
| `remove NAME` | Takes it out of the config and deletes its restore folder and AI conversations. Its logs stay. A server running without panes is stopped first | 0, or 1 for `main` (`main cannot be removed`) and while it runs with panes (`stop it first: boltty-cli --instance NAME server stop`) |
| `profile NAME full\|light` | Writes the profile. A running server that can switch does so now; otherwise it applies at its next start, and the line says so | 0, or 2 for another profile name |
| `enable NAME`, `disable NAME` | Whether its user unit (`boltty-server.service` for `main`, `boltty-server@NAME.service` for the others) starts with your login | 0, or 1 without a systemd user manager |

### windows

`windows` lists the session server's windows and moves tabs between them. A window is a group of tabs that one Boltty window shows; a closed window keeps its tabs and their shells running until it is opened again or ended.

| Command | What it does | Exit |
| --- | --- | --- |
| `windows` | One row per window, open ones first, then closed ones, the last closed first: `ID  STATE  TITLE  N tabs` (`1 tab`), in aligned columns. Nothing when there are none. `--json` prints the server's `windows_list` answer | 0 |
| `windows move SESSION ID` | Moves the session's tab, with its splits and programs, to open window ID; `new` instead of an id makes a new window for it, which waits 10 seconds for a window to open on it and is closed after that | 0, or 1 when the window is closed or unknown |
| `windows merge ID` | Every other open window's tabs join window ID, the windows used last first | 0 |
| `windows end ID` | Ends the shells of closed window ID and removes it. It does not ask | 0, or 1 when the window is open |

`new --window ID` opens the new session in open window ID; a closed one is refused with exit 1 before anything starts. A window id has 1 to 64 printable ASCII characters, no space and no `/`; another prints one `boltty-cli: ` line and exits 2. Every other error is one `boltty-cli: ` line and exit 1.

### server

`server` talks to the session server. `status`, `start`, `stop`, `restart` and `reset` are the commands. Without one it prints `boltty-cli server: say what to do` and the usage, and exits 2.

The server is chosen as [Which server](#which-server) says.

| Command | What it does | Exit |
| --- | --- | --- |
| `status` | Prints `Session server version VERSION, pid PID, N pane.` or `N panes.` | 0, or 3 when none is running |
| `start` | Starts the server when none runs, the way a window does, and prints `Session server started (version VERSION).`; when one runs it prints `The session server is already running.` | 0 |
| `stop` | Asks the running server to stop. Every pane ends at once. Waits until the socket is gone and the process has ended. Only the server's owner may stop it, the same check as every owner request, so a program inside one of the server's panes cannot. When the server runs as the user unit, this runs `systemctl --user stop boltty-server.service` instead | 0 |
| `restart` | Hands the running server over to the installed build in its own process, as `update-server` does: the same pid, and every shell, screen and permission kept. Prints `Session server restarted (version VERSION). N shells kept running.` (`1 shell kept running.`). Refused, it changes nothing and exits 1: while a coding agent runs in Blocks view it prints the reason and `To end the shells and start afresh: boltty-cli server reset`; with `keep_shells_on_upgrade` off it says how many shells would end and `To go ahead: boltty-cli server restart --end-shells`; while commands started by `run` go on a server from before 2.7 it names `--drop-runs` (see [update-server](#update-server)). With `--end-shells` it resets. A server from before 2.1 cannot keep its shells, and `restart` says so | 0, or 1 when refused |
| `reset` | Stops it as `stop` does, then starts a new one: every shell ends, and the restore brings back what it can. When the server runs as the user unit, this runs `systemctl --user restart` of the unit. Otherwise it starts a new server the way a window does. Prints `Session server reset (version VERSION). Its shells were ended.` | 0 |

When none is running, `status` and `stop` print `No session server is running.` `stop` still exits 0. `status` exits 3. `restart` and `reset` start one, and `restart` then prints `Session server started (version VERSION).` A stop that finds a server prints `Session server stopped.`

When the server runs as the user unit, `status` adds a line: `Run by boltty-server.service.`

A bad argument prints `boltty-cli server: ...` and the usage, and exits 2. A failure prints `boltty-cli server: ...` and exits 1.

The window's palette and app menu ask before they restart or stop, while the server has panes. This command does not ask.

### history

`history` reads and edits the saved history file. No server is needed. The file is `$XDG_DATA_HOME/boltty/history.sqlite3`, or `~/.local/share/boltty/history.sqlite3` when `XDG_DATA_HOME` is unset or empty. If neither `XDG_DATA_HOME` nor `HOME` gives an absolute data directory, it prints `no data directory: set XDG_DATA_HOME or HOME` and exits 1.

```text
boltty-cli history path
boltty-cli history [list] [--limit N] [--json]
boltty-cli history search TEXT [--limit N] [--json]
boltty-cli history show ID
boltty-cli history export [--format json|csv|markdown] [--output FILE]
boltty-cli history delete ID...
boltty-cli history clear [--before YYYY-MM-DD]
boltty-cli history --help
boltty-cli history -h
boltty-cli history help
```

With no subcommand, or when the first argument starts with `--` and is not `--help`, it lists. `--help`, `-h` and `help` print the usage on standard output and exit 0. The first line is `usage: boltty-cli history path`.

| Command | What it prints | Exit |
| --- | --- | --- |
| `path` | The history file path, and nothing else | 0, or 2 if an extra argument is given |
| `list` | A table, or JSON with `--json`. At most `--limit` rows. The default limit is 50. The limit must be a positive integer | 0 |
| `search` | The same, for commands matching the TEXT that follows. TEXT is required | 0 |
| `show` | One command, the ID that follows | 0, or 1 if that id is not there |
| `export` | Every saved command. `--format` is `json` (the default), `csv` or `markdown`. Without `--output`, it prints to standard output. With `--output`, it writes that file for you only (mode 0600) | 0 |
| `delete` | `Deleted N of M commands.` on stderr. At least one id follows | 0 |
| `clear` | `Deleted N commands.` on stderr. `--before` and a `YYYY-MM-DD` date keep commands from that UTC midnight onward | 0 |

A bad argument prints `boltty-cli history: ...` and the usage, and exits 2. A file error prints `boltty-cli history: ...` and exits 1. An id must be a positive integer. A date must be `YYYY-MM-DD`.

The table columns are ID, STARTED, EXIT, BY and COMMAND. STARTED is UTC. EXIT is the exit code, `interrupted` when the command did not finish, or `-` when there is no code. The command column is the first line, and it is cut after 79 characters.

`show` prints the id, the session, the time in UTC, who ran it, the exit, the duration, the folder, the command line, and the output. `(output truncated)` when the saved output was cut.

JSON and the CSV header use these fields, in order: `id`, `session_id`, `started_at`, `cwd`, `actor`, `command`, `exit_code`, `duration_ms`, `complete`, `output`, `output_truncated`, `instance`. `started_at` is Unix milliseconds. `instance` is the session server instance that ran it; commands saved before 2.5 read as `main`.

### agent

`agent` starts an agent tool from your config in a new pane of the running Boltty. Run it from outside Boltty's panes. Inside a pane it cannot take owner access.

```text
boltty-cli agent [--socket PATH] [--config PATH] [--tab] NAME [DIR]
boltty-cli agent [--config PATH] --list
boltty-cli agent --help
boltty-cli agent -h
```

`--list` prints one line per tool, in config order: name, command, and `found` or `not installed`, separated by tabs. It takes no other arguments.

`NAME` is the agent's name in the config. `DIR` is optional. Without it, the current directory is used. The directory must exist and be a folder. Without `--tab`, the new pane is placed to the right. With `--tab`, it is its own tab. The tool's command is typed into that pane's shell.

If no Boltty is running on the default socket, this starts a window and waits up to 15 seconds. `--socket` does not start a window: if nothing is listening there, it exits 1. A tool whose program is not on `PATH` exits 1.

AI features off prints `agents are off (AI features are turned off)` and exits 2. A bad argument prints `boltty-cli agent: ...` and the usage, and exits 2. Other failures print `boltty-cli agent: ...` and exit 1. When it cannot take owner access it says to run `boltty-cli agent` from outside Boltty's panes, or to press `Ctrl+Shift+G` in the window. `--help` and `-h` print the usage and exit 0.

### edit

`edit` opens a file in this terminal:

```text
boltty-cli edit FILE[:LINE[:COL]] [--review FILE]
```

Opens FILE in the text editor. No display server is needed. `:LINE` and `:LINE:COL` put the cursor there (line and column start at 1). A final `:digits` is read as a line number. Anything else is part of the path.

`--review` names a JSON file with a `hunks` array. Each hunk has `start`, `end` and `replacement`. Those ranges are proposed as review hunks. Keys are on the [shortcuts](shortcuts.md#text-mode-editor) page.

A bad argument prints `usage: boltty-cli edit FILE[:LINE[:COL]] [--review FILE]` as `boltty-cli: ...` and exits 1. A missing file or a bad review file exits 1 the same way. There is no separate usage exit code.

### mcp

```text
boltty-cli mcp [--socket PATH] [--config PATH] [--post-ai]
```

`mcp` may sit before or after its flags. An agent-only MCP adapter on standard input and output. It connects to the session server on the socket (the default, or `--socket`), and starts that server when the socket is missing or stale. It does not open a window. With AI features off it refuses before it reads any input, and exits 2 with `agents are off (AI features are turned off)`.

Each line is one JSON-RPC 2.0 message. A frame over 1 MiB is an error. Notifications get no reply. The protocol version it reports is `2024-11-05`. `initialize` must come before other requests. `ping` is empty. `tools/list` and `tools/call` are the other methods. The server name it reports is `boltty`, and the version is the package version.

The tools, and what the server says they do:

| Tool | Required arguments | What it does |
| --- | --- | --- |
| `open_tab` | none | Create a terminal. Agent access defaults to false. Optional `rows` and `cols` (1 to 1000) and `allow_agent` |
| `run` | `tab_id`, `argv`, `cwd` | Run an explicit argument list in an allowed terminal, without shell interpolation. `argv` has at least one string |
| `wait` | `tab_id`, `command_id`, `timeout_ms` | Wait for the command to finish draining, at most 30 seconds. `timeout_ms` is 0 to 30000 |
| `get_output` | `tab_id`, `command_id`, `offset`, `limit`, `encoding` | Read masked output by original byte offset. `limit` is 1 to 65536. `encoding` is `utf8` or `base64` |
| `list_blocks` | `tab_id`, `limit` | Page masked command blocks. `limit` is 1 to 64. Optional `command_id` and `after` |
| `list_tabs` | none | List only terminals the agent is allowed to use |
| `close_tab` | `tab_id` | Close an allowed terminal and terminate its processes |
| `input_state` | `tab_id` | Query observed input-wait state |
| `wait_input` | `tab_id`, `timeout_ms` | Wait for input readiness, at most 30 seconds |
| `screen` | `tab_id` | Read masked screen text and paged history. Optional `history_offset` and `history_limit` (1 to 64) |
| `send_key` | `tab_id`, `key` | Send a named key in the terminal's current modes. `key` is one of `Enter`, `Ctrl-C`, `Up`, `Down`, `Left`, `Right`, `Escape`, `Tab`, `Backspace`, `Home`, `End`, `Delete`, `PageUp`, `PageDown` |
| `paste` | `tab_id`, `text` | Paste UTF-8 text, at most 64 KiB, bracketed when the program has asked for that |
| `events` | `after` | Replay or long-poll masked events the agent is allowed to see. Optional `limit` (1 to 128), `timeout_ms` (0 to 30000) and `tab_id` |

A tool error comes back as text, with `isError` true. The message is `Agent operation failed`. Socket error text is not copied into the reply.

### hook ask

`hook` with `ask` is what an agent runs when it has a permission hook but no Agent Client Protocol. It shows the question on that pane and prints one word and a newline. It never types into the pane. It exits 0 for every outcome, including a bad argument.

```text
boltty-cli hook ask --pane TAB_ID --text QUESTION [--options LIST] [--timeout SECONDS]
```

| Flag | Meaning |
| --- | --- |
| `--pane` | Required. The pane id the question belongs to |
| `--text` | Required. The question |
| `--options` | Comma-separated options, lower-cased and trimmed. The default is `yes,no` |
| `--timeout` | Seconds to wait, a whole number from 1 to 600. The default is 60 |

It prints `allow` after a click on yes or allow, `deny` after a click on no or deny, and `ask` for everything else: no click before the timeout, another option, AI features off, no session server, or a refusal. `ask` leaves the question to the agent's own menu. It never prints `allow` without a click. The reason for `ask` goes to stderr, as `boltty-cli hook: ...`.

The server is the one named by `BOLTTY_SOCKET` when that is set and not empty, otherwise the default socket.

Anything other than `hook ask` prints the usage to stderr and then prints `ask`.

### +logo

`+logo` draws Boltty's logo in the terminal and does not open a window. On a first run the window asks for the logo. The session server starts that tab: it runs the `boltty-cli` beside it as `+logo` `--then` and the shell's own command, so the logo is ordinary output above the first prompt. A server that has no `boltty-cli` beside it starts the shell with no logo.

| Flag | Meaning |
| --- | --- |
| `--config` | Read Animations from this config file. Without it, the usual config file is used. If that cannot be read, animations stay on |
| `--then` | After the logo, replace this process with the program that follows. `--then` must name a program. The rest of the line is that program's arguments, and need not be UTF-8 |

The 40-column logo shows when the terminal has at least 40 columns and 20 rows. Otherwise the 20-column logo shows when there are at least 20 columns. Otherwise nothing is drawn. One empty line goes before and after it. A pipe or a file has no size, so it gets the large drawing.

On a terminal the logo plays once, in 2.6 seconds, and ends on the still picture. A key ends the sequence at once and stays queued for whatever reads next. Ctrl+C and a size change end it the same way. With Animations off, the still picture shows at once. With `NO_COLOR` set to a non-empty value, or when the output is not a terminal, the plain characters are printed and nothing moves.

Colours come from the terminal's own palette: the bolt's upper arm in bright yellow, the rest of the bolt in yellow, the tile in bright black, and the cursor in the text colour. The session server tells a pane which appearance to use with `BOLTTY_APPEARANCE`.

A bad argument prints `boltty-cli +logo: ...` and exits 2. If `--then` cannot start its program, the message names the program and the error, and the exit code is 127. With no `--then`, success is 0.

### import-colors

`import-colors` writes the colours into the config file:

```text
boltty-cli import-colors [--config PATH] FILE
```

Reads another terminal's colour file and saves it as `terminal_colors` in the config file. A running window picks that up as it does a hand edit. The file is also kept next to the config so Settings lists it with the built-in schemes.

Formats: iTerm2, Windows Terminal, Alacritty, Kitty, Ghostty, WezTerm, Konsole, Xresources, Ptyxis.

Without `--config`, the usual config file is used. If there is no path (no home, and no `--config`), it exits 1. A bad file or a write error prints `boltty-cli import-colors: ...` and exits 1. A bad argument prints the usage and exits 2. Success prints the scheme name and the config path, and exits 0. If the colours were saved but could not be kept in the scheme list, it says so and still exits 0.

### terminal-colors

`terminal-colors` takes one subcommand, `import`, and a palette file:

```text
boltty-cli terminal-colors import FILE.palette
```

Reads a Ptyxis palette's `[Dark]` section and prints it as pretty JSON for `terminal_colors`. It does not write the config file. Success exits 0. A bad file prints `boltty-cli terminal-colors: PATH: ...` and exits 1. Any other arguments print `boltty-cli terminal-colors import FILE.palette: print a Ptyxis palette's [Dark] colours as "terminal_colors" JSON` and exit 2.

## boltty-server

```text
boltty-server [--server] [--socket PATH | --instance NAME] [--config PATH] [--post-ai]
boltty-server --stdio [--lanes] [--socket PATH | --instance NAME] [--config PATH] [--post-ai]
boltty-server --version
boltty-server -V
boltty-server --help
boltty-server -h
```

With no flag it runs the session server and does not open a window. `--server` is the same. `--headless` is accepted as another name for `--server`. `--stdio` joins this program's input and output to the server at the socket, and starts one when none is running.

| Flag | Meaning |
| --- | --- |
| `--socket` | Listen at this path. Its parent directory must be private and owned by you |
| `--instance` | Serve instance NAME at `instance-NAME.sock` beside the default socket, with its own settings from the config (`main` is the default socket). Without `--socket` or `--instance` it serves `main`, never the `BOLTTY_SOCKET` of a pane it is started from |
| `--config` | Read this config file |
| `--post-ai` | Start with AI features off for this run |
| `--stdio` | Bridge standard input and output to the server |
| `--lanes` | With `--stdio`: multiplex connections as lanes over one stream (used by `boltty-cli connect` and `boltty --connect`) |
| `--server` | Run the server. This is also what a bare `boltty-server` does |
| `--headless` | The same as `--server` |
| `--version` | Print `boltty-server` and the build version, and exit 0. `-V` is the same |
| `--help` | Print the usage on standard output and exit 0. The first line is `usage:`. `-h` is the same |

An unknown argument prints `boltty-server: unknown argument: ...` and exits 2. A flag that needs a value and has none prints the usage and exits 2. A server that fails prints `boltty-server: ...` and exits 1. A server that runs and later stops exits 0.

The Arch packages install a systemd user unit, `boltty-server.service`, switched off. `systemctl --user enable --now boltty-server` turns it on. Stopping the unit ends the server alone: its panes end with it. Instance NAME has the template unit `boltty-server@NAME.service` (`boltty-cli instance enable NAME`); `main` runs only as `boltty-server.service`, and `boltty-server@main.service` stops at once with `main runs as boltty-server.service`. `systemctl --user reload` of either unit runs `update-server`, which keeps the shells.

## Where the files are

| What | Path |
| --- | --- |
| Config | `$XDG_CONFIG_HOME/boltty/config.xml`, or `~/.config/boltty/config.xml` |
| Session socket | `$XDG_RUNTIME_DIR/boltty/server.sock`, or `/run/user/UID/boltty/server.sock` when `XDG_RUNTIME_DIR` is unset; instance NAME's is `instance-NAME.sock` beside it |
| AI conversations | `$XDG_STATE_HOME/boltty/ai/` for `main`, `ai/NAME/` for instance NAME |
| Saved history | `$XDG_DATA_HOME/boltty/history.sqlite3`, or `~/.local/share/boltty/history.sqlite3` |

`BOLTTY_SOCKET`, when set, is the socket a program in a pane should use. The session server sets it for those programs, and `BOLTTY_INSTANCE` to its instance's name.

<!-- sources: crates/boltty-client/src/instance.rs, crates/boltty-client/src/servers.rs, crates/boltty-cli/src/instance_cli.rs, crates/boltty/src/main.rs (parse_arguments, main), crates/boltty-cli/src/main.rs, crates/boltty-cli/src/logo.rs, crates/boltty-cli/src/hook.rs, crates/boltty-cli/src/history_cli.rs, crates/boltty-cli/src/agent_cli.rs, crates/boltty-client/src/agent_launch.rs, crates/boltty-cli/src/tui.rs, crates/boltty-cli/src/mcp.rs, crates/boltty-cli/src/server_command.rs, crates/boltty-cli/src/update_command.rs, crates/boltty-cli/src/sessions.rs, crates/boltty-cli/src/sessions_pane.rs, crates/boltty-cli/src/attach.rs, crates/boltty-cli/src/colours.rs, crates/boltty-server/src/main.rs, crates/boltty-client/src/programs.rs, crates/boltty-client/src/session.rs, crates/boltty-client/src/lifecycle.rs, crates/boltty-client/build.rs, crates/boltty-core/src/platform/linux.rs (default_socket, history_path), crates/boltty-state/src/platform.rs (settings_path), crates/boltty-state/src/config.rs (StartupOverrides, import_ptyxis_palette), crates/boltty-core/src/lib.rs (POST_AI_REASON), crates/boltty-core/src/history.rs (ROW_KEYS), packaging/linux/boltty-server.service, packaging/linux/boltty-server.1, crates/boltty-cli/src/connect.rs, crates/boltty-core/src/engine.rs, crates/boltty-core/src/shell.rs, crates/boltty-server/src/lib.rs -->
