#!/usr/bin/env python3
"""Handover gate: a session server update that keeps the shells (designs/gates-handover.md).

Usage: gate_handover.py [--app WINDOW] [--server SERVER] [--cli CLI] [--old-server PATH] [--samples DIR]
                        [--fault NAME] [--only U1,U2] [--limits] [--systemd] [--keep] [--manual-ok]

The server replaces itself in its own process with the build at its own path, so every check starts its server from
a copy in the check's own folder and replaces that file (a fresh copy, or a shell script that plants a bad build).
Every run is on private servers, sockets, HOME and config under the run's temporary folder (TMPDIR, which the gate
environment sets to a short temporary folder), under the gate lock; nothing touches the user's own server. The window program
(--app, else $BOLTTY_BIN, else target/release/boltty) and the server program (--server, else the window
program, started with --server) are copied side by side first. --cli is the program with `update-server` (U10, S3).

The contract read here (fixed 2026-12-05):
  owner v3   update_server {end_shells?}: any other field is invalid_request "unknown field <name>"; a program from a
             pane, or detached from one, gets permission_denied. Success: {updating: true, pid, panes, from, to},
             sent before the exec; the connection closes and the same pid answers hello within 5 s.
  refusals   code update_refused, nothing changes: "An agent in Blocks view is running in pane <tab id>; update
             between its turns." | "The new server could not take over: <reason>. Nothing changed." | "The new server
             reads state version <a>; this server wrote version <b>. Nothing changed." | "An update is already
             running." | "No <program> at <path>. Nothing changed." | with keep_shells_on_upgrade off and no
             end_shells: "This update ends N shells (M with a running command)."
  check      `<exe> --check-state` reads the state on fd 3 (the new image itself is started as `<exe> <old
             arguments> --take-over FD`): exit 0 and stdout exactly "ok <version>"; a newer version:
             exit 1, stderr "state version V is newer than this build reads (1)"; damage: exit 1, a line starting
             "state unreadable: ". State only in a memfd named boltty-handover; no file; no token in argv or environ.
  hello      server_pid; capability "handover"; state_format 10 (format 2 added started_from,
             8 the values kept on sessions, 9 the runs, 10 resume reports). Samples: crates/boltty-core/tests/handover/*.state,
             magic BOLTTYHS then the version as a little-endian u32.
  faults     BOLTTY_CONTROL_FAULT, a control-faults build (kept across the exec): handover-skip-mode,
             handover-drop-parser, handover-skip-check,
             handover-honour-path, handover-state-file, handover-leak-fd, handover-token-in-env,
             handover-ignore-acp, handover-setting-ignored.

Checks, expected results fixed before the build:
Normal use:
  U1  three shells, one printing C<k> every 100 ms, a fourth tab running `sh -c 'sleep 3; exit 7'`; update: reply
      updating with the same pid; /proc/PID/exe is the new file; every shell alive with the server as parent; history
      plus screen hold every C<k> once, in order, 20 or more after the update; the command's exit code 7
  U2  alt screen, bracketed paste, app cursor and mouse set by a program; tabs named alpha, beta, "build 2"; beta's
      agent access denied; AI features off; revoke latched: hello, list_tabs, workspace_get, agent_look, status and
      per tab snapshot, history, terminal_info, input_state, permission_get identical before and after; then paste
      "x" reaches the program as 1b5b3230307e781b5b3230317e and Up as 1b4f41
  U3  a program writes ESC [ 3, the update runs, it writes 1mRED ESC [0m: the cells of RED equal those of a reference
      `ESC[31mRED ESC[0m`, and the row reads exactly RED
  U7  every saved sample: `--check-state` exit 0, stdout "ok <its version>"; the newest is the build's state_format; a
      copy with version 999: exit 1 and the exact newer-version line; a copy cut in half: exit 1, "state unreadable: "
  U9  a window with two tabs: within 5 s the same two tabs and the window back on the server (a tab's "clients",
      read on a connection named gate-u9-watch, at least 1 again, as before the update), then text typed in the
      window reaches the shell, no notice holds "restarted"; and its session-client landmark (client and window
      group) is the same as before the update, both non-empty
  U16 a window with two tabs: 5 update-server runs and 5 `boltty-cli server restart` runs; after each, the window's
      reconnect gap, from the new server answering a fresh hello (its "image" not the one before: the old server
      still answers for a moment after the update reply) to the window counted as a client again
      (gate-u9-watch), both polled every 2 ms, is at most 100 ms in every run (Y319 C targets about 10 ms; before it
      about 1 s). The clock starts at the update reply, or for a restart when the old server stops answering (the
      command runs in the background); the server's own start (from there to its first answer) is printed, not
      limited: it is not the window's gap (corrected 2026-12-18 before the gate was proven; it first timed from the
      update reply and the restart command's return).
  U16b the same 5 updates (and 5 restarts, printed only) with 6 more tabs, each opened with v1 open_tab and run argv
      ["sleep", "600"] (the pane's process is the program, no shell marks a command: the server names its running
      program from its processes when it saves after a takeover); the new server's start, from the update reply to the
      first answer from the new image, is at most 50 ms in every update, with restore_layout on (the save after a
      takeover runs only with it) (before the trim a scan of every process per
      such pane: about 110 ms with 6 tabs at about 1,000 processes; after it about 8 ms, measured 2026-12-18). The
      window's part is U16's limit and is only printed here.
  U17 (BOLTTY_GATE_HOLD_RECONNECT_MS=800, a control-faults hook that holds the window off the socket) a line typed in
      the input bar and sent with Enter during the gap: 3 s after the window is back the bar still holds exactly that
      line and no pane shows its output; Enter then runs it, its output showing exactly once
  U18 (the same hold) a raw-mode program in the pane that writes every byte it reads to a file: "pre" typed before the
      update, "gapkeys42" typed during the gap (the window not yet back when the typing ends); 2 s after the window is
      back the file holds exactly "pregapkeys42"
  U19 (BOLTTY_GATE_HOLD_RECONNECT_MS=2000, past the 1 s / 4 KiB bound on held keys) the same program: "pre" before
      the update, "dropped9" (8 keys) typed at the start of the gap; 2 s after the window is back the file holds
      exactly "pre", and a pane-notice reads exactly "8 keys typed while reconnecting were not sent"
  U16c (Y320 A: the window relinks all its panes in one round after an update) at 1, 7 and 20 tabs (idle shells), 5
      update-server runs each: the window's part, from the new image's first answer to the window counted as a client
      again (as U16 measures it), has a median of at most 10 ms over each tab count's runs, the worst printed (Marc
      asked for about 10 ms; a rare clean run reaches 12 ms, so one run does not decide; before it 44-96 ms,
      growing with tabs, and with the server's own trim the per-pane path still takes 17-21 ms at 20 tabs, measured
      2026-12-18)
  U16d (the window's own thread busy does not hold the reconnect) BOLTTY_GATE_HOLD_PLAN_MS=400, a control-faults hook
      that holds the window's thread 400 ms inside each refresh of the reconnect plan; 7 tabs (idle shells), 10
      update-server runs, spaced 0.13 to 0.71 s apart so they land at every point of the refresh cycle: the window's
      part, as U16c measures it, has a median of at most 10 ms and a worst of at most 50 ms (an update that waits for
      a held refresh takes up to 400 ms)
Refusals:
  U4  the server file replaced by a script that (a) exits 1, (b) kills itself with SIGSEGV, (c) prints "ok 2": the
      exact refusal ("The new server reads state version 2; this server wrote version N. ...", N the state
      format); same pid, the old image (inode of /proc/PID/exe), shells alive and answering
  U5  from a pane (with the token) and from a setsid child of one: auth and update_server refused, permission_denied;
      as owner with path, argv, exe: invalid_request "unknown field <name>"; nothing changes
  U10 a 2.0 server and --cli update-server: exit 1, stderr holds "cannot keep shells"; server and shell pids unchanged
  U11 a fake ACP agent started and prompted in tab T: the exact refusal naming T; the agent and the image unchanged
  U14 two update_server at once while the new build's check is slowed by 1 s: one updating, the other "An update is
      already running."; the same pid answers after
  U15 the server file removed: "No <program> at <path>. Nothing changed."; nothing changes
Attacks:
  U6  during U1: no file under the run folder, TMPDIR or /dev/shm written since the update began holds the marker
      printed before it or the owner token; files in the server's restore folder ($XDG_STATE_HOME/boltty/restore,
      which keeps pane output on purpose since 2.1) are checked for the token only
  U12 after U1, and in a tab opened after it: no shell holds memfd:boltty-handover, /dev/ptmx or the listening socket
  U13 after U1: the token is in neither /proc/PID/cmdline nor /proc/PID/environ; the token file is mode 0600; it
      authenticates
Limits:
  L1  (--limits) 64 terminals with 10,000 lines of 200 columns: hello within 15 s; each last history line unchanged;
      RSS after at most 1.25 x before + 16 MiB
  U8  (--systemd, microlara only; MANUAL elsewhere, never a pass) under a user systemd unit: MainPID unchanged, active,
      a pane's application cursor and bracketed paste modes unchanged; afterwards the unit is gone
started_from through an update (format 2):
  H1  new -s x from pane P, then an update keeping shells: x's started_from P, the side tab's "from <title>" mark and
      the started-from line kept
  H2  (--release-build) the 2.1.0 release's server updated to this build: same pid, shells kept, x without
      started_from (format 1 carries none)
  H3  (--release-build) this build's server updated to 2.1.0: "The new server could not take over: state version 10 is
      newer than this build reads (1) (exit 1). Nothing changed."; image and shells as before
  H4  --check-state on v1.state and v2.state: ok 1, ok 2
  H5  (--tree) cargo test -p boltty-core handover in the checkout under test passes
  H6  hello's state_format is 10
Setting keep_shells_on_upgrade:
  S1  written as true: an update keeps three shells (same pids, server their parent)
  S2  false, window, three shells, one running sleep 60: the palette's "Update the session server" shows "This update
      ends 3 shells (1 with a running command)" and the restore line; Enter keeps, then Esc keeps (pids and image
      unchanged); "End shells and update": new shells, names back (restore_layout on); with restore_layout off the
      line "Nothing comes back: ..." and no named tab comes back
  S3b restore_layout on, three named tabs: `boltty-cli server stop`: the shells end and layout.json still names
      alpha, beta and "build 2" (no empty save while shells end)
  S3  false, no end_shells: update_refused "This update ends 3 shells (1 with a running command)."; the cli exits 1
      with the three mockup lines; pids unchanged; with end_shells: the old shell pids end, the server serves and
      layout.json still names the three tabs

Planted faults (BOLTTY_CONTROL_FAULT), each with the checks that must FAIL; all others PASS on a finished build:
  handover-skip-mode U2          handover-drop-parser U3        handover-skip-check U4      handover-honour-path U5
  handover-state-file U6         handover-leak-fd U12           handover-token-in-env U13   handover-ignore-acp U11
  handover-setting-ignored S2 S3  handover-no-layout-hold S3 (the end-shells path)
  end-shells-new-pid S2 (the fresh start after end_shells forks a second reaper, so the server takes a new pid)
  window-reconnect-unnamed U9 (the window reconnects after an update with a bare hello, naming no client)
  client-no-close-watch U16 (the client notices a closed connection only when a request fails)
  session-members-full-scan U16b (the new server's start-up scans every session for each pane, as before the trim)
  input-cleared-on-failed-send U17   gap-keys-dropped U18   gap-keys-twice U18 (the held keys go out twice)
  relink-per-pane U16c (after an update the window relinks its panes one round each, as before Y320)
  watch-hops-to-window U16d (the reconnect watch refreshes its plan on the window's thread and waits for it, as 2.5.0)
  layout-save-not-held S3b (the stop's hold; on a build without restore after a restart it fails S3 too, as the
  end-shells update then leaves the emptied file; with restore the new build saves the restored tabs again)
On 2.0.x (no handover): every check FAILs.

Prints "PASS Xn name", "FAIL Xn name: why" or "MANUAL Xn: why" per check, then "gate-handover: PASS" (exit 0) or
"gate-handover: FAIL ..." (exit 1). A MANUAL line is not a pass: with one, the gate prints FAIL unless --manual-ok.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import secrets
import shutil
import signal
import struct
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from gate_sessions_p1 import Headless, Manual, Sessions, error_of, front, raw_call
from pane_gate_kit import Conn, Expect, Fail, PaneWindow, need, take_lock, until, wait

GATE = "gate-handover"
FAKE_ACP = REPO / "scripts/agent-view/fake_acp_agent.py"
# The handover state format this build writes and reads (2 added started_from; 6 carries session logs and runner
# sessions; 7 window groups). Fixed here, never read from the build under test.
STATE_FORMAT = 10
NOT_TAKEN = "The new server could not take over: "
UNCHANGED = "Nothing changed."
BUSY = "An update is already running."
# keep_shells_on_upgrade off: the approved mockup's (mockups/sessions.html) texts.
ENDS = "This update ends 3 shells (1 with a running command)"
BACK_ON = (
    "Tabs, names, folders and their saved output come back with new shells; only the programs you listed start again."
)
BACK_OFF = "Nothing comes back: “Restore layout” is off, so tabs and names are not restored either."
CLI_ON = [
    "boltty-cli: this update ends 3 shells (1 with a running command).",
    "Tabs, names and folders come back with new shells.",
    "Nothing was changed. To go ahead: boltty-cli update-server --end-shells",
]
PASTE_BYTES = "1b5b3230307e781b5b3230317e"
UP_BYTES = "1b4f41"
COUNTER = "i=0; while :; do echo C$i; i=$((i+1)); sleep 0.1; done\r"
# A program that turns on alt screen, bracketed paste, app cursor and mouse reporting, then logs every byte it reads
# as hex, one chunk per line.
MODES_PROGRAM = r"""
import os, sys, termios, tty
log = open(sys.argv[1], "a")
tty.setraw(0)
os.write(1, b"\x1b[?1049h\x1b[?2004h\x1b[?1h\x1b[?1000hMODES-SET")
while True:
    data = os.read(0, 4096)
    log.write(data.hex() + "\n"); log.flush()
