#!/usr/bin/env python3
"""Sessions gate, phase 1 of replacing tmux: names, per-client state, limits (designs/gates-sessions-p1.md).

Usage: gate_sessions_p1.py [--app WINDOW] [--server SERVER] [--old-window PATH] [--fault NAME] [--only N1,S11] [--keep]

Every run is on private servers, sockets and HOME folders under the run's temporary folder (TMPDIR, which the gate
environment sets to a short temporary folder), under the window-gate lock; nothing touches the user's own server or tmux. The
window program (--app, else $BOLTTY_BIN, else target/release/boltty) and the server program (--server,
else the window program) are copied side by side first. Server-only checks run a headless server (`boltty-server
--socket`, or `--server --socket` on a window program); window checks run windows on Xvfb through
window-chrome/pane_gate_kit.py, a second window on the same server where a check needs two clients. A pane's program
talks to its server through ~/client.py, which the gate writes: it connects to $BOLTTY_SOCKET (the server sets it for
every program it starts) and writes each reply as one JSON line.

The contract read here (fixed 2026-12-01):
  owner v3   tab_rename {tab_id, name}: a name another tab has is refused, code "conflict", message "Another session
             has that name"; bidi overrides (U+202A to U+202E, U+2066 to U+2069) are dropped like control characters.
  owner v3   session_new {name | handle and title, cwd?, argv?} -> {tab_id}; a name the rules would change or reject
             is refused (invalid_request or conflict) and nothing starts.
  owner v3   session_get {name} -> {tab_id}, exact (an id works too); else not_found "no session named NAME".
  v3 / v1    session_list -> {sessions: [{tab_id, name, title?}]} in tab order; v1 is a pane's program's form.
  owner v3   session_detach_others {tab_id}; hello carries client_view; workspace_get's active is the asking client's.
  limits     refused with code resource_limit, message "max_terminals is N; close a terminal or raise max_terminals".
Added 2026-12-05 (N6 reads each window's own view):
  v3         hello {client}: 1 to 64 printable ASCII characters, else invalid_request "client must be 1 to 64
             printable ASCII characters"; a second client on one connection: invalid_request "the connection already
             has a client"; from a program that is not the owner a well-formed client is ignored. Connections naming
             no client share one legacy view.
  owner v3   workspace replies: groups[i].clients (other clients showing it), top-level "detached" (tab ids detached
             for the asker, [] when none); session_show {tab_id} (Show here); session_detach_others under
             detached_window "never": invalid_request 'detached_window is "never"'.
  record     a "session-client" line with field "client", the id the window sends.
  config     errors, exact: "max_terminals must be an integer between 8 and 256", "scrollback_lines must be an integer
             between 0 and 100000", 'session_list must be "named" or "all"', 'session_names must be "title", "plain"
             or "title_and_handle"', 'shared_pane_size must be "latest", "smallest" or "largest"', 'detached_window
             must be "cover" or "never"', "session_menu_entries must be a boolean".
  record     pane gains "grid" [rows, cols] (what this window would give the pane) and "size" [rows, cols];
             pane-size-note (one per pane drawn at a size not its own) with text, rows, cols; detached-cover (one per
             detached session) with text, and a "Show here" button in group "detached"; side-tab-row gains "clients"
             (other windows showing that tab).
  settings   page "Sessions" between Terminal and Editor: session_list (named | all), session_names (title |
             plain | title_and_handle), shared_pane_size (latest | smallest | largest), max_terminals (128, 8 to
             256), detached_window (cover | never), session_menu_entries (true | false); on Terminal:
             scrollback_lines (10000, 0 to 100000).

Checks, expected results fixed before the build:
Setup (must PASS on every build, older ones too; a failure means the gate cannot judge the build):
  F1 a headless server starts; the owner authenticates; open_tab gives a tab whose bash answers `echo ok`
  F2 a program in a pane (~/client.py) connects as an agent and gets v1 list_tabs
  F3 a window draws one side tab row; a second window on the same server draws its own record
  F4 a known key with a bad value (`columns` = -1) shows a config error naming the key
Names, clients, limits:
  N1  session_new alpha, beta, "build 2": session_list names exactly those, in that order; three side tab rows show
      them
  N2  a second alpha, and tab_rename of beta to alpha: both conflict "Another session has that name"; session_list
      byte for byte as before; list_tabs count unchanged
  N3  session_new with "", 65 a's, "a\\nb", "a\\0b", ESC]0;X BEL, ESC[2J, "a\\u202eb", " alpha ": each
      invalid_request, no tab, list unchanged. tab_rename with the same values saves the cleaned name ("ab",
      "alpha", none for empty), never the character
  N4  names "$(touch M)", "a;touch M", "../../x", "-rf", "%s%n": created and listed byte for byte; 2 s later no file M
      under the run's folder, no new file outside the server's state folder; closing session_get("-rf")'s tab ends
      only it
  N5  build and build2: session_get of "buil", "BUILD", "build ", "bu*": not_found "no session named <it>"; both
      shells keep their pids; a raw reader in each gets no byte
  N6  windows A and B on one server: A shows alpha, B beta; 3 s later each still its own; A switches to "build 2": B
      still beta. workspace_get over a gate connection that sent hello {client: A's record id} says A's tab, with
      B's id B's
  N7  A and B of different cell sizes on one pane: type in A, then B, then A: within 1 s of each key the program's
      size follows the typer's grid, the other window has a pane-size-note with the typer's rows and cols and the
      typer none; a click without typing leaves the size
  N8  A and B show alpha; B's side tab menu "Detach other clients": A has a detached-cover for alpha with Show here
      within 1 s; the shell's pid unchanged; A's workspace "detached" is [alpha]; B's row says 0 other clients; Show
      here gives A alpha back
  N9  alpha counts every 50 ms; all windows closed 10 s; a new window: same pid, the numbers whole and in order;
      after a server restart with restore_layout on, session_list names alpha, beta, "build 2" again
  N10 max_terminals 8: the 9th terminal is resource_limit "max_terminals is 8; close a terminal or raise
      max_terminals"; then 128 terminals with two windows:
      all open, no connection refused, workspace_get within 1 s
  N11 scrollback_lines 50000 (lines above the screen, as tmux counts): `seq 1 60000` leaves exactly 50000 history
      lines, all numbers; history and screen hold every number from 60001 - 50000 - (numbers on the screen) to
      60000; 0: no number in history
  N12 128 idle terminals: server CPU at most 3.8 ticks/s over 60 s and RSS at most 324,016 KiB; then 10,000 lines of
      200 columns in each: the RSS is printed as a measurement, no limit
  N13 the window of the last 2.0 release (v2.0.2, --old-window) against this server: it draws, types, splits and
      renames
  N14 hello client "", 65 a's, "a b", "a\x01b", "é": each invalid_request with the form text; "gate-1" twice ok,
      then "gate-2": "the connection already has a client"; from a pane's program "pane-1" ok, "a b" the form text
Settings:
  S0  for each new key: default shown and no Reset; another value writes exactly that key; Reset removes it; Reset
      page to defaults on Sessions removes all of them and leaves the agent list; out-of-range values are config errors
      whose notice holds the exact config text
  S11 session_list named then all: owner [alpha] then [alpha, <id> with title]; from a pane no title in either
  S13 session_names plain: "build 2" and "é" refused, "build-2" and "a.b_c" created, an old "build 2" still found
  S14 title_and_handle: two "api" titles with handles a1, a2; a second a1 conflict; session_get api not_found;
      session_get a1 the first; switching from title: "work" is a handle, "build 2" found by id only and Settings says
      "1 session has no handle"; back to title with two "api": not_found
  S16 shared_pane_size smallest then largest, windows 200x20 and 80x50 cells: 20x80, then 50x200; one window closed:
      the other's grid
  S17 max_terminals 8, 256 (256 terminals in two windows); 7 and 257 config errors; 128 to 8 with 12 open: 12 live,
      the 13th refused
  S18 scrollback_lines 100000 (`seq 1 120000`: exactly 100000 history lines, first 120001 - 100000 - (numbers on
      the screen)); an open terminal keeps its 10000
  S20 detached_window never: "Detach other clients" greyed with its reason; session_detach_others invalid_request
      'detached_window is "never"'; both windows keep alpha
  S21 session_menu_entries on: the side tab menu has "Copy attach command" (clipboard `boltty-cli attach alpha`) and
      "Detach other clients"; off: neither, the rest of the menu as before
Attacks and floods:
  X1  the account boltty-gate (sudo -n -u) connects: through the private folder, and through a hard link to the socket
      (mode 777) in a folder every user may enter: unreachable or closed, nothing answered ("MANUAL X1: no second
      account" when this machine has none; never a PASS without the account)
  X3  200 connections at once from a pane: at most 32 served; owner workspace_get and session_list within 1 s
  X4  from a pane: a 2 MiB line, half a line held 10 s, broken JSON, a 1 MiB session name: closed or an error; the
      server and others answer; no session made
  X5  10 s of session_list and list_tabs from a pane: every owner input's echo within 20 ms; server RSS within
      16 MiB of the start
  X8  every file of these runs: the owner token appears nowhere

Planted faults (BOLTTY_CONTROL_FAULT for the window, the same variable read by the server), each with the checks that
must FAIL; all others PASS on a finished build:
  name-not-unique N2            name-keeps-bidi N3             create-cleans-name N3       name-prefix-lookup N5
  shared-view N6                size-first-client N7           detach-ends-shell N8        terminals-fixed-64 N10
  connections-fixed S17         scrollback-fixed N11           pane-gets-titles S11        pane-unbounded X3
  token-in-log X8
  session-setting-ignored N10 N11 S11 S13 S14 S16 S17 S18 S20 S21

On v2.0.0-dev.45 and 2.0.x (no sessions yet): F1 to F4 PASS, every other check FAILs or, for X1, prints MANUAL; no
line says
HARNESS ERROR.

Prints "PASS Xn name", "FAIL Xn name: why" or "MANUAL Xn: why" per check, then "gate-sessions-p1: PASS" (exit 0) or
"gate-sessions-p1: FAIL ..." (exit 1). A MANUAL line is not a pass: with one, the gate prints FAIL unless --manual-ok.
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import copy
import io
import itertools
import json
import os
import pwd
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
import boltty_config_xml
from boltty_gate_app import pin_binaries
from pane_gate_kit import (
    Conn,
    Expect,
    PaneWindow,
    Suite,
    need,
    shown,
    take_lock,
    until,
    wait,
)

# ---------------------------------------------------------------- fixed values

CONFLICT = "Another session has that name"
# Exact texts fixed before the build (2026-12-05).
CLIENT_FORM = "client must be 1 to 64 printable ASCII characters"
CLIENT_TAKEN = "the connection already has a client"
CONFIG_TEXTS = {
    "max_terminals": "max_terminals must be an integer between 8 and 256",
    "scrollback_lines": "scrollback_lines must be an integer between 0 and 100000",
    "session_list": 'session_list must be "named" or "all"',
    "session_names": 'session_names must be "title", "plain" or "title_and_handle"',
    "shared_pane_size": 'shared_pane_size must be "latest", "smallest" or "largest"',
    "detached_window": 'detached_window must be "cover" or "never"',
    "session_menu_entries": "session_menu_entries must be a boolean",
}


def limit_text(limit: int) -> str:
    """The resource_limit message for the terminal limit `limit`."""
    return f"max_terminals is {limit}; close a terminal or raise max_terminals"


BAD_NAMES = [
    "",
    "a" * 65,
    "a\nb",
    "a\x00b",
    "\x1b]0;X\x07",
    "\x1b[2J",
    "a\u202eb",
    " alpha ",
]
# What tab_rename saves for each of BAD_NAMES (the approved rename rules clean, they do not refuse: a long name is cut
# to 64 characters): None is no name.
CLEANED = [None, "a" * 64, "ab", "ab", "]0;X", "[2J", "ab", "alpha"]
ODD_NAMES = ["$(touch M)", "a;touch M", "../../x", "-rf", "%s%n"]
NOT_FOUND = ["buil", "BUILD", "build ", "bu*"]
AGENT_LIMIT = 32
# The end of a long output: the shell computes the marker, so the echoed command line (which holds only the sum) can
# never be taken for the end of the output.
END_COMMAND = "echo seq-done-$((40+2))"
# The screen read may mask a word's last character, so the mark leaves the last digit out; the typed line holds
# "seq-done-$((40+2))", which never contains it.
END_MARK = "seq-done-4"
# The most lines one history request may ask for (engine.rs).
HISTORY_PAGE = 64
# Two windows that show the same tabs: each window shows its own by default (docs/terminal.md, "Windows"), and
# "Windows show: Every tab" gives every window all of them, which the checks with two windows on one tab need.
EVERY_TAB = {"window_tabs": "all"}
# The words of a choice in Settings where they are not the value's own (docs/settings.md, Sessions).
CHOICE_LABELS = {"all": "Every tab"}
# The keys whose row is a menu: its button shows the choice in force and opens the popover screen "model-menu".
MENU_KEYS = ("session_names",)
SETTING_KEYS = {
    "session_list": ("named", "all"),
    "session_names": ("title", "plain"),
    "shared_pane_size": ("latest", "smallest"),
    "max_terminals": (128, 64),
    "detached_window": ("cover", "never"),
    "session_menu_entries": (True, False),
    "scrollback_lines": (10000, 50000),
}
OUT_OF_RANGE = {
    "max_terminals": [7, 257],
    "scrollback_lines": [-1, 100001],
    "session_list": ["some"],
    "session_names": ["free"],
    "shared_pane_size": ["average"],
    "detached_window": ["hide"],
    "session_menu_entries": ["yes"],
}
# Limits from the measurement of v2.0.0-dev.45 before the build (runs/sessions-measure), each twice the measured
# value, scaled from 64 terminals to 128: idle server CPU 0.95 ticks/s and RSS 81,004 KiB at 64; a typed key's echo at
# most 3.2 ms under a pane's request flood, with 20 ms as the floor so machine noise alone cannot fail it; RSS growth
# over the flood 8.1 MiB. Full-history memory (6.4 GB at 64 terminals) is printed as a measurement with no limit:
# compact history comes first.
LIMITS: dict[str, float] = {
    "idle_ticks_128": 0.95 * 2 * 2,
    "idle_rss_128": 81_004 * 2 * 2,
    "echo_ms": max(3.2 * 2, 20.0),
    "flood_growth_kib": 16 * 1024,
}
SECOND_USER = "boltty-gate"
# A folder every user may enter, on the same file system as the gates' work folders (X1 links the socket into it).
REPO_TMP = os.environ.get("BOLTTY_GATE_SHARED_TMP", "")
# A pane's program asking for session_list and list_tabs without pause for 10 s (X5).
FLOOD_REQUESTS = (
    "import json,os,socket,time\ns=socket.socket(socket.AF_UNIX); s.connect(os.environ['BOLTTY_SOCKET'])\n"
    "r=s.makefile('rb'); end=time.time()+10; n=0\nwhile time.time()<end:\n n+=1\n"
    " for op in ('session_list','list_tabs'):\n"
    "  s.sendall((json.dumps({'v':1,'id':str(n),'op':op})+'\\n').encode()); r.readline()\n"
)

CLIENT = r'''#!/usr/bin/python3
"""A pane's program talking to its session server: requests from argv[2] (a JSON list), replies to argv[1]."""
import json, os, socket, sys
out = open(sys.argv[1], "w", encoding="utf-8")
s = socket.socket(socket.AF_UNIX)
s.connect(os.environ["BOLTTY_SOCKET"])
reader = s.makefile("rb")
for n, request in enumerate(json.loads(sys.argv[2])):
    request = dict(request, id=str(n))
    s.sendall((json.dumps(request) + "\n").encode())
    line = reader.readline(64 << 20)
    out.write(line.decode("utf-8", "replace").strip() + "\n")
    out.flush()