"""
# Half an SGR sequence, a pause long enough for the update, then the rest.
SPLIT_PROGRAM = r"""
import os, time
os.write(1, b"\x1b[3"); time.sleep(4); os.write(1, b"1mRED\x1b[0m\r\n"); time.sleep(120)
"""


# ---------------------------------------------------------------- servers that can be updated


class Server(Headless):
    """A private server started from its own copy of the server program, so the gate can replace that file."""

    def __init__(self, source: Path, folder: Path, fault: str | None, config: dict[str, Any] | None) -> None:
        bin_dir = folder / "bin"
        bin_dir.mkdir(parents=True)
        self.source = source
        self.exe = bin_dir / source.name
        shutil.copy2(source, self.exe)
        work = folder / "srv"
        work.mkdir()
        super().__init__(self.exe, work, fault, config)
        self.token = Path(str(self.sock) + ".owner").read_text().strip()

    def fresh_build(self) -> int:
        """Puts a fresh copy of the server program at the server's path (a new inode); returns that inode."""
        staged = self.exe.with_name(".staged")
        shutil.copy2(self.source, staged)
        os.replace(staged, self.exe)
        return self.exe.stat().st_ino

    def plant(self, script: str) -> None:
        """Puts a shell script at the server's path, as a bad new build."""
        staged = self.exe.with_name(".staged")
        staged.write_text(script, encoding="utf-8")
        staged.chmod(0o755)
        os.replace(staged, self.exe)

    def image(self) -> int:
        """The inode of the program the server process runs now."""
        return os.stat(f"/proc/{self.pid}/exe").st_ino

    def update(self, limit: float = 5.0, **arguments: Any) -> dict[str, Any]:
        """Asks for the update; after a success reconnects the owner connection to the same pid within `limit`."""
        reply = raw_call(self.owner, 3, "update_server", **arguments)
        if reply.get("ok") is True:
            self.owner = reconnect(self.sock, self.token, self.pid, limit)
        return reply

    def connect(self) -> Conn:
        conn = Conn(self.sock)
        conn.call(3, "auth", token=self.token)
        return conn


def reconnect(sock: Path, token: str, pid: int, limit: float, old: str | None = None) -> Conn:
    """An owner connection to the server at `sock`, which must answer hello with `pid` within `limit` seconds. With
    `old`, the image it named before, only once it names another: a server that ends its shells still answers for a
    moment while it finishes its files, and that connection goes when it is replaced."""
    deadline = time.monotonic() + limit
    last = "no answer"
    while time.monotonic() < deadline:
        try:
            conn = Conn(sock)
            conn.call(3, "auth", token=token)
            hello = conn.call(3, "hello")
            got = int(hello["server_pid"])
            if got == pid and (old is None or str(hello.get("image") or "") != old):
                return conn
            last = f"pid {got}, want {pid}" if got != pid else "the old server still answers"
        except Exception as error:  # noqa: BLE001  (any failure means: not serving yet)
            last = repr(error)
        time.sleep(0.1)
    raise_fail(f"the server does not serve again within {limit} s: {last}")
    raise AssertionError  # unreachable: raise_fail raises


def raise_fail(text: str) -> None:
    need(False, text)


def alive(pid: int | str) -> bool:
    return Path(f"/proc/{pid}").exists() and "zombie" not in Path(f"/proc/{pid}/status").read_text().lower()


def parent_of(pid: int | str) -> int:
    return int(Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[1])


def owner_call(conn: Conn, version: int, op: str, **arguments: Any) -> Any:
    """The result, or the error as {"error": ...}, so a comparison sees failures too."""
    reply = raw_call(conn, version, op, **arguments)
    return reply.get("result") if reply.get("ok") is True else {"error": reply.get("error")}


def snapshot_rows(conn: Conn, tab: str) -> list[str]:
    snap = owner_call(conn, 3, "snapshot", tab_id=tab)
    snap = snap.get("snapshot", snap) if isinstance(snap, dict) else {}
    cells, cols = snap.get("cells") or [], int(snap.get("cols") or 1)
    return ["".join(str(c.get("ch", " ")) for c in cells[r : r + cols]).rstrip() for r in range(0, len(cells), cols)]


def snapshot_cells(conn: Conn, tab: str) -> tuple[list[dict], int]:
    snap = owner_call(conn, 3, "snapshot", tab_id=tab)
    snap = snap.get("snapshot", snap) if isinstance(snap, dict) else {}
    return list(snap.get("cells") or []), int(snap.get("cols") or 1)


def program_tab(h: Server, argv: list[str]) -> str:
    """A tab whose process is `argv` (no shell)."""
    tab = h.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
    h.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(h.home))
    return tab


def files_since(roots: list[Path], since: float) -> list[Path]:
    found = []
    for root in roots:
        if not root.exists():
            continue
        for path in root.rglob("*"):
            try:
                if path.is_file() and not path.is_symlink() and path.stat().st_mtime >= since:
                    found.append(path)
            except OSError:
                continue
    return found


def socket_inode(path: Path) -> str | None:
    """The inode of the listening Unix socket bound at `path`, from /proc/net/unix."""
    for line in Path("/proc/net/unix").read_text().splitlines()[1:]:
        fields = line.split()
        if len(fields) >= 8 and fields[7] == str(path):
            return fields[6]
    return None


def fd_targets(pid: int | str) -> list[str]:
    out = []
    folder = Path(f"/proc/{pid}/fd")
    for entry in folder.iterdir() if folder.exists() else []:
        try:
            out.append(os.readlink(entry))
        except OSError:
            continue
    return out


def children(pid: int | str) -> list[int]:
    """Every descendant of `pid`."""
    found, queue = [], [int(pid)]
    while queue:
        current = queue.pop()
        path = Path(f"/proc/{current}/task/{current}/children")
        kids = [int(k) for k in path.read_text().split()] if path.exists() else []
        found += kids
        queue += kids
    return found


# ---------------------------------------------------------------- the suite


class Handover(Sessions):
    def __init__(self, *arguments: Any) -> None:
        super().__init__(*arguments)
        self.cli: Path | None = None
        self.old_server: Path | None = None
        self.samples = REPO / "crates/boltty-core/tests/handover"
        self.release: Path | None = None
        self.tree: Path | None = None
        self.systemd = False
        self.limits = False
        self.u1: dict[str, Any] | None = None

    @contextmanager
    def server(self, config: dict[str, Any] | None = None) -> Iterator[Server]:
        folder = self.folder()
        h = Server(self.server_app, folder, self.fault, config)
        try:
            yield h
        finally:
            h.close()
            if not self.keep:
                shutil.rmtree(folder, ignore_errors=True)

    @contextmanager
    def window_on(self, config: dict[str, Any]) -> Iterator[PaneWindow]:
        extra = {"BOLTTY_CONTROL_FAULT": self.fault} if self.fault else {}
        with self.window(config, extra_env=extra) as win:
            yield win


def send_update(win: PaneWindow) -> tuple[dict[str, Any], float]:
    """Puts a fresh build at the path of the window's server and asks for the update over the gate's own owner
    connection, without waiting for the server to come back: (the reply, the moment it arrived). The connection then
    needs reconnect_owner."""
    pid = int(win.owner.call(3, "hello")["server_pid"])
    path = Path(os.readlink(f"/proc/{pid}/exe").removesuffix(" (deleted)"))
    staged = path.with_name(".staged")
    shutil.copy2(path, staged)
    os.replace(staged, path)
    reply = raw_call(win.owner, 3, "update_server")
    return reply, time.monotonic()


def reconnect_owner(win: PaneWindow, pid: int) -> None:
    """The gate's owner connection again, to the server with `pid` (an update or a handover keeps the pid)."""
    sock = win.work / "window.sock"
    win.owner = reconnect(sock, Path(str(sock) + ".owner").read_text().strip(), pid, 5.0)


def update_window_server(suite: Handover, win: PaneWindow, **arguments: Any) -> tuple[dict[str, Any], int]:
    """Puts a fresh build at the path of the window's server and asks for the update over the window's owner
    connection; returns the reply and the server's pid."""
    pid = int(win.owner.call(3, "hello")["server_pid"])
    path = Path(os.readlink(f"/proc/{pid}/exe").removesuffix(" (deleted)"))
    # A fresh copy of the very program the server runs (a window may run itself as its server): a new inode.
    staged = path.with_name(".staged")
    shutil.copy2(path, staged)
    os.replace(staged, path)
    sock = win.work / "window.sock"
    token = Path(str(sock) + ".owner").read_text().strip()
    reply = raw_call(win.owner, 3, "update_server", **arguments)
    if reply.get("ok") is True:
        win.owner = reconnect(sock, token, pid, 5.0)
    return reply, pid


# ---------------------------------------------------------------- normal use


def run_u1(suite: Handover) -> dict[str, Any]:
    """The shared run of U1, U6, U12 and U13: one update with a counter running, observed from every side."""
    if suite.u1 is not None:
        return suite.u1
    seen: dict[str, Any] = {"error": None}
    suite.u1 = seen
    folder = suite.folder()
    h = Server(suite.server_app, folder, suite.fault, None)
    try:
        shells = [h.tab() for _ in range(3)]
        time.sleep(1)
        pids = [h.pid_of(tab) for tab in shells]
        waiter = h.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
        command = h.owner.call(1, "run", tab_id=waiter, argv=["sh", "-c", "sleep 3; exit 7"], cwd=str(h.home))
        mark = "HANDOVER-" + secrets.token_hex(8)
        # The marker is printed, never typed, so only the output holds it whole.
        h.send(shells[2], f"printf '%s%s\\n' HANDOVER- {mark.removeprefix('HANDOVER-')}\r")
        h.send(shells[0], COUNTER)
        time.sleep(1.5)
        before = max(counter_numbers(h, shells[0]) or [-1])
        inode = h.fresh_build()
        started = time.time()
        reply = h.update()
        seen.update(reply=reply, pid=h.pid, inode=inode, image=h.image(), pids=pids, before=before)
        seen["parents"] = {pid: parent_of(pid) if alive(pid) else None for pid in pids}
        time.sleep(3.5)
        # Stop the counter and let the pane go quiet before reading history and screen (no line moves between them).
        h.send(shells[0], "\x03")
        time.sleep(1.0)
        seen["numbers"] = counter_numbers(h, shells[0])
        seen["exit"] = owner_call(h.owner, 1, "get_exit_code", tab_id=waiter, command_id=command.get("command_id"))
        roots = [folder, Path(os.environ.get("TMPDIR", "/tmp")), Path("/dev/shm")]
        holding = []
        for path in files_since(roots, started - 0.5):
            try:
                data = path.read_bytes() if path.stat().st_size < 64 << 20 else b""
            except OSError:
                continue
            # The restore folder keeps each pane's output on purpose (masked, Settings > Sessions "After a restart"),
            # so the printed marker may be there; the owner token may not, there or anywhere.
            restore_file = "/boltty/restore/" in str(path)
            if (mark.encode() in data and not restore_file) or h.token.encode() in data:
                holding.append(str(path))
        seen["holding"] = holding
        listener = socket_inode(h.sock)
        late = h.tab()
        time.sleep(1)
        late_pid = h.pid_of(late)
        leaks = []
        for pid in [*pids, late_pid]:
            for target in fd_targets(pid):
                if (
                    "boltty-handover" in target
                    or target == "/dev/ptmx"
                    or (listener and target == f"socket:[{listener}]")
                ):
                    leaks.append(f"{pid}: {target}")
        seen["leaks"] = leaks
        seen["cmdline"] = Path(f"/proc/{h.pid}/cmdline").read_bytes()
        seen["environ"] = Path(f"/proc/{h.pid}/environ").read_bytes()
        seen["token_mode"] = Path(str(h.sock) + ".owner").stat().st_mode & 0o777
        try:
            h.connect()
            seen["auth"] = True
        except Exception as error:  # noqa: BLE001
            seen["auth"] = repr(error)
        seen["token"] = h.token
    except Exception as error:  # noqa: BLE001  (each check reports the run's failure as its own)
        seen["error"] = f"{type(error).__name__}: {error}"
    finally:
        h.close()
        if not suite.keep:
            shutil.rmtree(folder, ignore_errors=True)
    return seen


def counter_numbers(h: Server, tab: str) -> list[int]:
    lines = h.history_text(tab) + snapshot_rows(h.owner, tab)
    return [int(m.group(1)) for line in lines if (m := re.fullmatch(r"\s*C(\d+)\s*", line))]


def u1_ran(suite: Handover) -> dict[str, Any]:
    seen = run_u1(suite)
    need(seen.get("error") is None, f"the update run failed: {seen.get('error')}")
    # An attack check judges the state after a real update; without one it would pass on any build.
    need((seen.get("reply") or {}).get("ok") is True, f"no update happened: {seen.get('reply')}")
    return seen


def u1(suite: Handover, expect: Expect) -> None:
    seen = run_u1(suite)
    reply = seen.get("reply") or {}
    result = reply.get("result") or {}
    expect.that(
        reply.get("ok") is True and result.get("updating") is True and result.get("pid") == seen.get("pid"),
        f"reply {reply}",
    )
    need(seen.get("error") is None, f"the update run failed: {seen.get('error')}")
    expect.equal("the image is the new file", seen["image"], seen["inode"])
    expect.equal("shell parents", seen["parents"], {pid: seen["pid"] for pid in seen["pids"]})
    numbers = seen["numbers"]
    expect.that(
        bool(numbers) and numbers == list(range(numbers[0], numbers[0] + len(numbers))),
        f"counter not whole, once and in order: {numbers[:4]}...{numbers[-4:]} ({len(numbers)})",
    )
    expect.that(bool(numbers) and numbers[-1] >= seen["before"] + 20, f"{seen['before']} before, last {numbers[-1:]}")
    exit_code = seen["exit"] if isinstance(seen["exit"], dict) else {}
    expect.that(exit_code.get("done") is True and exit_code.get("exit_code") == 7, f"exit code {exit_code}")