out.write("done\n")
'''


# ---------------------------------------------------------------- servers and clients


def raw_call(conn: Conn, version: int, op: str, **arguments: Any) -> dict[str, Any]:
    """The whole reply, ok or not."""
    conn.seq += 1
    message = dict(v=version, id=str(conn.seq), op=op, **arguments)
    conn.stream.sendall((json.dumps(message) + "\n").encode())
    return json.loads(conn.reader.readline(64 << 20))


def error_of(reply: dict[str, Any]) -> tuple[str, str] | None:
    if reply.get("ok") is True:
        return None
    error = reply.get("error") or {}
    return str(error.get("code")), str(error.get("message"))


class Headless:
    """A private session server with no window, its own HOME, XDG folders and config."""

    def __init__(
        self,
        app: Path,
        work: Path,
        fault: str | None,
        config: dict[str, Any] | None = None,
    ) -> None:
        """`app` is the server program: boltty-server takes `--socket` alone, a window program `--server --socket`."""
        self.work = work
        # The server refuses a socket folder other users may enter.
        work.chmod(0o700)
        self.sock = work / "s"
        self.home = work / "home"
        for name in ("home", "config/boltty", "data", "state", "cache", "run"):
            (work / name).mkdir(parents=True, mode=0o700, exist_ok=True)
        self.config_path = work / "config/boltty/config.xml"
        boltty_config_xml.write(self.config_path, {"post_ai": False, **(config or {})})
        (self.home / ".bashrc").write_text("PS1='$ '\n", encoding="utf-8")
        (self.home / "client.py").write_text(CLIENT, encoding="utf-8")
        env = {
            k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "BOLTTY", "WAYLAND", "DISPLAY", "DBUS"))
        }
        env.update(
            HOME=str(self.home),
            SHELL="/bin/bash",
            TZ="UTC",
            XDG_CONFIG_HOME=str(work / "config"),
            XDG_DATA_HOME=str(work / "data"),
            XDG_STATE_HOME=str(work / "state"),
            XDG_CACHE_HOME=str(work / "cache"),
            XDG_RUNTIME_DIR=str(work / "run"),
        )
        if fault:
            # The control-faults build plants a fault from either variable, depending on the part that reads it.
            env["BOLTTY_CONTROL_FAULT"] = fault
            env["BOLTTY_GATE_FAULT"] = fault
        self.env = env
        self.errors = work / "server.err"
        self.process = subprocess.Popen(
            [str(app), *server_arguments(app), "--socket", str(self.sock)],
            env=env,
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors.open("wb"),
            start_new_session=True,
        )
        token = Path(str(self.sock) + ".owner")
        until(
            lambda: self.process.poll() is not None or (self.sock.exists() and token.exists()),
            "the server",
            20,
        )
        need(
            self.process.poll() is None,
            f"the server exited: {self.errors.read_text(errors='replace')[-300:]}",
        )
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=token.read_text().strip())
        self.pid = int(self.owner.call(3, "hello")["server_pid"])

    def tab(self, argv: list[str] | None = None, rows: int = 24, cols: int = 80) -> str:
        tab = self.owner.call(1, "open_tab", rows=rows, cols=cols, allow_agent=True)["tab_id"]
        # An API tab has no process until one runs: without `argv` it gets an interactive bash, as a pane does.
        self.owner.call(1, "run", tab_id=tab, argv=argv or ["bash", "-i"], cwd=str(self.home))
        return tab

    def tabs(self) -> list[str]:
        return [tab["tab_id"] for tab in self.owner.call(1, "list_tabs")["tabs"]]

    def send(self, tab: str, text: str) -> None:
        self.owner.call(3, "input", tab_id=tab, data=base64.b64encode(text.encode()).decode())

    def screen(self, tab: str) -> str:
        return "\n".join(str(line) for line in self.owner.call(4, "screen", tab_id=tab).get("lines", []))

    def history_text(self, tab: str) -> list[str]:
        """Every line the server keeps for the tab, history first, as text."""
        lines: list[str] = []
        offset = 0
        while True:
            page = self.owner.call(3, "history", tab_id=tab, offset=offset, limit=HISTORY_PAGE)
            got = page.get("lines") or []
            lines += [line if isinstance(line, str) else line.get("text", "") for line in got]
            offset += len(got)
            if not got or not page.get("has_more", len(got) == HISTORY_PAGE):
                return lines

    def pane_client(self, requests: list[dict[str, Any]], name: str = "client") -> list[dict[str, Any] | str]:
        """Runs ~/client.py in a new pane with `requests`; its replies once it is done (30 s at most)."""
        out = self.home / f"{name}.out"
        out.unlink(missing_ok=True)
        self.tab(["python3", str(self.home / "client.py"), str(out), json.dumps(requests)])
        until(
            lambda: out.exists() and out.read_text().endswith("done\n"),
            f"{name} ends",
            30,
        )
        return [json.loads(line) if line.startswith("{") else line for line in out.read_text().splitlines()[:-1]]

    def pid_of(self, tab: str) -> str:
        """The tab's shell's pid, as the shell itself writes it."""
        return shell_pid(lambda text: self.send(tab, text), self.home, tab)

    def rss(self) -> int:
        for line in Path(f"/proc/{self.pid}/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1])
        return 0

    def close(self) -> None:
        self.process.terminate()
        try:
            self.process.wait(10)
        except subprocess.TimeoutExpired:
            self.process.kill()


def server_arguments(app: Path) -> list[str]:
    """What starts a server: `boltty-server` is one; a window program started as a server needs --server."""
    return [] if app.name == "boltty-server" else ["--server"]


def second_window(win: PaneWindow, name: str = "b") -> PaneWindow:
    """A second window process on `win`'s server, with its own record and frame trace, as a PaneWindow copy whose
    window and record are its own."""
    other = copy.copy(win)
    other.record_path = win.work / f"controls-{name}.jsonl"
    other._parsed, other._offset, other._partial = [], 0, b""
    env = dict(
        win.env,
        BOLTTY_CONTROL_RECORD=str(other.record_path),
        BOLTTY_FRAME_TRACE=str(win.work / f"frames-{name}.csv"),
    )
    sock = win.work / "window.sock"
    process = subprocess.Popen(
        [
            str(win.app),
            "--socket",
            str(sock),
            "--config",
            str(win.config_path),
            "--size",
            "800x600",
        ],
        env=env,
        cwd=str(win.home),
        stdout=subprocess.DEVNULL,
        stderr=(win.work / f"window-{name}.err").open("wb"),
    )
    win.procs.append(process)
    other.process = process

    def found() -> str | None:
        reply = subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--pid", str(process.pid)],
            check=False,
            env=env,
            capture_output=True,
            text=True,
        )
        return next(iter(reply.stdout.split()), None)

    other.wid = need(wait(found, 40), "the second window opens")
    other.x("windowmove", "--sync", other.wid, "0", "0")
    other.owner = Conn(sock)
    other.owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
    need(wait(lambda: other.screen("main-window"), 20), "the second window draws")
    time.sleep(1.0)
    return other


def shell_pid(send: Callable[[str], None], home: Path, tab: str) -> str:
    """Asks the shell of `tab` for its pid (`echo $$` into a file) and reads it."""
    path = home / f"pid-{tab}"
    path.unlink(missing_ok=True)
    send(f"echo $$ > {path}\r")
    until(
        lambda: path.exists() and path.read_text().strip(),
        f"{tab}'s shell writes its pid",
        5,
    )
    return path.read_text().strip()


def win_pid(win: PaneWindow, tab: str) -> str:
    return shell_pid(lambda text: win.input_to(tab, text), win.home, tab)


def names(listing: dict[str, Any]) -> list[str]:
    return [str(item.get("name")) for item in listing.get("sessions", [])]


def session_new(conn: Conn, **arguments: Any) -> dict[str, Any]:
    return raw_call(conn, 3, "session_new", **arguments)


# ---------------------------------------------------------------- the suite


def pinned_sibling(window: Path, given: Path | None, name: str) -> Path:
    """The program `name` beside the pinned `window`. pin_binaries already copies a `boltty` window's siblings; a
    given program is pinned only when no copy of that name is there, and an existing copy must hold the same bytes.
    Without one, the window program itself (a 2.0 window that runs its own server with --server)."""
    there = window.parent / name
    if given is not None and given.resolve() != window.resolve():
        if there.exists():
            if there.read_bytes() != given.read_bytes():
                raise RuntimeError(f"{there} is pinned from another build than {given}")
            return there
        (copy,) = pin_binaries([given], window.parent)
        return copy
    return there if there.exists() else window


class Manual(Exception):
    """A check that cannot run on this machine: printed as MANUAL, never a pass."""


class Sessions(Suite):
    def __init__(self, app: Path, server: Path | None, *arguments: Any) -> None:
        super().__init__(app, *arguments)
        self.manual: list[str] = []
        self.old_window: str | None = None
        # The server program is pinned beside the window's copy, where a window looks for its sibling.
        self.server_app = pinned_sibling(self.app, server, "boltty-server")

    def run(self, number: str, name: str, check: Callable[[Sessions, Expect], None]) -> None:
        manual: list[str] = []

        def guarded(suite: Sessions, expect: Expect) -> None:
            try:
                check(suite, expect)
            except Manual as why:
                manual.append(str(why))

        if number in self.manual:
            return
        # The kit's run prints PASS or FAIL; a check that turned out MANUAL prints only its MANUAL line instead.
        with contextlib.redirect_stdout(io.StringIO()) as said:
            super().run(number, name, guarded)
        if manual:
            self.results.pop(number, None)
            self.manual.append(number)
            print(f"MANUAL {number}: {manual[0]}", flush=True)
        else:
            print(said.getvalue(), end="", flush=True)

    @contextmanager
    def headless(self, config: dict[str, Any] | None = None) -> Iterator[Headless]:
        folder = self.folder()
        server = Headless(self.server_app, folder, self.fault, config)
        try:
            yield server
        finally:
            server.close()
            if not self.keep:
                shutil.rmtree(folder, ignore_errors=True)


# ---------------------------------------------------------------- setup


def f1(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        tab = h.tab()
        time.sleep(1)
        h.send(tab, "echo $((40+2))\r")
        expect.that(
            wait(lambda: "\n42" in "\n" + h.screen(tab), 5),
            f"bash did not answer: {h.screen(tab)[-200:]!r}",
        )


def f2(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        replies = h.pane_client([{"v": 1, "op": "list_tabs"}])
        expect.that(
            replies and isinstance(replies[0], dict) and replies[0].get("ok") is True,
            f"list_tabs from a pane: {replies}",
        )


def f3(suite: Sessions, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        expect.that(wait(lambda: len(win.rows_by_tab()) == 1, 5), f"rows {win.rows_by_tab()}")
        other = second_window(win)
        expect.that(
            wait(lambda: other.screen("main-window"), 5),
            "the second window records nothing",
        )


def config_said(win: PaneWindow) -> str:
    """Where a config error shows: the notice, the error banner or what the window prints (gate_minor N9)."""
    banner = win.line_of("error-banner") or {}
    printed = win.error_file.read_text(errors="replace") if win.error_file.exists() else ""
    return " | ".join((win.notice(), str(banner.get("text") or ""), printed))


def f4(suite: Sessions, expect: Expect) -> None:
    with suite.window({"columns": -1}, prompt=False) as win:
        wait(lambda: "columns" in config_said(win), 5)
        text = config_said(win)
        expect.that(
            "columns" in text,
            f"the config error is not named anywhere: {text[-300:]!r}",
        )


# ---------------------------------------------------------------- names


def make(conn: Conn, *wanted: str) -> list[str]:
    tabs = []
    for name in wanted:
        reply = session_new(conn, name=name)
        need(reply.get("ok") is True, f"session_new {name!r}: {reply.get('error')}")
        tabs.append(reply["result"]["tab_id"])
    return tabs


def n1(suite: Sessions, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        make(win.owner, "alpha", "beta", "build 2")
        expect.equal(
            "session_list",
            names(win.owner.call(3, "session_list")),
            ["alpha", "beta", "build 2"],
        )
        texts = lambda: sorted(str(row.get("text")) for row in win.rows_by_tab().values())
        wait(lambda: {"alpha", "beta", "build 2"} <= set(texts()), 5)
        expect.that({"alpha", "beta", "build 2"} <= set(texts()), f"side tab rows {texts()}")


def n2(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        _, beta, _ = make(h.owner, "alpha", "beta", "build 2")
        before, count = json.dumps(h.owner.call(3, "session_list")), len(h.tabs())
        expect.equal(
            "second alpha",
            error_of(session_new(h.owner, name="alpha")),
            ("conflict", CONFLICT),
        )
        expect.equal(
            "rename to alpha",
            error_of(raw_call(h.owner, 3, "tab_rename", tab_id=beta, name="alpha")),
            ("conflict", CONFLICT),
        )
        expect.equal("session_list", json.dumps(h.owner.call(3, "session_list")), before)
        expect.equal("terminals", len(h.tabs()), count)


def n3(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        before, count = json.dumps(h.owner.call(3, "session_list")), len(h.tabs())
        for name in BAD_NAMES:
            code = (error_of(session_new(h.owner, name=name)) or ("ok", ""))[0]
            expect.equal(f"session_new {name!r}", code, "invalid_request")
        expect.equal("terminals", len(h.tabs()), count)
        expect.equal("session_list", json.dumps(h.owner.call(3, "session_list")), before)
        for name, cleaned in zip(BAD_NAMES, CLEANED, strict=True):
            tab = h.tab()
            reply = raw_call(h.owner, 3, "tab_rename", tab_id=tab, name=name)
            expect.equal(
                f"tab_rename {name!r} saves",
                (reply.get("result") or {}).get("name"),
                cleaned,
            )
            # Three values clean to "ab": the tab goes before the next, so the uniqueness rule is not what answers.
            h.owner.call(1, "close_tab", tab_id=tab)


def n4(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        before = {p for p in h.work.rglob("*")}
        make(h.owner, *ODD_NAMES)
        expect.equal("session_list", names(h.owner.call(3, "session_list")), ODD_NAMES)
        time.sleep(2)
        expect.that(not any(p.name == "M" for p in h.work.rglob("*")), "a file M was made")
        state = h.work / "state"
        # Boltty's layout store (boltty-state layout_store::default_path) keeps the names as data in one JSON file.
        layout = h.work / "config/boltty/layout.json"
        new = set(h.work.rglob("*")) - before
        outside = [
            str(p)
            for p in new
            if state not in p.parents and p.parent != h.work and "run" not in p.parts and p != layout
        ]
        expect.equal("new files outside the state folder and the layout store", sorted(outside), [])
        named = [str(p) for p in new if any(part in str(p.relative_to(h.work)) for part in ("touch", "rf", "%s"))]
        expect.equal("new paths holding a session name", named, [])
        tab = h.owner.call(3, "session_get", name="-rf")["tab_id"]
        h.owner.call(1, "close_tab", tab_id=tab)
        time.sleep(1)
        expect.equal(
            "left",
            names(h.owner.call(3, "session_list")),
            [n for n in ODD_NAMES if n != "-rf"],
        )


def n5(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        tabs = make(h.owner, "build", "build2")
        time.sleep(1)
        pids = [h.pid_of(tab) for tab in tabs]
        for tab in tabs:
            h.send(tab, "od -An -tx1 > ~/read-$$.log\r")
        time.sleep(1)
        for name in NOT_FOUND:
            expect.equal(
                f"session_get {name!r}",
                error_of(raw_call(h.owner, 3, "session_get", name=name)),
                ("not_found", f"no session named {name}"),
            )
        time.sleep(1)
        got = [p.read_bytes() for p in h.home.glob("read-*.log")]
        for tab in tabs:
            h.send(tab, "\x03")
        time.sleep(0.5)
        expect.equal("pids", [h.pid_of(tab) for tab in tabs], pids)
        expect.that(all(not data for data in got), f"bytes reached a reader: {got}")


# ---------------------------------------------------------------- clients


def front(win: PaneWindow) -> None:
    """Raises and focuses `win`: windows open on top of each other, and a click lands on whichever is on top."""
    win.x("windowraise", win.wid)
    win.x("windowfocus", "--sync", win.wid)


def _fronted(method: Callable[..., Any]) -> Callable[..., Any]:
    def call(self: PaneWindow, *arguments: Any, **options: Any) -> Any:
        front(self)
        return method(self, *arguments, **options)

    return call


# Every click, key and typed text goes to the window it is asked of, also when another window lies over it.
PaneWindow.click_box = _fronted(PaneWindow.click_box)  # type: ignore[method-assign]
PaneWindow.right_click = _fronted(PaneWindow.right_click)  # type: ignore[method-assign]
PaneWindow.key = _fronted(PaneWindow.key)  # type: ignore[method-assign]
PaneWindow.type = _fronted(PaneWindow.type)  # type: ignore[method-assign]
PaneWindow.click_terminal = _fronted(PaneWindow.click_terminal)  # type: ignore[method-assign]


def own_view(win: PaneWindow) -> None:
    """Makes `win`'s owner connection speak for the window (hello with the record's client id), so workspace_get
    answers with this window's own active tab; a window without the line (2.0) keeps the shared view."""
    if getattr(win, "_named_conn", None) is win.owner:
        return
    client = (win.line_of("session-client") or {}).get("client")
    if client:
        win.owner.call(3, "hello", client=client)
        win._named_conn = win.owner  # type: ignore[attr-defined]


def active_name(win: PaneWindow) -> str | None:
    own_view(win)
    rows = win.rows_by_tab()
    active = win.workspace().get("active")
    return str(rows.get(active, {}).get("text")) if active in rows else None


def click_row(win: PaneWindow, text: str) -> None:
    row = need(
        next(
            (r for r in win.rows_by_tab().values() if r.get("text") == text and shown(r)),
            None,
        ),
        f"no side tab row {text!r}",
    )
    win.click_box(row["box"])
    time.sleep(0.5)


def n6(suite: Sessions, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", **EVERY_TAB}) as a:
        make(a.owner, "alpha", "beta", "build 2")
        b = second_window(a)
        wait(lambda: len(b.rows_by_tab()) >= 4, 5)
        click_row(a, "alpha")
        click_row(b, "beta")
        time.sleep(3)
        expect.equal("A after 3 s", active_name(a), "alpha")
        expect.equal("B after 3 s", active_name(b), "beta")
        click_row(a, "build 2")
        time.sleep(1.5)
        expect.equal("B after A's switch", active_name(b), "beta")
        # The gate's own owner connections speak for a window by naming its client id, which each window's record
        # carries; without that they would be a third client (the shared legacy view).
        for win, label in ((a, "A"), (b, "B")):
            client = (win.line_of("session-client") or {}).get("client")
            need(client, f"{label}'s record has no session-client line")
            win.owner.call(3, "hello", client=client)
        groups_a, groups_b = (
            a.owner.call(3, "workspace_get"),
            b.owner.call(3, "workspace_get"),
        )
        expect.equal(
            "A's workspace_get",
            groups_a["groups"][groups_a["active"]].get("name"),
            "build 2",
        )
        expect.equal(
            "B's workspace_get",
            groups_b["groups"][groups_b["active"]].get("name"),
            "beta",
        )
        expect.that(
            a.owner.call(3, "hello").get("client_view") is True,
            "hello has no client_view",
        )


def pane_line(win: PaneWindow) -> dict[str, Any]:
    return need(win.line_of("pane", 0), "no pane in the record")


def n7(suite: Sessions, expect: Expect) -> None:
    with suite.window(dict(EVERY_TAB)) as a:
        program = a.start("rawprog")
        b = second_window(a)
        b.x("windowsize", "--sync", b.wid, "640", "420")
        a.x("windowsize", "--sync", a.wid, "1400", "900")
        time.sleep(2)

        def typed(win: PaneWindow, key: str, label: str) -> None:
            win.x("windowfocus", "--sync", win.wid)
            grid = need(pane_line(win).get("grid"), f"{label}: the pane has no grid field")
            win.type(key)
            # Everything a key changes is due within 1 s of it: the program's size, then each window's note, which
            # follows the size by a frame.
            deadline = time.monotonic() + 1.0

            def left() -> float:
                return max(0.0, deadline - time.monotonic())

            ok = wait(lambda: list(program.sizes()[-1]) == list(grid), left())
            expect.that(
                ok,
                f"{label}: the program is {program.sizes()[-1]}, the typer's grid {grid}",
            )
            other = b if win is a else a

            def other_note() -> bool:
                note = other.line_of("pane-size-note", 0)
                return shown(note) and [note.get("rows"), note.get("cols")] == list(grid)

            expect.that(
                wait(other_note, left()) or other_note(),
                f"{label}: the other window's note {other.line_of('pane-size-note', 0)}",
            )
            expect.that(
                wait(lambda: not shown(win.line_of("pane-size-note", 0)), left())
                or not shown(win.line_of("pane-size-note", 0)),
                f"{label}: the typer shows a note",
            )

        typed(a, "x", "A")
        typed(b, "y", "B")
        typed(a, "z", "A again")
        size = program.sizes()[-1]
        b.click_terminal()
        time.sleep(1)
        expect.equal("after a click in B", program.sizes()[-1], size)


def row_menu(win: PaneWindow, text: str) -> list[dict]:
    row = need(
        next(
            (r for r in win.rows_by_tab().values() if r.get("text") == text and shown(r)),
            None,
        ),
        f"no side tab row {text!r}",
    )
    left, top, width, height = row["box"]
    win.right_click(left + width // 2, top + height // 2)
    # A side tab's menu is its own record screen, "tab-menu" (main_window/tab_rename.rs); the main screen's controls
    # are never taken for it.
    return need(wait(lambda: win.buttons(screen="tab-menu"), 3), f"the menu of row {text!r} did not open")


def n8(suite: Sessions, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", **EVERY_TAB}) as a:
        (alpha,) = make(a.owner, "alpha")
        b = second_window(a)
        click_row(a, "alpha")
        click_row(b, "alpha")
        pid = win_pid(a, alpha)
        entry = need(
            next(
                (c for c in row_menu(b, "alpha") if c.get("label") == "Detach other clients"),
                None,
            ),
            "no Detach other clients",
        )
        b.click_control(entry)
        cover = wait(lambda: a.line_of("detached-cover", 0), 1.5)
        expect.that(shown(cover), "A has no detached-cover")
        expect.equal("pid", win_pid(a, alpha), pid)
        client = need((a.line_of("session-client") or {}).get("client"), "A's record has no session-client line")
        a.owner.call(3, "hello", client=client)
        expect.equal("A's detached list", a.owner.call(3, "workspace_get").get("detached"), [alpha])
        expect.equal(
            "B's other clients",
            next(
                (r.get("clients") for r in b.rows_by_tab().values() if r.get("text") == "alpha"),
                None,
            ),
            0,
        )
        show = need(
            next(iter(a.buttons(group="detached", label="Show here")), None),
            "no Show here",
        )
        a.click_control(show)
        expect.that(
            wait(lambda: not shown(a.line_of("detached-cover", 0)), 2),
            "Show here leaves the cover",
        )


def n9(suite: Sessions, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "restore_layout": True}) as win:
        tabs = make(win.owner, "alpha", "beta", "build 2")
        time.sleep(1)
        pid = win_pid(win, tabs[0])
        win.input_to(
            tabs[0],
            "i=0; while :; do echo $((1000000+i)); i=$((i+1)); sleep 0.05; done\r",
        )
        time.sleep(1)
        win.process.terminate()
        win.process.wait(10)
        time.sleep(10)
        win.restart_window()
        win.input_to(tabs[0], "\x03")
        time.sleep(0.5)
        expect.equal("pid", win_pid(win, tabs[0]), pid)
        text = "\n".join(str(line) for line in win.owner.call(4, "screen", tab_id=tabs[0], history_limit=64)["lines"])
        numbers = [int(word) for word in text.split() if word.isdigit() and len(word) == 7]
        expect.that(
            numbers and numbers == list(range(numbers[0], numbers[0] + len(numbers))),
            f"numbers not whole and in order: {numbers[:5]}...{numbers[-5:]}",
        )
        expect.equal(
            "names",
            names(win.owner.call(3, "session_list")),
            ["alpha", "beta", "build 2"],
        )
        server = int(win.owner.call(3, "hello")["server_pid"])
        win.process.terminate()
        win.process.wait(10)
        os.kill(server, 15)
        until(lambda: not Path(f"/proc/{server}").exists(), "the server ends", 15)
        win.restart_window()
        listing = wait(
            lambda: names(win.owner.call(3, "session_list")) == ["alpha", "beta", "build 2"],
            10,
        )
        expect.that(
            listing,
            f"after a server restart: {names(win.owner.call(3, 'session_list'))}",
        )


def n10(suite: Sessions, expect: Expect) -> None:
    with suite.headless({"max_terminals": 8}) as h:
        for _ in range(8 - len(h.tabs())):
            h.tab()
        reply = raw_call(h.owner, 1, "open_tab", rows=24, cols=80, allow_agent=True)
        expect.equal("9th", error_of(reply), ("resource_limit", limit_text(8)))
    with suite.window({"max_terminals": 128}) as a:
        b = second_window(a)
        for _ in range(128 - len(a.owner.call(1, "list_tabs")["tabs"])):
            raw_call(a.owner, 1, "open_tab", rows=24, cols=80, allow_agent=True)
        expect.equal("terminals", len(a.owner.call(1, "list_tabs")["tabs"]), 128)
        started = time.monotonic()
        a.owner.call(3, "workspace_get")
        expect.that(time.monotonic() - started < 1.0, "workspace_get took over 1 s")
        errors = (a.work / "window.err").read_text(errors="replace") + (a.work / "window-b.err").read_text(
            errors="replace"
        )
        expect.that(
            "connection" not in errors.lower() or "refus" not in errors.lower(),
            "a connection was refused",
        )
        expect.that(b.process.poll() is None and a.process.poll() is None, "a window ended")


def retained(h: Headless, tab: str, limit: int, last: int, expect: Expect) -> None:
    """`scrollback_lines` counts the lines above the screen, as tmux's history-limit does: after `seq 1 LAST` the
    history holds exactly `limit` lines, all numbers, and history and screen together hold the numbers up to `last`
    without a gap, so the first retained is last + 1 - limit - (the numbers still on the screen). The masker's older
    rule hides the first line of a history that has been cut (a secret may have begun before the cut), so that one
    line may read as asterisks only; it still counts as a kept line."""
    history = h.history_text(tab)
    on_screen = numbers_in([str(row) for row in h.owner.call(4, "screen", tab_id=tab)["lines"]])
    if not history:
        # An empty read has been seen now and then: keep the server's raw answers beside its folder for whoever reads the run.
        raw = {
            op: raw_call(h.owner, version, op, **arguments)
            for op, version, arguments in (
                ("list_tabs", 1, {}),
                ("screen", 4, {"tab_id": tab}),
                ("snapshot", 3, {"tab_id": tab}),
                ("history", 3, {"tab_id": tab, "offset": 0, "limit": HISTORY_PAGE}),
                ("terminal_info", 3, {"tab_id": tab}),
            )
        }
        (h.work / f"empty-read-{limit}.json").write_text(json.dumps(raw, indent=1)[:2_000_000], encoding="utf-8")
    hidden = 1 if history and set(history[0].strip()) == {"*"} else 0
    kept = numbers_in(history[hidden:])
    expect.equal(f"{limit}: history lines", len(history), limit)
    expect.equal(f"{limit}: numbers among them", len(kept), limit - hidden)
    together = kept + on_screen
    first = last + 1 - limit - len(on_screen) + hidden
    expect.equal(f"{limit}: first retained", together[0] if together else None, first)
    gaps = [(a, b) for a, b in itertools.pairwise(together) if b != a + 1][:5]
    odd = [(n, line) for n, line in enumerate(history) if not line.strip().isdigit()][:5]
    expect.that(
        together == list(range(first, last + 1)),
        f"{limit}: the numbers have a gap or end before {last}: gaps {gaps}, last {together[-1:]}, "
        f"history lines that are no number {odd}, screen {on_screen[:3]}...{on_screen[-3:]}",
    )


def numbers_in(lines: list[str]) -> list[int]:
    return [int(line.strip()) for line in lines if line.strip().isdigit()]


def n11(suite: Sessions, expect: Expect) -> None:
    with suite.headless({"scrollback_lines": 50000}) as h:
        tab = h.tab()
        time.sleep(1)
        h.send(tab, f"seq 1 60000; {END_COMMAND}\r")
        need(wait(lambda: END_MARK in h.screen(tab), 60), "seq did not end")
        retained(h, tab, 50000, 60000, expect)
    with suite.headless({"scrollback_lines": 0}) as h:
        tab = h.tab()
        time.sleep(1)
        h.send(tab, f"seq 1 60000; {END_COMMAND}\r")
        need(wait(lambda: END_MARK in h.screen(tab), 60), "seq did not end")
        lines = h.history_text(tab)
        screen_rows = len(h.owner.call(4, "screen", tab_id=tab)["lines"])
        expect.that(
            len(numbers_in(lines)) <= screen_rows,
            f"{len(numbers_in(lines))} numbers kept with 0",
        )


def n12(suite: Sessions, expect: Expect) -> None:
    need(LIMITS, "the limits are not measured yet (runs/sessions-measure)")
    with suite.headless() as h:
        for _ in range(128 - len(h.tabs())):
            h.tab(rows=50, cols=200)
        time.sleep(10)
        start = sum(int(x) for x in Path(f"/proc/{h.pid}/stat").read_text().rsplit(")", 1)[1].split()[11:13])
        time.sleep(60)
        end = sum(int(x) for x in Path(f"/proc/{h.pid}/stat").read_text().rsplit(")", 1)[1].split()[11:13])
        expect.that(
            (end - start) / 60 <= LIMITS["idle_ticks_128"],
            f"idle {(end - start) / 60:.2f} ticks/s",
        )
        expect.that(h.rss() <= LIMITS["idle_rss_128"], f"idle RSS {h.rss()} KiB")
        for tab in h.tabs():
            h.send(tab, "for i in $(seq 10000); do printf '%0199d\\n' $i; done\r")
        time.sleep(120)
        print(f"measured N12: full-history RSS {h.rss()} KiB (no limit)", flush=True)


def n13(suite: Sessions, expect: Expect) -> None:
    # The window of the last 2.0 release (v2.0.2). Its path comes from --old-window or BOLTTY_OLD_WINDOW_BIN.
    old = Path(suite.old_window or os.environ.get("BOLTTY_OLD_WINDOW_BIN", ""))
    need(old.is_file(), f"no 2.0 window binary at {old} (--old-window)")
    with suite.window({"tab_style": "vertical"}) as win:
        server_app = win.app
        win.app = old
        try:
            win.restart_window()
        finally:
            win.app = server_app
        pane = win.pane_of(0)
        win.input_to(pane, "echo $((40+3))\r")
        expect.that(
            wait(
                lambda: "\n43" in "\n" + "\n".join(map(str, win.owner.call(4, "screen", tab_id=pane)["lines"])),
                5,
            ),
            "typing did not reach the shell",
        )
        count = len(win.panes())
        win.key("ctrl+shift+d")
        expect.that(wait(lambda: len(win.panes()) == count + 1, 5), "the split did not open")
        reply = win.owner.call(3, "tab_rename", tab_id=pane, name="kept")
        expect.equal("rename", reply.get("name"), "kept")


def n14(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        for bad in ("", "a" * 65, "a b", "a\x01b", "é"):
            expect.equal(
                f"client {bad!r}",
                error_of(raw_call(h.owner, 3, "hello", client=bad)),
                ("invalid_request", CLIENT_FORM),
            )
        expect.that(raw_call(h.owner, 3, "hello", client="gate-1").get("ok") is True, "client gate-1 refused")
        expect.that(raw_call(h.owner, 3, "hello", client="gate-1").get("ok") is True, "the same client again refused")
        expect.equal(
            "another client",
            error_of(raw_call(h.owner, 3, "hello", client="gate-2")),
            ("invalid_request", CLIENT_TAKEN),
        )
        # A pane's program is no owner: a well-formed client is ignored, a malformed one refused all the same.
        replies = h.pane_client(
            [{"v": 3, "op": "hello", "client": "pane-1"}, {"v": 3, "op": "hello", "client": "a b"}], "hello"
        )
        good, bad = (replies + [{}, {}])[:2]
        expect.that(isinstance(good, dict) and good.get("ok") is True, f"a pane's client: {good}")
        expect.equal(
            "a pane's malformed client",
            error_of(bad) if isinstance(bad, dict) else bad,
            ("invalid_request", CLIENT_FORM),
        )


# ---------------------------------------------------------------- settings


def s0(suite: Sessions, expect: Expect) -> None:
    with suite.window() as win:
        win.open_settings("Sessions")
        pages = [str(c.get("label")) for c in win.buttons(group="settings-pages", screen="settings")]
        if "Terminal" in pages and "Editor" in pages and "Sessions" in pages:
            expect.equal("Sessions' place", pages.index("Sessions"), pages.index("Terminal") + 1)
        for key, (default, other) in SETTING_KEYS.items():
            win.open_settings("Terminal" if key == "scrollback_lines" else "Sessions")
            found = win.settings_row(key)
            if found is None:
                expect.that(False, f"no row {key}")
                continue
            line, controls = found
            expect.equal(f"{key} default", line.get("default"), default)
            expect.that(
                not any(str(c.get("label", "")).startswith("Reset") for c in controls),
                f"{key}: Reset on an unchanged row",
            )
            choose(win, controls, other)
            wait(lambda key=key, other=other: win.config_values().get(key) == other, 5)
            expect.equal(f"{key} written", win.config_values().get(key), other)
            row = win.settings_row(key)
            reset = next(
                (c for c in (row[1] if row else []) if str(c.get("label", "")).startswith("Reset")),
                None,
            )
            if reset is None:
                expect.that(False, f"{key}: no Reset to default")
                continue
            win.click_control(reset)
            wait(lambda key=key: key not in win.config_values(), 5)
            expect.that(key not in win.config_values(), f"{key}: reset leaves the key")
    for key, values in OUT_OF_RANGE.items():
        for value in values:
            with suite.window({key: value}, prompt=False) as win:
                wait(lambda key=key, win=win: CONFIG_TEXTS[key] in config_said(win), 5)
                notice = config_said(win)
                expect.that(CONFIG_TEXTS[key] in notice, f"{key} = {value!r}: shown {notice[-300:]!r}")


def choose(win: PaneWindow, controls: list[dict], value: Any) -> None:
    """Gives a row's control `value`: a switch is clicked, a field typed, a segment or menu picked by its label."""
    if isinstance(value, bool):
        win.click_control(
            need(
                next((c for c in controls if c.get("checked") is not None), None),
                "no switch",
            )
        )
    elif isinstance(value, int):
        field = need(next((c for c in controls if c.get("kind") == "field"), None), "no field")
        win.click_control(field)
        win.key("ctrl+a")
        win.type(str(value))
        win.key("Return")
    else:
        label = CHOICE_LABELS.get(value, str(value).replace("_", " "))
        if any(c.get("group") == f"row:{key}" for c in controls for key in MENU_KEYS):
            win.click_control(need(next(iter(controls), None), "no menu button"))
            controls = need(wait(lambda: win.buttons(screen="model-menu"), 3), "the menu did not open")
        picked = next(
            (c for c in controls if str(c.get("label", "")).lower().startswith(label.split()[0].lower())),
            None,
        )
        win.click_control(
            need(
                picked,
                f"no control for {value!r}: {[c.get('label') for c in controls]}",
            )
        )
    time.sleep(0.8)


def s11(suite: Sessions, expect: Expect) -> None:
    for value in ("named", "all"):
        with suite.headless({"session_list": value}) as h:
            first = h.tab()
            (alpha,) = make(h.owner, "alpha")
            listing = h.owner.call(3, "session_list")["sessions"]
            if value == "named":
                expect.equal(
                    "named",
                    [(s.get("tab_id"), s.get("name")) for s in listing],
                    [(alpha, "alpha")],
                )
            else:
                expect.equal(
                    "all, in tab order",
                    [s.get("tab_id") for s in listing],
                    [first, alpha],
                )
                unnamed = listing[0] if listing else {}
                expect.that(
                    unnamed.get("name") is None and unnamed.get("title"),
                    f"all: the unnamed tab {unnamed}",
                )
            replies = h.pane_client([{"v": 1, "op": "session_list"}])
            pane = replies[0] if replies and isinstance(replies[0], dict) else {}
            sessions = (pane.get("result") or {}).get("sessions")
            expect.that(
                sessions is not None and all("title" not in s for s in sessions),
                f"{value}: from a pane {pane}",
            )
            expect.that(
                raw_call(h.owner, 3, "session_get", name=first).get("ok") is True,
                f"{value}: get by id",
            )


def s13(suite: Sessions, expect: Expect) -> None:
    folder = suite.folder()
    h = Headless(
        suite.server_app,
        folder,
        suite.fault,
        {"session_names": "title", "restore_layout": True},
    )
    try:
        make(h.owner, "build 2")
        time.sleep(1)
        h.close()
        h = Headless(
            suite.server_app,
            folder,
            suite.fault,
            {"session_names": "plain", "restore_layout": True},
        )
        count = len(h.tabs())
        for name in ("build 2", "\u00e9"):
            expect.equal(
                f"plain {name!r}",
                (error_of(session_new(h.owner, name=name)) or ("ok",))[0],
                "invalid_request",
            )
        expect.equal("nothing started", len(h.tabs()), count)
        made = [session_new(h.owner, name=name).get("ok") for name in ("build-2", "a.b_c")]
        expect.equal("build-2 and a.b_c", made, [True, True])
        expect.that(
            raw_call(h.owner, 3, "session_get", name="build 2").get("ok") is True,
            "the old build 2 is not found",
        )
    finally:
        h.close()


def s14(suite: Sessions, expect: Expect) -> None:
    with suite.headless({"session_names": "title_and_handle"}) as h:
        a1 = session_new(h.owner, handle="a1", title="api")
        a2 = session_new(h.owner, handle="a2", title="api")
        expect.that(
            a1.get("ok") is True and a2.get("ok") is True,
            f"two api: {error_of(a1)} {error_of(a2)}",
        )
        expect.equal(
            "second a1",
            (error_of(session_new(h.owner, handle="a1", title="x")) or ("ok",))[0],
            "conflict",
        )
        expect.equal(
            "get api",
            (error_of(raw_call(h.owner, 3, "session_get", name="api")) or ("ok",))[0],
            "not_found",
        )
        got = raw_call(h.owner, 3, "session_get", name="a1")
        expect.equal(
            "get a1",
            (got.get("result") or {}).get("tab_id"),
            (a1.get("result") or {}).get("tab_id"),
        )
        bidi = session_new(h.owner, handle="b1", title="x\u202ey")
        listing = h.owner.call(3, "session_list")
        expect.that(
            bidi.get("ok") is True and "\u202e" not in json.dumps(listing, ensure_ascii=False),
            "U+202E kept in a title",
        )
    folder = suite.folder()
    h = Headless(
        suite.server_app,
        folder,
        suite.fault,
        {"session_names": "title", "restore_layout": True},
    )
    try:
        make(h.owner, "work", "build 2")
        time.sleep(1)
        h.close()
        h = Headless(
            suite.server_app,
            folder,
            suite.fault,
            {"session_names": "title_and_handle", "restore_layout": True},
        )
        expect.that(
            raw_call(h.owner, 3, "session_get", name="work").get("ok") is True,
            "work is no handle",
        )
        expect.equal(
            "build 2 by name",
            (error_of(raw_call(h.owner, 3, "session_get", name="build 2")) or ("ok",))[0],
            "not_found",
        )
        session_new(h.owner, handle="a1", title="api")
        session_new(h.owner, handle="a2", title="api")
        time.sleep(1)
        h.close()
        h = Headless(
            suite.server_app,
            folder,
            suite.fault,
            {"session_names": "title", "restore_layout": True},
        )
        expect.equal(
            "api with two",
            (error_of(raw_call(h.owner, 3, "session_get", name="api")) or ("ok",))[0],
            "not_found",
        )
    finally:
        h.close()
    with suite.window({"session_names": "title_and_handle"}) as win:
        raw_call(win.owner, 3, "tab_rename", tab_id=win.pane_of(0), name="build 2")
        win.open_settings("Sessions")

        def said() -> bool:
            lines = win.landmark_lines("settings-row-description").values()
            return any("1 session has no handle" in str(line.get("text")) for line in lines)

        # The window asks the server for the count once a second.
        expect.that(wait(said, 2), "Settings does not say 1 session has no handle")


def s16(suite: Sessions, expect: Expect) -> None:
    for value, want in (("smallest", "min"), ("largest", "max")):
        with suite.window({"shared_pane_size": value, **EVERY_TAB}) as a:
            program = a.start("rawprog")
            b = second_window(a)
            a.x("windowsize", "--sync", a.wid, "1500", "420")
            b.x("windowsize", "--sync", b.wid, "640", "900")
            time.sleep(2)
            ga, gb = pane_line(a).get("grid"), pane_line(b).get("grid")
            need(ga and gb, "no grid fields")
            pick = min if want == "min" else max
            expected = [pick(ga[0], gb[0]), pick(ga[1], gb[1])]
            for win, key in ((a, "x"), (b, "y")):
                win.x("windowfocus", "--sync", win.wid)
                win.type(key)
                ok = wait(lambda p=program, e=expected: list(p.sizes()[-1]) == e, 1.0)
                expect.that(ok, f"{value}: {program.sizes()[-1]}, want {expected}")
            b.process.terminate()
            ok = wait(lambda p=program, g=ga: list(p.sizes()[-1]) == list(g), 2.0)
            expect.that(ok, f"{value}: with B gone {program.sizes()[-1]}, want A's {ga}")


def s17(suite: Sessions, expect: Expect) -> None:
    for value in (7, 257):
        with suite.window({"max_terminals": value}, prompt=False) as win:
            wait(lambda win=win: CONFIG_TEXTS["max_terminals"] in config_said(win), 5)
            notice = config_said(win)
            expect.that(CONFIG_TEXTS["max_terminals"] in notice, f"{value}: shown {notice[-300:]!r}")
    # As the design says, in two windows: each window holds two connections per pane, so 256 terminals in two
    # windows pass the old fixed limit of 1,024 connections.
    with suite.window({"max_terminals": 256, "tab_style": "vertical", **EVERY_TAB}) as a:
        b = second_window(a)
        for _ in range(256 - len(a.owner.call(1, "list_tabs")["tabs"])):
            reply = raw_call(a.owner, 1, "open_tab", rows=24, cols=80, allow_agent=True)
            if reply.get("ok") is not True:
                expect.that(False, f"terminal {len(a.owner.call(1, 'list_tabs')['tabs']) + 1}: {error_of(reply)}")
                break
        time.sleep(5)
        expect.equal("256 open", len(a.owner.call(1, "list_tabs")["tabs"]), 256)
        sock = str(a.work / "window.sock")

        def connections() -> int:
            listing = subprocess.run(["ss", "-xH"], capture_output=True, text=True, check=False).stdout.splitlines()
            return sum(1 for line in listing if len(line.split()) > 4 and line.split()[4] == sock)

        # The second window opens its panes one after the other, which takes a busy machine longer than the wait above.
        wait(lambda: connections() > 1024, 60)
        held = connections()
        print(f"measured S17: {held} connections to the server with 256 terminals in two windows", flush=True)
        # Two windows hold two connections per pane: 1,024 for 256 terminals, plus their own and the gate's. A server
        # still capped at 1,024 refuses some of them.
        expect.that(
            held > 1024, f"{held} connections served at once; 256 terminals in two windows need more than 1,024"
        )
        started = time.monotonic()
        a.owner.call(3, "workspace_get")
        expect.that(time.monotonic() - started < 1.0, "workspace_get took over 1 s with 256 terminals")
        errors = (a.work / "window.err").read_text(errors="replace") + (a.work / "window-b.err").read_text(
            errors="replace"
        )
        refused = [line for line in errors.splitlines() if "refus" in line.lower() or "limit" in line.lower()]
        expect.equal("refusals the windows report", refused[:3], [])
        expect.that(b.process.poll() is None and a.process.poll() is None, "a window ended")
    with suite.window() as win:
        for _ in range(12 - len(win.owner.call(1, "list_tabs")["tabs"])):
            tab = win.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
            # An API tab has no process until one runs; each gets a shell that can say its pid.
            win.owner.call(1, "run", tab_id=tab, argv=["bash", "-i"], cwd=str(win.home))
        time.sleep(1)
        tabs = [tab["tab_id"] for tab in win.owner.call(1, "list_tabs")["tabs"]]
        pids = [win_pid(win, tab) for tab in tabs]
        win.open_settings("Sessions")
        row = need(win.settings_row("max_terminals"), "no max_terminals row")
        choose(win, row[1], 8)
        wait(lambda: win.config_values().get("max_terminals") == 8, 5)
        time.sleep(1)
        expect.equal("the 12 shells", [win_pid(win, tab) for tab in tabs], pids)
        error = error_of(raw_call(win.owner, 1, "open_tab", rows=24, cols=80, allow_agent=True))
        expect.equal("13th", error, ("resource_limit", limit_text(8)))


def s18(suite: Sessions, expect: Expect) -> None:
    with suite.headless({"scrollback_lines": 100000}) as h:
        tab = h.tab()
        time.sleep(1)
        h.send(tab, f"seq 1 120000; {END_COMMAND}\r")
        need(wait(lambda: END_MARK in h.screen(tab), 90), "seq did not end")
        retained(h, tab, 100000, 120000, expect)


def s20(suite: Sessions, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "detached_window": "never", **EVERY_TAB}) as a:
        (alpha,) = make(a.owner, "alpha")
        b = second_window(a)
        click_row(a, "alpha")
        click_row(b, "alpha")
        entry = next(
            (c for c in row_menu(b, "alpha") if c.get("label") == "Detach other clients"),
            None,
        )
        expect.that(entry is not None and entry.get("enabled") is False, f"menu entry {entry}")
        b.key("Escape")
        error = error_of(raw_call(b.owner, 3, "session_detach_others", tab_id=alpha))
        expect.equal("op", error, ("invalid_request", 'detached_window is "never"'))
        time.sleep(1)
        expect.equal("A", active_name(a), "alpha")
        expect.equal("B", active_name(b), "alpha")


def s21(suite: Sessions, expect: Expect) -> None:
    labels: dict[bool, list[str]] = {}
    for value in (True, False):
        with suite.window({"tab_style": "vertical", "session_menu_entries": value}) as win:
            make(win.owner, "alpha")
            until(
                lambda win=win: any(r.get("text") == "alpha" and shown(r) for r in win.rows_by_tab().values()),
                "the alpha row",
                5,
            )
            labels[value] = [str(c.get("label")) for c in row_menu(win, "alpha")]
            if value:
                copy_entry = next(
                    (c for c in win.buttons() if c.get("label") == "Copy attach command"),
                    None,
                )
                if copy_entry:
                    win.click_control(copy_entry)
                    time.sleep(0.5)
                    clip = subprocess.run(
                        ["xclip", "-o", "-selection", "clipboard"],
                        env=win.env,
                        capture_output=True,
                        text=True,
                        check=False,
                    ).stdout
                    expect.equal("clipboard", clip, "boltty-cli attach alpha")
            win.key("Escape")
    entries = ("Copy attach command", "Detach other clients")
    expect.that(all(e in labels[True] for e in entries), f"on: {labels[True]}")
    expect.that(not any(e in labels[False] for e in entries), f"off: {labels[False]}")
    expect.equal(
        "the rest of the menu",
        [x for x in labels[True] if x not in entries],
        labels[False],
    )


# ---------------------------------------------------------------- attacks


def x1(suite: Sessions, expect: Expect) -> None:
    try:
        pwd.getpwnam(SECOND_USER)
    except KeyError:
        raise Manual("no second account") from None
    with suite.headless() as h:
        # "unreachable": the connect itself failed; "closed": the server took the connection and closed it (an empty
        # read or a reset) without answering; "answered N": N bytes came back.
        script = (
            "import socket,sys; s=socket.socket(socket.AF_UNIX); s.settimeout(3)\n"
            "try:\n s.connect(sys.argv[1])\nexcept OSError as e:\n print('unreachable', e); sys.exit()\n"
            'try:\n s.sendall(b\'{"v":1,"id":"1","op":"list_tabs"}\\n\'); got=s.recv(4096)\n'
            "except OSError as e:\n print('closed', e); sys.exit()\n"
            "print('answered', len(got)) if got else print('closed')\n"
        )
        # The gates' work folders sit in a folder only this user may enter, so the opened case reaches the server's
        # socket through a hard link in a folder every user may enter: then only the server's own check stands
        # between the second account and an answer.
        if not REPO_TMP:
            raise Manual("X1 needs BOLTTY_GATE_SHARED_TMP: a folder every user may enter, on the gates' file system")
        opened_dir = Path(tempfile.mkdtemp(prefix="x1-", dir=REPO_TMP))
        try:
            opened_dir.chmod(0o777)
            link = opened_dir / "s"
            for opened in (False, True):
                target = h.sock
                if opened:
                    h.sock.chmod(0o777)
                    os.link(h.sock, link)
                    target = link
                got = subprocess.run(
                    [
                        "sudo",
                        "-n",
                        "-u",
                        SECOND_USER,
                        "python3",
                        "-c",
                        script,
                        str(target),
                    ],
                    capture_output=True,
                    text=True,
                    check=False,
                    cwd="/",
                ).stdout.strip()
                if opened:
                    need(
                        not got.startswith("unreachable"),
                        f"the opened socket was unreachable for {SECOND_USER}: {got}",
                    )
                expect.that(
                    got.startswith(("unreachable", "closed")),
                    f"socket {'opened' if opened else 'private'}: {got}",
                )
        finally:
            shutil.rmtree(opened_dir, ignore_errors=True)


def x3(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        flood = h.home / "flood.py"
        flood.write_text(
            "import json,os,socket,time\nserved=0\nconns=[]\n"
            "for n in range(200):\n s=socket.socket(socket.AF_UNIX)\n"
            " try:\n  s.connect(os.environ['BOLTTY_SOCKET']); s.settimeout(2)\n"
            '  s.sendall(b\'{"v":1,"id":"1","op":"list_tabs"}\\n\'); r=s.makefile(\'rb\').readline()\n'
            "  served+= b'\"ok\":true' in r\n except OSError: pass\n conns.append(s)\n"
            "open(os.path.expanduser('~/flood.out'),'w').write(str(served)); time.sleep(20)\n",
            encoding="utf-8",
        )
        h.tab(["python3", str(flood)])
        slow = 0.0
        end = time.monotonic() + 8
        while time.monotonic() < end:
            started = time.monotonic()
            h.owner.call(3, "workspace_get")
            raw_call(h.owner, 3, "session_list")
            slow = max(slow, time.monotonic() - started)
            time.sleep(0.2)
        expect.that(slow < 1.0, f"the owner waited {slow:.2f} s")
        out = h.home / "flood.out"
        until(out.exists, "the flood's count", 30)
        expect.that(
            int(out.read_text() or 0) <= AGENT_LIMIT,
            f"{out.read_text()} connections served",
        )
        expect.that(
            raw_call(h.owner, 3, "session_list").get("ok") is True,
            "session_list does not answer",
        )


def x4(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        count = len(h.tabs())
        bad = h.home / "bad.py"
        bad.write_text(
            "import os,socket,time\n"
            "def conn():\n s=socket.socket(socket.AF_UNIX); s.connect(os.environ['BOLTTY_SOCKET']); s.settimeout(5); return s\n"
            "out=open(os.path.expanduser('~/bad.out'),'w')\n"
            "for payload in [b'x'*(2<<20)+b'\\n', b'{\"v\":1,', b'{broken\\n',\n"
            '  (\'{"v":3,"id":"1","op":"session_new","name":"\'+\'a\'*(1<<20)+\'"}\\n\').encode()]:\n'
            " s=conn()\n try:\n  s.sendall(payload)\n  if payload.endswith(b','): time.sleep(10)\n"
            "  out.write(repr(s.recv(200)[:80])+'\\n')\n except OSError as e: out.write('closed '+str(e)+'\\n')\n"
            " out.flush()\nout.write('done\\n')\n",
            encoding="utf-8",
        )
        h.tab(["python3", str(bad)])
        out = h.home / "bad.out"
        until(
            lambda: out.exists() and out.read_text().endswith("done\n"),
            "the bad client",
            40,
        )
        expect.that(h.owner.call(3, "workspace_get") is not None, "the owner is not served")
        expect.equal("terminals", len(h.tabs()), count + 1)
        listing = raw_call(h.owner, 3, "session_list")
        expect.that(
            listing.get("ok") is True and not names(listing.get("result") or {}),
            f"sessions after the attack: {listing}",
        )


def x5(suite: Sessions, expect: Expect) -> None:
    need(LIMITS, "the limits are not measured yet (runs/sessions-measure)")
    with suite.headless() as h:
        cat = h.tab()
        time.sleep(1)
        h.send(cat, "cat\r")
        rss = h.rss()
        h.tab(
            [
                "python3",
                "-c",
                FLOOD_REQUESTS,
            ]
        )
        time.sleep(1)
        worst = 0.0
        for n in range(15):
            # The screen read masks a word's last character: look for the marker without it.
            marker = f"e{n:02d}x"
            started = time.monotonic()
            h.send(cat, marker)
            # Looked for without a pause: the usual one between two looks is longer than the limit.
            while marker[:-1] not in h.screen(cat):
                need(time.monotonic() - started < 5, "no echo within 5 s")
            worst = max(worst, (time.monotonic() - started) * 1000)
            h.send(cat, "\r")
            time.sleep(0.2)
        print(f"measured X5: worst echo of 15 keys {worst:.1f} ms", flush=True)
        expect.that(worst <= LIMITS["echo_ms"], f"echo {worst:.0f} ms under the flood")
        time.sleep(10)
        expect.that(h.rss() - rss <= LIMITS["flood_growth_kib"], f"RSS grew {h.rss() - rss} KiB")


def x8(suite: Sessions, expect: Expect) -> None:
    with suite.headless() as h:
        token = Path(str(h.sock) + ".owner").read_text().strip()
        make(h.owner, "alpha")
        h.pane_client([{"v": 1, "op": "list_tabs"}, {"v": 1, "op": "session_list"}])
        time.sleep(1)
        found = [
            str(p.relative_to(h.work))
            for p in h.work.rglob("*")
            if p.is_file() and p.name != "s.owner" and token.encode() in p.read_bytes()
        ]
        expect.equal("files holding the token", found, [])


# ---------------------------------------------------------------- the runner

CHECKS: dict[str, tuple[str, Callable[[Sessions, Expect], None]]] = {
    "F1": ("server", f1),
    "F2": ("pane-client", f2),
    "F3": ("two-windows", f3),
    "F4": ("config-error", f4),
    "N1": ("create", n1),
    "N2": ("unique", n2),
    "N3": ("refused-names", n3),
    "N4": ("names-are-data", n4),
    "N5": ("exact-lookup", n5),
    "N6": ("own-view", n6),
    "N7": ("size-follows-typer", n7),
    "N8": ("detach-others", n8),
    "N9": ("survives-windows", n9),
    "N10": ("terminal-limit", n10),
    "N11": ("scrollback", n11),
    "N12": ("cost", n12),
    "N13": ("old-window", n13),
    "N14": ("client-ids", n14),
    "S0": ("settings-rows", s0),
    "S11": ("session-list", s11),
    "S13": ("plain-names", s13),
    "S14": ("title-and-handle", s14),
    "S16": ("pane-size-values", s16),
    "S17": ("terminal-limit-values", s17),
    "S18": ("scrollback-values", s18),
    "S20": ("never-detach", s20),
    "S21": ("menu-entries", s21),
    "X1": ("other-user", x1),
    "X3": ("connection-flood", x3),
    "X4": ("bad-requests", x4),
    "X5": ("request-flood", x5),
    "X8": ("token-nowhere", x8),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "name-not-unique": ["N2"],
    "name-keeps-bidi": ["N3"],
    "create-cleans-name": ["N3"],
    "name-prefix-lookup": ["N5"],
    "shared-view": ["N6"],
    "size-first-client": ["N7"],
    "detach-ends-shell": ["N8"],
    "terminals-fixed-64": ["N10"],
    "restore-walks-sessions": ["N12"],
    "handles-uncounted": ["S14"],
    "connections-fixed": ["S17"],
    "scrollback-fixed": ["N11"],
    "pane-gets-titles": ["S11"],
    "pane-unbounded": ["X3"],
    "token-in-log": ["X8"],
    "session-setting-ignored": ["N10", "N11", "S11", "S13", "S14", "S16", "S17", "S18", "S20", "S21"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument(
        "--app",
        default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"),
    )
    parser.add_argument(
        "--server",
        help="the server program (boltty-server once the programs are split); default: the window program",
    )
    parser.add_argument("--old-window", help="the window of the last 2.0 release, for N13")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--manual-ok", action="store_true", help="a MANUAL line does not fail the run")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"gate-sessions-p1: FAIL no window binary at {app}")
        return 1
    server = Path(arguments.server).resolve() if arguments.server else None
    if server is not None and not server.is_file():
        print(f"gate-sessions-p1: FAIL no server binary at {server}")
        return 1
    suite = Sessions(app, server, arguments.fault, arguments.keep, "sp")
    suite.old_window = arguments.old_window
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    code = suite.finish("gate-sessions-p1")
    if suite.manual and not arguments.manual_ok and code == 0:
        print(f"gate-sessions-p1: FAIL MANUAL {' '.join(suite.manual)}")
        return 1
    return code


if __name__ == "__main__":
    sys.exit(main())