def u2(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        log = h.home / "modes.log"
        program = program_tab(h, ["python3", "-c", MODES_PROGRAM, str(log)])
        beta, build = h.tab(), h.tab()
        until(lambda: "MODES-SET" in "".join(snapshot_rows(h.owner, program)), "the modes program starts", 10)
        time.sleep(0.5)
        for tab, name in ((program, "alpha"), (beta, "beta"), (build, "build 2")):
            h.owner.call(3, "tab_rename", tab_id=tab, name=name)
        h.owner.call(3, "permission_set", tab_id=beta, allow_agent=False)
        # The behaviour checks first run before the update, so a failure after it is the update's.
        need(typed(h, program, log) == (PASTE_BYTES, UP_BYTES), f"before the update: {typed(h, program, log)}")
        h.owner.call(4, "post_ai", enabled=True)
        h.owner.call(4, "revoke_all")
        tabs = [program, beta, build]
        # input_state is a live probe: "waiting" needs a second of quiet, so both readings come after 2.5 s of it.
        time.sleep(2.5)
        before = state(h, tabs)
        h.fresh_build()
        reply = h.update()
        need(reply.get("ok") is True, f"update: {reply}")
        time.sleep(2.5)
        after = state(h, tabs)
        before, after = comparable(before), comparable(after)
        differ = sorted(key for key in before if before[key] != after.get(key))
        expect.that(
            not differ, "differ after the update: " + "; ".join(delta(before[k], after.get(k), k) for k in differ)
        )
        raw_call(h.owner, 4, "post_ai", enabled=False)
        raw_call(h.owner, 4, "resume_agents")
        expect.equal("paste and Up after the update", typed(h, program, log), (PASTE_BYTES, UP_BYTES))


def comparable(value: Any) -> Any:
    """`value` without what is meant to change across an update: hello's build.executable names the running file
    (the new one, by design), as does hello's image; age_ms and uptime_ms are clock readings taken when asked."""
    if isinstance(value, dict):
        out = {key: comparable(item) for key, item in value.items() if key not in ("age_ms", "uptime_ms")}
        if isinstance(out.get("build"), dict):
            out["build"] = {key: item for key, item in out["build"].items() if key != "executable"}
        # hello's image names the running process image, which changes at every exec by design.
        out.pop("image", None)
        return out
    if isinstance(value, list):
        return [comparable(item) for item in value]
    return value


def delta(old: Any, new: Any, path: str) -> str:
    """The first places where two JSON values differ, as path: old -> new."""
    found: list[str] = []

    def walk(a: Any, b: Any, where: str) -> None:
        if len(found) >= 4:
            return
        if isinstance(a, dict) and isinstance(b, dict):
            for key in sorted(set(a) | set(b)):
                walk(a.get(key, "<absent>"), b.get(key, "<absent>"), f"{where}.{key}")
        elif isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
            for n, (x, y) in enumerate(zip(a, b, strict=True)):
                walk(x, y, f"{where}[{n}]")
        elif a != b:
            found.append(f"{where}: {json.dumps(a)[:120]} -> {json.dumps(b)[:120]}")

    walk(old, new, path)
    return ", ".join(found)


def typed(h: Server, tab: str, log: Path) -> tuple[str, str]:
    """What the modes program reads for a paste of "x" and for the Up key."""
    log.write_text("", encoding="utf-8")
    raw_call(h.owner, 4, "paste", tab_id=tab, text="x")
    wait(lambda: log.read_text().strip(), 3)
    paste = log.read_text().replace("\n", "")
    log.write_text("", encoding="utf-8")
    raw_call(h.owner, 4, "send_key", tab_id=tab, key="Up")
    wait(lambda: log.read_text().strip(), 3)
    return paste, log.read_text().replace("\n", "")


def state(h: Server, tabs: list[str]) -> dict[str, Any]:
    """Everything the owner can read of the server, per part."""
    parts: dict[str, Any] = {
        "hello": owner_call(h.owner, 3, "hello"),
        "list_tabs": owner_call(h.owner, 1, "list_tabs"),
        "workspace_get": owner_call(h.owner, 3, "workspace_get"),
        "agent_look": owner_call(h.owner, 3, "agent_look"),
        "status": owner_call(h.owner, 3, "status", tab_ids=tabs),
    }
    for tab in tabs:
        parts[f"snapshot {tab}"] = owner_call(h.owner, 3, "snapshot", tab_id=tab)
        parts[f"history {tab}"] = h.history_text(tab)
        parts[f"terminal_info {tab}"] = owner_call(h.owner, 3, "terminal_info", tab_id=tab)
        parts[f"input_state {tab}"] = owner_call(h.owner, 4, "input_state", tab_id=tab)
        parts[f"permission_get {tab}"] = owner_call(h.owner, 3, "permission_get", tab_id=tab)
    return parts


def u3(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        reference = program_tab(h, ["sh", "-c", "printf '\\033[31mRED\\033[0m\\r\\n'; sleep 120"])
        split = program_tab(h, ["python3", "-c", SPLIT_PROGRAM])
        time.sleep(1)
        h.fresh_build()
        reply = h.update()
        need(reply.get("ok") is True, f"update: {reply}")
        until(lambda: "RED" in "".join(snapshot_rows(h.owner, split)), "the split program's RED", 10)

        def red(tab: str) -> tuple[str, list[dict], dict]:
            """The row holding RED as text, the three cells of RED and the cell after them."""
            cells, cols = snapshot_cells(h.owner, tab)
            rows = [cells[r : r + cols] for r in range(0, len(cells), cols)]
            row = next((r for r in rows if "RED" in "".join(str(c.get("ch")) for c in r)), [])
            text = "".join(str(c.get("ch")) for c in row)
            at = text.find("RED")
            after = row[at + 3] if 0 <= at and at + 3 < len(row) else {}
            return text.strip(), row[at : at + 3] if at >= 0 else [], after

        _, want, plain = red(reference)
        got_text, got, _ = red(split)
        need(want and want[0].get("fg") != plain.get("fg"), "the reference RED is drawn in the default colour")
        expect.equal("the row", got_text, "RED")
        expect.equal("the cells of RED", got, want)


def u7(suite: Handover, expect: Expect) -> None:
    samples = sorted(suite.samples.glob("*.state")) if suite.samples.is_dir() else []
    need(samples, f"no saved state sample in {suite.samples}")
    versions = []
    work = suite.folder()
    for sample in samples:
        data = sample.read_bytes()
        need(data[:8] == b"BOLTTYHS", f"{sample.name} does not start with BOLTTYHS")
        version = struct.unpack("<I", data[8:12])[0]
        versions.append(version)
        code, out, _ = check_state(suite.server_app, sample)
        expect.equal(f"{sample.name}", (code, out), (0, f"ok {version}"))
    expect.equal("the newest sample's version", max(versions), STATE_FORMAT)
    newest = samples[versions.index(max(versions))].read_bytes()
    newer = work / "newer.state"
    newer.write_bytes(newest[:8] + struct.pack("<I", 999) + newest[12:])
    code, _, err = check_state(suite.server_app, newer)
    expect.equal("version 999", (code, err), (1, f"state version 999 is newer than this build reads ({STATE_FORMAT})"))
    cut = work / "cut.state"
    cut.write_bytes(newest[: len(newest) // 2])
    code, _, err = check_state(suite.server_app, cut)
    expect.that(code == 1 and err.startswith("state unreadable: "), f"cut sample: {code} {err!r}")


def check_state(exe: Path, sample: Path, fault: str | None = None) -> tuple[int, str, str]:
    """Runs `exe --check-state` with `sample` on fd 3 (with `fault` planted, as a new build inherits it in an update)."""
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "HOME": str(sample.parent)}
    if fault:
        env["BOLTTY_CONTROL_FAULT"] = fault
    done = subprocess.run(
        ["sh", "-c", 'exec "$0" --check-state 3<"$1"', str(exe), str(sample)],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        env=env,
    )
    return done.returncode, done.stdout.strip(), done.stderr.strip()


def session_client(win: PaneWindow) -> tuple[str, str]:
    """(client, window) of the window's latest session-client landmark: the names its connection gave the server."""
    line = win.landmark_lines("session-client").get(0) or {}
    return str(line.get("client") or ""), str(line.get("window") or "")


def window_shown(win: PaneWindow, old_image: str | None = None) -> bool:
    """Whether another client shows a tab of the window's server: the window itself, in U9. A workspace answer counts
    the other clients of each tab only for a connection that names a client, so this asks on one of its own. With
    `old_image`, only a server of another image counts (after an update, not the old one before its exec)."""
    sock = win.work / "window.sock"
    try:
        conn = Conn(sock)
        try:
            conn.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
            hello = conn.call(3, "hello", client="gate-u9-watch")
            groups = conn.call(3, "workspace_get").get("groups", [])
        finally:
            conn.stream.close()
        if old_image is not None and str(hello.get("image") or "") == old_image:
            return False
        return any(int(group.get("clients") or 0) >= 1 for group in groups)
    except (Fail, OSError, ValueError):
        return False


def u9(suite: Handover, expect: Expect) -> None:
    with suite.window_on({"tab_style": "vertical"}) as win:
        win.open_tab()
        groups = len(win.workspace()["groups"])
        need(groups == 2, f"{groups} tabs before the update")
        # The window shows on the server as another client of its tabs; this is how the check sees it come back after
        # the update before it types. Calibrated here: before the update the count must say so.
        need(window_shown(win), "before the update: the server counts no window showing the tabs")
        # The window names itself again after the update: its session-client landmark (client and window group) is
        # the same as before; a window that came back with a bare hello records both empty.
        named = session_client(win)
        need(named[0] and named[1], f"before the update: the window's session-client landmark is {named!r}")

        # Calibration: typing in the window reaches the shell before the update, so a failure after it is the
        # update's. The text is looked for in every pane of the window: the window has a current tab of its own
        # (since 2.1 a window is a client with its own view), which the gate's shared view does not follow.
        win.x("windowfocus", "--sync", win.wid)
        win.type("printf ok%s 8")
        win.key("Return")
        need(
            wait(lambda: any("ok8" in row for pane in win.panes() for row in snapshot_rows(win.owner, pane)), 5),
            "before the update: typing in the window does not reach the shell",
        )
        old = image_of(win)
        reply, _ = update_window_server(suite, win)
        need(reply.get("ok") is True, f"update: {reply}")
        expect.that(wait(lambda: len(win.workspace()["groups"]) == 2, 5), "the window lost its tabs")
        # The update closes every client connection; typing before the window has reconnected would test the gate's
        # timing, not the update. Within the same 5 s the window must be back on the server.
        expect.that(wait(lambda: window_shown(win, old), 5), "the window did not come back to the server within 5 s")
        # The server counts the window as soon as it connects, before the window draws the frame that would write its
        # new names; the record writes a landmark line only when its values change, so a window named as before
        # writes none. So: wait for a frame drawn after the window was seen back, give the redraw half a second
        # more, and compare the last session-client line, whichever it is, with the names from before.
        frames_back = win.record_frames()
        wait(lambda: win.record_frames() > frames_back, 2)
        time.sleep(0.5)
        expect.that(session_client(win) == named,
                    f"after the update the window names itself {session_client(win)!r}, before {named!r}")
        win.x("windowfocus", "--sync", win.wid)
        win.type("printf ok%s 9")
        win.key("Return")
        expect.that(
            wait(lambda: any("ok9" in row for pane in win.panes() for row in snapshot_rows(win.owner, pane)), 5),
            "typing in the window does not reach the shell",
        )
        notices = " | ".join(str(line.get("text")) for line in win.lines_of("notice"))
        expect.that("restarted" not in notices.lower(), f"notice {notices!r}")


START_LIMIT_S = 0.050  # U16b: update reply to the new image's first answer; 7-10 ms trimmed, ~110 ms before
GAP_LIMIT_S = 0.100  # Y319 C: about 10 ms; today's gap is 82 to 1111 ms (median 1062), measured 2026-12-17
GAP_RUNS = 5  # of each: update-server, server restart
# BOLTTY_GATE_HOLD_RECONNECT_MS for U17 and U18: inside the 1 s bound on held keys with 200 ms to spare, and 200 ms
# past the end of U17's typing (about 580 ms through xdotool), when in_gap looks whether the window is back.
HOLD_MS = 800
RAW_READER = (
    "import os, sys, termios, tty\n"
    "out = open(sys.argv[1], 'ab', buffering=0)\n"
    "tty.setraw(0)\n"
    "while True:\n"
    "    data = os.read(0, 64)\n"
    "    if not data:\n"
    "        break\n"
    "    out.write(data)\n"
)


def restart_window_server(suite: Handover, win: PaneWindow) -> tuple[float, subprocess.Popen[str]]:
    """Starts `boltty-cli server restart` on the window's server (a handover since 2.5) in the background and waits
    until the old server stops answering; (that moment, the command). The gap is timed from there, as for an update
    from its reply, so the window's reconnect is never half done before the clock starts."""
    cli = need(suite.cli, "no boltty-cli given (--cli)")
    sock = win.work / "window.sock"
    command = subprocess.Popen(
        [str(cli), "server", "restart", "--socket", str(sock)], env=win.env, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, text=True,
    )
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and serving(win, "") and command.poll() is None:
        time.sleep(0.001)
    return time.monotonic(), command


def image_of(win: PaneWindow) -> str:
    """The server's image (hello's "image"): it changes at the exec of an update or a restart's handover."""
    return str(win.owner.call(3, "hello").get("image") or "")


def serving(win: PaneWindow, old_image: str) -> bool:
    """Whether the window's server answers a fresh owner connection's hello from a new image (not `old_image`): the
    old server still answers for a moment after its update reply, before the exec."""
    sock = win.work / "window.sock"
    try:
        conn = Conn(sock)
        try:
            conn.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
            image = str(conn.call(3, "hello").get("image") or "")
        finally:
            conn.stream.close()
        return image != old_image
    except (Fail, OSError, ValueError):
        return False


def gap_after(start: float, win: PaneWindow, old_image: str, limit: float = 5.0) -> tuple[float, float]:
    """(seconds from `start` until the new server answers, seconds from then until the window counts as a client of
    its tabs again), polled every 2 ms. The second is the window's reconnect gap; the first is the server's own start."""
    deadline = start + limit
    while time.monotonic() < deadline and not serving(win, old_image):
        time.sleep(0.002)
    served = time.monotonic()
    while time.monotonic() < deadline:
        if window_shown(win, old_image):
            return served - start, time.monotonic() - served
        time.sleep(0.002)
    return served - start, float("inf")


def u16(suite: Handover, expect: Expect) -> None:
    reconnect_gaps(suite, expect, tabs=2, whole=False)


def u16b(suite: Handover, expect: Expect) -> None:
    reconnect_gaps(suite, expect, tabs=6, whole=True, busy=True)


def reconnect_gaps(suite: Handover, expect: Expect, tabs: int, whole: bool, busy: bool = False) -> None:
    """U16 and U16b: 5 updates and 5 restarts of the window's server with `tabs` tabs open. `whole` limits the server's
    start-up and the window's reconnect together; otherwise only the window's reconnect. `busy` runs a program in
    every tab (not at a prompt), the panes whose running program the server names when it saves after a takeover;
    it turns restore_layout on (the harness turns it off), since that save only runs with it."""
    config: dict[str, Any] = {"tab_style": "vertical"}
    if busy:
        config["restore_layout"] = True
    with suite.window_on(config) as win:
        if busy:
            # Tabs whose pane process is the program itself (v1 open_tab + run argv), so no shell marks a command:
            # the save after a takeover then names each one's running program from its processes.
            for _ in range(tabs):
                tab = win.owner.call(1, "open_tab", allow_agent=False)["tab_id"]
                win.owner.call(1, "run", tab_id=tab, argv=["sleep", "600"], cwd=str(win.home))
            want = tabs + 1  # and the window's own first tab
            if suite.fault:
                # A planted server fault must reach the server the window uses: only that one variable is read.
                pid = int(win.owner.call(3, "hello")["server_pid"])
                entries = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
                planted = [e for e in entries if e.startswith(b"BOLTTY_CONTROL_FAULT=")]
                need(planted == [f"BOLTTY_CONTROL_FAULT={suite.fault}".encode()],
                     f"setup: the server {pid} does not carry the fault {suite.fault!r}")
        else:
            for _ in range(tabs - 1):
                win.open_tab()
            want = tabs
        need(wait(lambda: len(win.workspace()["groups"]) == want, 5),
             f"{len(win.workspace()['groups'])} tabs, want {want}")
        time.sleep(1.0)
        need(window_shown(win), "before the updates: the server counts no window showing the tabs")
        gaps: list[tuple[str, tuple[float, float]]] = []
        for n in range(GAP_RUNS):
            old = image_of(win)
            pid = int(win.owner.call(3, "hello")["server_pid"])
            reply, start = send_update(win)
            need(reply.get("ok") is True, f"update {n + 1}: {reply}")
            gaps.append((f"update {n + 1}", gap_after(start, win, old)))
            reconnect_owner(win, pid)
            time.sleep(0.5)
        sock = win.work / "window.sock"
        for n in range(GAP_RUNS):
            pid = int(win.owner.call(3, "hello")["server_pid"])
            old = image_of(win)
            start, command = restart_window_server(suite, win)
            gaps.append((f"restart {n + 1}", gap_after(start, win, old)))
            _, err = command.communicate(timeout=30)
            need(command.returncode == 0, f"server restart: exit {command.returncode}, {err.strip()[:200]!r}")
            # A restart hands the server over in its own process: the same pid answers again.
            win.owner = reconnect(sock, Path(str(sock) + ".owner").read_text().strip(), pid, 5.0)
            time.sleep(0.5)
        shown = ", ".join(f"{label} {serve * 1000:.0f}+{gap * 1000:.0f} ms" for label, (serve, gap) in gaps)
        print(f"measured U16{'b' if whole else ''} ({tabs} tabs): {shown}", flush=True)
        if whole:
            # U16b limits only the new server's start; the window's part is U16's and is printed here.
            worst = max(serve for label, (serve, _) in gaps if label.startswith("update"))
            expect.that(worst <= START_LIMIT_S,
                        f"worst start of the new server {worst * 1000:.0f} ms, limit {START_LIMIT_S * 1000:.0f} ms")
        else:
            worst = max(gap for _, (_, gap) in gaps)
            expect.that(worst <= GAP_LIMIT_S, f"worst reconnect gap {worst * 1000:.0f} ms, limit {GAP_LIMIT_S * 1000:.0f} ms")


RELINK_LIMIT_S = 0.010  # U16c (Y320 A): about 10 ms whatever the tab count; the per-pane path takes 17-21 ms at 20
RELINK_TABS = (1, 7, 20)


def u16c(suite: Handover, expect: Expect) -> None:
    """U16c: after each of 5 updates, at 1, 7 and 20 tabs, the window's part of the gap (from the new image's first
    answer to the window counted as a client again) is at most RELINK_LIMIT_S."""
    worst: list[str] = []
    for tabs in RELINK_TABS:
        with suite.window_on({"tab_style": "vertical"}) as win:
            for _ in range(tabs - 1):
                win.open_tab()
            need(wait(lambda win=win, tabs=tabs: len(win.workspace()["groups"]) == tabs, 10),
                 f"{len(win.workspace()['groups'])} tabs, want {tabs}")
            need(window_shown(win), f"{tabs} tabs: before the updates the server counts no window showing the tabs")
            time.sleep(1.0)
            gaps = []
            for n in range(GAP_RUNS):
                old = image_of(win)
                pid = int(win.owner.call(3, "hello")["server_pid"])
                reply, start = send_update(win)
                need(reply.get("ok") is True, f"{tabs} tabs, update {n + 1}: {reply}")
                gaps.append(gap_after(start, win, old))
                reconnect_owner(win, pid)
                time.sleep(0.5)
            shown = ", ".join(f"{serve * 1000:.0f}+{gap * 1000:.0f}" for serve, gap in gaps)
            print(f"measured U16c ({tabs} tabs): updates {shown} ms", flush=True)
            middle = sorted(gap for _, gap in gaps)[len(gaps) // 2]
            print(f"measured U16c ({tabs} tabs): median {middle * 1000:.0f} ms, worst "
                  f"{max(gap for _, gap in gaps) * 1000:.0f} ms", flush=True)
            if middle > RELINK_LIMIT_S:
                worst.append(f"{tabs} tabs median {middle * 1000:.0f} ms")
    expect.that(not worst, f"window's relink over {RELINK_LIMIT_S * 1000:.0f} ms: {', '.join(worst)}")


PLAN_HOLD_MS = 400  # U16d: BOLTTY_GATE_HOLD_PLAN_MS, longer than the plan's refresh interval, so most updates meet it
PLAN_TABS = 7
PLAN_RUNS = 10
PLAN_SPACING_S = (0.13, 0.29, 0.41, 0.57, 0.71)  # between updates, so they land at every point of the refresh cycle
PLAN_WORST_S = 0.050


def u16d(suite: Handover, expect: Expect) -> None:
    """U16d: with the window's thread held inside each plan refresh, updates still count the window back at once."""
    hold = {"BOLTTY_GATE_HOLD_PLAN_MS": str(PLAN_HOLD_MS)}
    extra = {"BOLTTY_CONTROL_FAULT": suite.fault} if suite.fault else {}
    with suite.window({"tab_style": "vertical"}, extra_env={**extra, **hold}) as win:
        for _ in range(PLAN_TABS - 1):
            win.open_tab()
        need(wait(lambda: len(win.workspace()["groups"]) == PLAN_TABS, 20),
             f"{len(win.workspace()['groups'])} tabs, want {PLAN_TABS}")
        need(window_shown(win), "before the updates the server counts no window showing the tabs")
        time.sleep(1.0)
        gaps = []
        for n in range(PLAN_RUNS):
            old = image_of(win)
            pid = int(win.owner.call(3, "hello")["server_pid"])
            reply, start = send_update(win)
            need(reply.get("ok") is True, f"update {n + 1}: {reply}")
            gaps.append(gap_after(start, win, old)[1])
            reconnect_owner(win, pid)
            time.sleep(PLAN_SPACING_S[n % len(PLAN_SPACING_S)])
        middle = sorted(gaps)[len(gaps) // 2]
        print(f"measured U16d ({PLAN_TABS} tabs, plan held {PLAN_HOLD_MS} ms): updates "
              f"{', '.join(f'{gap * 1000:.0f}' for gap in gaps)} ms; median {middle * 1000:.0f}, worst "
              f"{max(gaps) * 1000:.0f}", flush=True)
        expect.that(middle <= RELINK_LIMIT_S and max(gaps) <= PLAN_WORST_S,
                    f"window's part with the plan held: median {middle * 1000:.0f} ms (limit "
                    f"{RELINK_LIMIT_S * 1000:.0f}), worst {max(gaps) * 1000:.0f} ms (limit {PLAN_WORST_S * 1000:.0f})")


def in_gap(suite: Handover, win: PaneWindow, act: Callable[[], None], label: str) -> None:
    """Updates the window's server and runs `act` while the window is held off the socket; fails the check's setup
    when the window was already back when `act` finished (the keys would not have been typed in the gap)."""
    old = image_of(win)
    pid = int(win.owner.call(3, "hello")["server_pid"])
    # The gate's own connection is reconnected only after the typing: waiting for it first (up to about 110 ms)
    # pushed the look below past the end of the hold.
    reply, _ = send_update(win)
    need(reply.get("ok") is True, f"{label}: update {reply}")
    act()
    back = window_shown(win, old)
    reconnect_owner(win, pid)
    need(not back, f"{label}: the window was back before the typing ended; the hold did not cover it")


def u17(suite: Handover, expect: Expect) -> None:
    hold = {"BOLTTY_GATE_HOLD_RECONNECT_MS": str(HOLD_MS)}
    extra = {"BOLTTY_CONTROL_FAULT": suite.fault} if suite.fault else {}
    with suite.window({"tab_style": "vertical"}, extra_env={**extra, **hold}) as win:
        win.x("windowfocus", "--sync", win.wid)
        line = "printf kept%s 17"

        def send_line() -> None:
            win.type(line)
            win.key("Return")

        in_gap(suite, win, send_line, "U17")
        expect.that(wait(lambda: window_shown(win), 5), "the window did not come back after the hold")
        time.sleep(3)
        shown_text = str((win.landmark_lines("command-input").get(0) or {}).get("text") or "")
        expect.equal("the input bar after a failed send", shown_text, line)
        ran = any("kept17" in row for pane in win.panes() for row in snapshot_rows(win.owner, pane))
        expect.that(not ran, "the line sent in the gap ran by itself")
        win.x("windowfocus", "--sync", win.wid)
        win.key("Return")
        expect.that(
            wait(lambda: sum(row.count("kept17") for pane in win.panes() for row in snapshot_rows(win.owner, pane))
                 == 1, 5),
            "Enter after the reconnect did not run the line exactly once",
        )


def u18(suite: Handover, expect: Expect) -> None:
    hold = {"BOLTTY_GATE_HOLD_RECONNECT_MS": str(HOLD_MS)}
    extra = {"BOLTTY_CONTROL_FAULT": suite.fault} if suite.fault else {}
    with suite.window({"tab_style": "vertical"}, extra_env={**extra, **hold}) as win:
        got = win.home / "u18.bytes"
        reader = win.home / "u18_reader.py"
        reader.write_text(RAW_READER, encoding="utf-8")
        pane = win.pane_of(0)
        win.input_to(pane, f"python3 {reader} {got}\r")
        need(wait(lambda: got.exists(), 5), "the raw reader did not start")
        win.x("windowfocus", "--sync", win.wid)
        win.type("pre")
        need(wait(lambda: got.read_bytes() == b"pre", 5), f"before the update the reader got {got.read_bytes()!r}")

        in_gap(suite, win, lambda: win.type("gapkeys42"), "U18")
        expect.that(wait(lambda: window_shown(win), 5), "the window did not come back after the hold")
        time.sleep(2)
        expect.equal("what the program read", got.read_bytes(), b"pregapkeys42")


DROP_HOLD_MS = 2000  # U19: past the 1 s bound, so the keys held from the start are dropped
DROPPED = "{n} keys typed while reconnecting were not sent"


def u19(suite: Handover, expect: Expect) -> None:
    hold = {"BOLTTY_GATE_HOLD_RECONNECT_MS": str(DROP_HOLD_MS)}
    extra = {"BOLTTY_CONTROL_FAULT": suite.fault} if suite.fault else {}
    with suite.window({"tab_style": "vertical"}, extra_env={**extra, **hold}) as win:
        got = win.home / "u19.bytes"
        reader = win.home / "u19_reader.py"
        reader.write_text(RAW_READER, encoding="utf-8")
        pane = win.pane_of(0)
        win.input_to(pane, f"python3 {reader} {got}\r")
        need(wait(lambda: got.exists(), 5), "the raw reader did not start")
        win.x("windowfocus", "--sync", win.wid)
        win.type("pre")
        need(wait(lambda: got.read_bytes() == b"pre", 5), f"before the update the reader got {got.read_bytes()!r}")

        in_gap(suite, win, lambda: win.type("dropped9"), "U19")
        expect.that(wait(lambda: window_shown(win), 6), "the window did not come back after the hold")
        time.sleep(2)
        expect.equal("what the program read", got.read_bytes(), b"pre")
        notices = [str(line.get("text") or "") for line in win.lines_of("pane-notice")]
        expect.that(DROPPED.format(n=8) in notices, f"pane notices {notices!r}, want {DROPPED.format(n=8)!r}")


# ---------------------------------------------------------------- refusals


def u4(suite: Handover, expect: Expect) -> None:
    variants = {
        "exits 1": ("#!/bin/sh\nexit 1\n", None),
        "SIGSEGV": ("#!/bin/sh\nkill -SEGV $$\n", None),
        "ok 2": (
            "#!/bin/sh\necho 'ok 2'\nexit 0\n",
            f"The new server reads state version 2; this server wrote version {STATE_FORMAT}. ",
        ),
    }
    with suite.server() as h:
        shells = [h.tab(), h.tab()]
        time.sleep(1)
        pids = [h.pid_of(tab) for tab in shells]
        image = h.image()
        for label, (script, exact) in variants.items():
            h.plant(script)
            error = error_of(h.update())
            if exact:
                expect.equal(label, error, ("update_refused", exact + UNCHANGED))
            else:
                expect.that(
                    bool(error)
                    and error[0] == "update_refused"
                    and error[1].startswith(NOT_TAKEN)
                    and error[1].endswith(UNCHANGED),
                    f"{label}: {error}",
                )
            need(alive(h.pid), f"{label}: the server ended")
            expect.equal(f"{label}: the image", h.image(), image)
            expect.equal(f"{label}: shells alive", [alive(pid) for pid in pids], [True, True])
            for tab in shells:
                word = f"after4-{label.split()[0]}"
                h.send(tab, f"echo {word}\r")
                expect.that(
                    wait(lambda tab=tab, word=word: any(word == r.strip() for r in snapshot_rows(h.owner, tab)), 5),
                    f"{label}: {tab} does not answer",
                )


def u5(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        image = h.image()
        requests = [{"v": 3, "op": "auth", "token": h.token}, {"v": 3, "op": "update_server"}]
        direct = h.pane_client(requests, "direct")
        out = h.home / "detached.out"
        h.tab(["setsid", "-f", "python3", str(h.home / "client.py"), str(out), json.dumps(requests)])
        until(lambda: out.exists() and out.read_text().endswith("done\n"), "the detached client ends", 30)
        detached = [json.loads(line) for line in out.read_text().splitlines()[:-1]]
        for label, replies in (("pane", direct), ("detached", detached)):
            codes = [(error_of(r) or ("ok",))[0] if isinstance(r, dict) else r for r in replies]
            expect.equal(f"{label}: auth, update_server", codes, ["permission_denied", "permission_denied"])
        for field in ("path", "argv", "exe"):
            value: Any = [str(h.exe)] if field == "argv" else str(h.exe)
            error = error_of(raw_call(h.owner, 3, "update_server", **{field: value}))
            expect.equal(field, error, ("invalid_request", f"unknown field {field}"))
            need(alive(h.pid), f"{field}: the server ended")
        expect.equal("the image", h.image(), image)


def u10(suite: Handover, expect: Expect) -> None:
    need(suite.old_server and suite.old_server.is_file(), "no 2.0 server program (--old-server)")
    need(suite.cli and suite.cli.is_file(), "no program with update-server (--cli)")
    assert suite.old_server and suite.cli
    folder = suite.folder()
    h = Server(suite.old_server, folder, None, None)
    try:
        tab = h.tab()
        time.sleep(1)
        pid = h.pid_of(tab)
        done = subprocess.run(
            [str(suite.cli), "update-server", "--socket", str(h.sock)],
            env=h.env,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        expect.equal("exit status", done.returncode, 1)
        expect.that("cannot keep shells" in done.stderr, f"stderr {done.stderr!r}")
        expect.that(alive(h.pid) and alive(pid), "the 2.0 server or its shell ended")
    finally:
        h.close()


def u11(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        tab = h.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
        argv = [sys.executable, str(FAKE_ACP), "--scenario", "slow", "--log", str(h.home / "fake.log")]
        h.owner.call(4, "agent_start", tab_id=tab, argv=argv, cwd=str(h.home))
        raw_call(h.owner, 4, "agent_prompt", tab_id=tab, text="go")
        time.sleep(1)
        look = owner_call(h.owner, 3, "agent_look")
        agent = next((s.get("pid") for s in (look.get("sessions") or []) if s.get("tab_id") == tab), None)
        image = h.image()
        h.fresh_build()
        error = error_of(h.update())
        expect.equal(
            "refusal",
            error,
            ("update_refused", f"An agent in Blocks view is running in pane {tab}; update between its turns."),
        )
        expect.that(alive(h.pid) and h.image() == image, "the server changed")
        expect.that(
            agent is not None and alive(agent), f"the agent {agent} ended (agent_look: {json.dumps(look)[:400]})"
        )


def u14(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        real = h.exe.with_name("real-" + h.exe.name)
        shutil.copy2(h.source, real)
        h.plant(f'#!/bin/sh\nsleep 1\nexec "{real}" "$@"\n')
        second = h.connect()
        conns = [h.owner, second]
        for conn in conns:
            # Owner request ids must rise as decimal numbers on each connection.
            conn.seq += 1
            message = {"v": 3, "id": str(conn.seq), "op": "update_server"}
            conn.stream.sendall((json.dumps(message) + "\n").encode())
        replies = []
        for conn in conns:
            try:
                replies.append(json.loads(conn.reader.readline(64 << 20) or b"{}"))
            except (OSError, ValueError) as error:
                replies.append({"lost": repr(error)})
        ok = [r for r in replies if r.get("ok") is True and (r.get("result") or {}).get("updating") is True]
        busy = [r for r in replies if error_of(r) == ("update_refused", BUSY)]
        expect.that(len(ok) == 1 and len(busy) == 1, f"replies {replies}")
        h.owner = reconnect(h.sock, h.token, h.pid, 8.0)
        expect.that(alive(h.pid), "the server ended")


def u15(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        image = h.image()
        h.exe.unlink()
        error = error_of(h.update())
        expect.equal("refusal", error, ("update_refused", f"No {h.exe.name} at {h.exe}. {UNCHANGED}"))
        expect.that(alive(h.pid) and h.image() == image, "the server changed")


# ---------------------------------------------------------------- attacks


def u6(suite: Handover, expect: Expect) -> None:
    seen = u1_ran(suite)
    expect.equal("files holding the marker or the token", seen["holding"], [])


def u12(suite: Handover, expect: Expect) -> None:
    seen = u1_ran(suite)
    expect.equal("descriptors a shell should not hold", seen["leaks"], [])


def u13(suite: Handover, expect: Expect) -> None:
    seen = u1_ran(suite)
    token = seen["token"].encode()
    expect.that(token not in seen["cmdline"], "the token is in the server's command line")
    expect.that(token not in seen["environ"], "the token is in the server's environment")
    expect.equal("token file mode", oct(seen["token_mode"]), oct(0o600))
    expect.equal("the token authenticates", seen["auth"], True)


# ---------------------------------------------------------------- limits


def l1(suite: Handover, expect: Expect) -> None:
    if not suite.limits:
        raise Manual("heavy: runs with --limits on a quiet machine")
    with suite.server({"max_terminals": 128}) as h:
        tabs = [h.tab(rows=50, cols=200) for _ in range(64)]
        time.sleep(2)
        for tab in tabs:
            h.send(tab, "for i in $(seq 10000); do printf '%0199d\\n' $i; done; echo FILLED\r")
        until(lambda: all("FILLED" in "".join(snapshot_rows(h.owner, t)) for t in tabs), "64 terminals filled", 600)
        last = {tab: (h.history_text(tab) or [""])[-1] for tab in tabs}
        rss = h.rss()
        h.fresh_build()
        reply = h.update(limit=15.0)
        expect.that(reply.get("ok") is True, f"update: {reply}")
        expect.equal("last history lines", {tab: (h.history_text(tab) or [""])[-1] for tab in tabs}, last)
        expect.that(h.rss() <= rss * 1.25 + 16 * 1024, f"RSS {rss} KiB before, {h.rss()} KiB after")


def u8(suite: Handover, expect: Expect) -> None:
    if not suite.systemd:
        raise Manual("needs a user systemd that is not the owner's (microlara, --systemd)")
    folder = suite.folder()
    bin_dir = folder / "bin"
    bin_dir.mkdir()
    exe = bin_dir / suite.server_app.name
    shutil.copy2(suite.server_app, exe)
    work = folder / "srv"
    work.mkdir(mode=0o700)
    sock = work / "s"
    unit = f"boltty-gate-handover-{secrets.token_hex(4)}"
    start = ["systemd-run", "--user", f"--unit={unit}", "-p", "KillMode=process"]
    if suite.fault:
        # A unit does not inherit the gate's environment: the planted fault goes to it explicitly.
        start.append(f"--setenv=BOLTTY_CONTROL_FAULT={suite.fault}")
    start += ["--", str(exe)]
    start += ([] if exe.name == "boltty-server" else ["--server"]) + ["--socket", str(sock)]
    subprocess.run(start, check=True, capture_output=True)
    try:
        until(lambda: Path(str(sock) + ".owner").exists(), "the unit's server", 20)

        def show(prop: str) -> str:
            return subprocess.run(
                ["systemctl", "--user", "show", "-p", prop, "--value", unit],
                check=False,
                capture_output=True,
                text=True,
            ).stdout.strip()

        main = int(show("MainPID"))
        token = Path(str(sock) + ".owner").read_text().strip()
        conn = Conn(sock)
        conn.call(3, "auth", token=token)
        # A pane whose program turned on application cursor keys and bracketed paste: the handover under the unit
        # keeps the program and its terminal as they were.
        tab = conn.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        conn.call(1, "run", tab_id=tab, argv=["sh", "-c", "printf '\\033[?1h\\033[?2004h'; exec sleep 600"], cwd="/")

        def modes(c: Conn) -> tuple[Any, Any]:
            snap = c.call(3, "snapshot", tab_id=tab)["snapshot"]
            return snap.get("app_cursor"), snap.get("modes")

        until(lambda: modes(conn)[0] is True, "the pane's program set its modes", 10)
        before = modes(conn)
        staged = exe.with_name(".staged")
        shutil.copy2(suite.server_app, staged)
        os.replace(staged, exe)
        reply = raw_call(conn, 3, "update_server")
        need(reply.get("ok") is True, f"update: {reply}")
        conn = reconnect(sock, token, main, 5.0)
        expect.equal("MainPID", int(show("MainPID")), main)
        expect.equal("the pane's modes after the update", modes(conn), before)
        expect.equal("ActiveState", show("ActiveState"), "active")
    finally:
        subprocess.run(["systemctl", "--user", "stop", unit], capture_output=True, check=False)
        subprocess.run(["systemctl", "--user", "reset-failed", unit], capture_output=True, check=False)
    # The transient unit is gone after the check: systemd no longer knows it (status exit 4: no such unit).
    gone = subprocess.run(["systemctl", "--user", "status", unit], capture_output=True, check=False)
    expect.equal("the unit after the check (systemctl status exit)", gone.returncode, 4)


# ---------------------------------------------------------------- the setting


def s1(suite: Handover, expect: Expect) -> None:
    with suite.server({"keep_shells_on_upgrade": True}) as h:
        shells = [h.tab() for _ in range(3)]
        time.sleep(1)
        pids = [h.pid_of(tab) for tab in shells]
        h.fresh_build()
        reply = h.update()
        expect.that(reply.get("ok") is True, f"update: {reply}")
        time.sleep(1)
        expect.equal("shells", [alive(p) and parent_of(p) == h.pid for p in pids], [True, True, True])


NAMES = ["alpha", "beta", "build 2"]


def three_shells(h: Server) -> list[str]:
    """Three shells named alpha, beta and "build 2"; their pids. The third runs sleep 60."""
    shells = [h.tab() for _ in range(3)]
    for tab, name in zip(shells, NAMES, strict=True):
        h.owner.call(3, "tab_rename", tab_id=tab, name=name)
    time.sleep(1)
    pids = [h.pid_of(tab) for tab in shells]
    h.send(shells[2], "sleep 60\r")
    time.sleep(1)
    return pids


def s3(suite: Handover, expect: Expect) -> None:
    with suite.server({"keep_shells_on_upgrade": False, "restore_layout": True}) as h:
        pids = three_shells(h)
        image = h.image()
        h.fresh_build()
        error = error_of(h.update())
        expect.equal("op refusal", error, ("update_refused", ENDS + "."))
        if suite.cli and suite.cli.is_file():
            done = subprocess.run(
                [str(suite.cli), "update-server", "--socket", str(h.sock)],
                env=h.env,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )
            expect.equal("cli", (done.returncode, done.stderr.strip().splitlines()), (1, CLI_ON))
        else:
            expect.that(False, "no program with update-server (--cli)")
        expect.that(h.image() == image and all(alive(p) for p in pids), "something changed without end_shells")
        # A wrong build may have updated through the cli above, which closes the owner connection: connect again.
        h.owner = reconnect(h.sock, h.token, h.pid, 5.0)
        reply = raw_call(h.owner, 3, "update_server", end_shells=True)
        expect.that(reply.get("ok") is True, f"with end_shells: {reply}")
        expect.that(wait(lambda: not any(alive(p) for p in pids), 10), "old shells still alive with end_shells")
        time.sleep(2)
        expect.equal("names in the saved layout after the shells ended", saved_names(h), NAMES)


def saved_names(h: Server) -> list[str]:
    """The group names in the server's saved layout, in order: state.json in its restore folder
    ($XDG_STATE_HOME/boltty/restore/<FNV-1a 64 of the socket path>/) on a build that restores after a restart, else
    config/boltty/layout.json."""
    value = 0xCBF29CE484222325
    for byte in str(h.sock).encode():
        value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    state = h.work / "state/boltty/restore" / f"{value:016x}" / "state.json"
    path = state if state.parent.is_dir() else h.work / "config/boltty/layout.json"
    try:
        groups = json.loads(path.read_text()).get("groups") or []
    except (OSError, ValueError):
        return []
    return [str(g.get("name")) for g in groups if isinstance(g, dict) and g.get("name")]


def s3b(suite: Handover, expect: Expect) -> None:
    """A server stop keeps the saved layout's tabs (layout saves are held from its first moment)."""
    cli = need(suite.cli, "no boltty-cli given (--cli)")
    assert cli is not None
    with suite.server({"restore_layout": True}) as h:
        pids = three_shells(h)
        time.sleep(11)  # past the server's 10 s save, so the layout file holds the three tabs
        need(saved_names(h) == NAMES, f"before the stop the saved layout holds {saved_names(h)}")
        done = subprocess.run(
            [str(cli), "server", "stop", "--socket", str(h.sock)],
            env=h.env,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        expect.equal("stop", done.returncode, 0)
        expect.that(wait(lambda: not any(alive(p) for p in pids), 10), "the shells still run after the stop")
        time.sleep(1)
        expect.equal("names in the saved layout after the stop", saved_names(h), NAMES)


def s2(suite: Handover, expect: Expect) -> None:
    for restore in (True, False):
        config = {"tab_style": "vertical", "keep_shells_on_upgrade": False, "restore_layout": restore}
        with suite.window_on(config) as win:
            win.open_tab()
            win.open_tab()
            panes = [win.pane_of(i) for i in range(3)]
            for pane, name in zip(panes, ("alpha", "beta", "build 2"), strict=True):
                win.owner.call(3, "tab_rename", tab_id=pane, name=name)
            pids = [shell_of(win, pane) for pane in panes]
            win.input_to(panes[2], "sleep 60\r")
            time.sleep(1)
            server = int(win.owner.call(3, "hello")["server_pid"])
            image = os.stat(f"/proc/{server}/exe").st_ino
            back = BACK_ON if restore else BACK_OFF
            keys = ("Return", "Escape") if restore else ("Escape",)
            for key in keys:
                mark = len(win.records())
                win.palette_run("Update the session server")
                shown_text = wait(lambda mark=mark, back=back: said(win, mark, ENDS) and said(win, mark, back), 5)
                expect.that(shown_text, f"{key}: the warning with {ENDS!r} and its restore line is not shown")
                win.key(key)
                time.sleep(1.5)
                expect.that(
                    os.stat(f"/proc/{server}/exe").st_ino == image and all(alive(p) for p in pids),
                    f"{key} did not keep",
                )
            before = image_of(win)
            mark = len(win.records())
            win.palette_run("Update the session server")
            end = wait(lambda mark=mark: control_since(win, mark, "End shells and update"), 5)
            if not end:
                expect.that(False, "no End shells and update")
                continue
            win.click_control(end)
            expect.that(wait(lambda pids=pids: not any(alive(p) for p in pids), 15), "the old shells still run")
            # Ending the shells restarts the server in its own process: the gate's owner connection closed with it.
            sock = win.work / "window.sock"
            win.owner = reconnect(sock, Path(str(sock) + ".owner").read_text().strip(), server, 15.0, old=before)
            time.sleep(3)
            names = sorted(str(g.get("name")) for g in win.workspace().get("groups", []) if g.get("name"))
            expect.equal(
                f"names back (restore_layout {restore})", names, ["alpha", "beta", "build 2"] if restore else []
            )


def shell_of(win: PaneWindow, pane: str) -> str:
    path = win.home / f"pid-{pane}"
    path.unlink(missing_ok=True)
    win.input_to(pane, f"echo $$ > {path}\r")
    until(lambda: path.exists() and path.read_text().strip(), f"{pane}'s shell writes its pid", 5)
    return path.read_text().strip()


def said(win: PaneWindow, mark: int, text: str) -> bool:
    return any(text in json.dumps(record, ensure_ascii=False) for record in win.records()[mark:])


def control_since(win: PaneWindow, mark: int, label: str) -> dict | None:
    for record in reversed(win.records()[mark:]):
        for control in record.get("controls") or []:
            if control.get("label") == label:
                return control
    return None


# ---------------------------------------------------------------- the runner

# ---------------------------------------------------------------- started_from through an update


def session_x(conn: Conn) -> dict[str, Any]:
    return next((s for s in conn.call(3, "session_list")["sessions"] if s.get("name") == "x"), {})


def h1(suite: Handover, expect: Expect) -> None:
    from gate_sessions_p2a import in_pane

    cli = need(suite.cli, "no boltty-cli given (--cli)")
    assert cli is not None
    with suite.window_on({"tab_style": "vertical"}) as win:
        p = win.pane_of(0)
        front(win)
        time.sleep(1)
        status, out, _ = in_pane(win.owner, p, win.home, cli, ["new", "-s", "x"], "h1")
        need(status == 0, f"new -s x from the pane: {status} {out!r}")
        # P's tab title, as its side tab shows it (the row of the workspace group that holds P).
        groups = win.workspace()["groups"]
        index = next(i for i, g in enumerate(groups) if p in json.dumps(g["layout"]))
        title = str(win.rows_by_tab().get(index, {}).get("text", ""))
        need(title, "P's tab has no title in the side tabs")
        need(session_x(win.owner).get("started_from") == p, f"before the update: {session_x(win.owner)}")
        line_before = (win.line_of("started-from", 0) or {}).get("text")
        reply, pid = update_window_server(suite, win, end_shells=False)
        need(reply.get("ok") is True, f"the update: {reply}")
        expect.equal("the server pid", int(win.owner.call(3, "hello")["server_pid"]), pid)
        expect.equal("x's started_from after the update", session_x(win.owner).get("started_from"), p)
        time.sleep(1.5)
        row = next((r for r in win.rows_by_tab().values() if r.get("text") == "x"), {})
        expect.equal("the side tab's marks", row.get("marks"), [f"from {title}"])
        # The line shows above the started session's own panes: show x, as a person would to read it.
        from gate_sessions_p1 import click_row

        # A click right after the window took focus can be lost: click once more if x's panes did not come up.
        for _ in range(2):
            click_row(win, "x")
            if wait(lambda: win.line_of("started-from", 0), 4):
                break
        expect.equal(
            "the started-from line",
            (win.line_of("started-from", 0) or {}).get("text"),
            line_before or f"Started from a command in {title}. Agent access is off.",
        )


def release_program(suite: Handover, name: str) -> Path:
    folder = need(suite.release, "no 2.1.0 release build given (--release-build)")
    assert folder is not None
    path = folder / name
    need(path.is_file(), f"no {name} in {folder}")
    return path


def put(program: Path, exe: Path) -> None:
    """`program` at the server's path, a new inode, as a package upgrade leaves it."""
    staged = exe.with_name(".staged")
    shutil.copy2(program, staged)
    os.replace(staged, exe)


def h2(suite: Handover, expect: Expect) -> None:
    old_server, old_cli = release_program(suite, "boltty-server"), release_program(suite, "boltty-cli")
    folder = suite.folder()
    h = Server(old_server, folder, suite.fault, None)
    try:
        p = h.tab()
        time.sleep(1)
        h.send(p, f"{old_cli} new -d -s x\r")
        need(wait(lambda: session_x(h.owner).get("started_from") == p, 10), f"x on 2.1.0: {session_x(h.owner)}")
        shells = [h.pid_of(tab) for tab in h.tabs()]
        put(suite.server_app, h.exe)
        reply = h.update()
        expect.that(reply.get("ok") is True, f"the update to the new build: {reply}")
        expect.equal("the server pid", int(h.owner.call(3, "hello")["server_pid"]), h.pid)
        expect.equal("the shells", [alive(pid) for pid in shells], [True] * len(shells))
        expect.equal("x's started_from (version 1 carries none)", session_x(h.owner).get("started_from"), None)
    finally:
        h.close()


def h3(suite: Handover, expect: Expect) -> None:
    old_server = release_program(suite, "boltty-server")
    with suite.server() as h:
        h.tab()
        time.sleep(1)
        shells = [h.pid_of(tab) for tab in h.tabs()]
        image = h.image()
        put(old_server, h.exe)
        reply = raw_call(h.owner, 3, "update_server")
        expect.equal(
            "the refusal",
            (error_of(reply) or ("ok", ""))[1],
            f"The new server could not take over: state version {STATE_FORMAT} is newer than this build reads (1) (exit 1). "
            "Nothing changed.",
        )
        expect.equal("the image", h.image(), image)
        expect.equal("the shells", [alive(pid) for pid in shells], [True] * len(shells))


def h4(suite: Handover, expect: Expect) -> None:
    for version in (1, 2):
        sample = suite.samples / f"v{version}.state"
        need(sample.is_file(), f"no {sample}")
        code, out, _ = check_state(suite.server_app, sample, suite.fault)
        expect.equal(f"--check-state on v{version}.state", (code, out), (0, f"ok {version}"))


def h5(suite: Handover, expect: Expect) -> None:
    tree = need(suite.tree, "no tree under test given (--tree)")
    assert tree is not None
    # The project's one build cache, under the build lock; boltty-core cleaned first, since checkouts sharing one
    # target folder write the same output files for a workspace crate.
    env = dict(os.environ, CARGO_TARGET_DIR=str(REPO / "target"))
    lock = Path(os.environ.get("TMPDIR", "/tmp")) / "boltty-build.lock"
    command = "cargo clean --offline -p boltty-core && cargo test --offline -j 8 -p boltty-core handover"
    done = subprocess.run(
        ["flock", str(lock), "sh", "-c", command],
        cwd=tree,
        env=env,
        capture_output=True,
        text=True,
        timeout=3600,
        check=False,
    )
    expect.that(done.returncode == 0, f"cargo test: exit {done.returncode}: {done.stdout[-400:]} {done.stderr[-400:]}")


def h6(suite: Handover, expect: Expect) -> None:
    with suite.server() as h:
        expect.equal("hello's state_format", h.owner.call(3, "hello").get("state_format"), STATE_FORMAT)


CHECKS: dict[str, tuple[str, Callable[[Handover, Expect], None]]] = {
    "U1": ("shells-kept", u1),
    "U2": ("state-identical", u2),
    "U3": ("split-sequence", u3),
    "U7": ("saved-samples", u7),
    "U9": ("window-stays", u9),
    "U16": ("reconnect-gap", u16),
    "U16b": ("update-path-six-tabs", u16b),
    "U17": ("failed-send-kept", u17),
    "U18": ("gap-keys-once", u18),
    "U19": ("gap-keys-bound", u19),
    "U16c": ("relink-one-round", u16c),
    "U16d": ("plan-hold-no-wait", u16d),
    "U4": ("bad-build-refused", u4),
    "U5": ("only-the-owner", u5),
    "U10": ("old-server", u10),
    "U11": ("acp-refused", u11),
    "U14": ("one-at-a-time", u14),
    "U15": ("no-new-build", u15),
    "U6": ("no-state-file", u6),
    "U12": ("no-leaked-fd", u12),
    "U13": ("token-private", u13),
    "L1": ("big-history", l1),
    "U8": ("systemd-unit", u8),
    "S1": ("setting-on", s1),
    "S2": ("setting-off-window", s2),
    "S3": ("setting-off-request", s3),
    "S3b": ("stop-keeps-layout", s3b),
    "H1": ("started-from-kept", h1),
    "H2": ("from-2-1-0", h2),
    "H3": ("to-2-1-0-refused", h3),
    "H4": ("check-state-versions", h4),
    "H5": ("format-unit-tests", h5),
    "H6": ("state-format", h6),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it. With
# --systemd on microlara, handover-skip-mode fails U8 too.
FAULTS: dict[str, list[str]] = {
    "handover-skip-mode": ["U2"],
    "handover-drop-parser": ["U3"],
    "handover-skip-check": ["U4"],
    "handover-honour-path": ["U5"],
    "handover-state-file": ["U6"],
    "handover-leak-fd": ["U12"],
    "handover-token-in-env": ["U13"],
    "handover-ignore-acp": ["U11"],
    "handover-setting-ignored": ["S2", "S3"],
    "layout-save-not-held": ["S3b"],
    "handover-no-layout-hold": ["S3"],
    "end-shells-new-pid": ["S2"],
    "window-reconnect-unnamed": ["U9"],
    "client-no-close-watch": ["U16"],
    "session-members-full-scan": ["U16b"],
    "input-cleared-on-failed-send": ["U17"],
    "gap-keys-dropped": ["U18"],
    "gap-keys-twice": ["U18"],
    "relink-per-pane": ["U16c"],
    "watch-hops-to-window": ["U16d"],
    "started-from-dropped": ["H1"],
    "check-reports-newest": ["H2", "H4"],
    "v1-refused": ["H2", "H4"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--server", help="the server program (boltty-server once the programs are split)")
    parser.add_argument("--cli", help="the program with update-server (U10, S3)")
    parser.add_argument("--old-server", help="a 2.0 server program, for U10")
    parser.add_argument("--samples", help="the folder of saved state samples (U7, H4)")
    parser.add_argument(
        "--release-build", help="a folder with the 2.1.0 release's boltty-server and boltty-cli (H2, H3)"
    )
    parser.add_argument("--tree", help="the checkout under test, for its cargo test (H5)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--limits", action="store_true", help="run L1 (heavy)")
    parser.add_argument("--systemd", action="store_true", help="run U8 under a user systemd unit (microlara only)")
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--manual-ok", action="store_true", help="a MANUAL line does not fail the run")
    arguments = parser.parse_args()
    needs = {"H2": arguments.release_build, "H3": arguments.release_build, "H5": arguments.tree}
    wanted = arguments.only.split(",") if arguments.only else [n for n in CHECKS if needs.get(n, True)]
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    server = Path(arguments.server).resolve() if arguments.server else None
    for label, path in (("window", app), ("server", server)):
        if path is not None and not path.is_file():
            print(f"{GATE}: FAIL no {label} binary at {path}")
            return 1
    suite = Handover(app, server, arguments.fault, arguments.keep, "ho")
    suite.cli = Path(arguments.cli).resolve() if arguments.cli else None
    suite.old_server = Path(arguments.old_server).resolve() if arguments.old_server else None
    if arguments.samples:
        suite.samples = Path(arguments.samples).resolve()
    suite.release = Path(arguments.release_build).resolve() if arguments.release_build else None
    suite.tree = Path(arguments.tree).resolve() if arguments.tree else None
    suite.limits = arguments.limits
    suite.systemd = arguments.systemd
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    code = suite.finish(GATE)
    if suite.manual and not arguments.manual_ok and code == 0:
        print(f"{GATE}: FAIL MANUAL {' '.join(suite.manual)}")
        return 1
    return code


if __name__ == "__main__":
    sys.exit(main())
