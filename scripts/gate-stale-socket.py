#!/usr/bin/env python3
"""Gate: a socket file that an ended session server left behind does not stop Boltty from starting, and nothing else
at the socket's path is ever removed.

Usage: gate-stale-socket.py [--app PATH] [--fault NAME] [--keep]

The binary is boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with the
control-faults feature), copied first into a folder of its own under the gates' temp folder. The gate takes the
window-gate lock, <tmp>/boltty-gate.lock (BOLTTY_GATE_LOCK, else in BOLTTY_GATE_TMP or TMPDIR), unless
BOLTTY_GATE_LOCK_HELD=1 says the caller holds it. Run it through a short TMPDIR: the sockets are made in its work
folder. Every socket it touches is in that folder, and it only ever stops processes it started or session servers
whose command line names one of those sockets. R8 needs `unshare --map-auto` (a subordinate user id).

"Window" below is `boltty --socket P` on a private Xvfb, "server" is `boltty-server --server --socket P`. "Opens"
means that within 15 s the window has drawn its main window (the control record), a new owner connection's `hello`
names a process that is the only `--server` process for P, that server lists at least one tab, and P is a new socket
of mode 0600. A stale socket is a socket file that was bound and closed, so nothing listens on it.

Expected results, fixed before the fix:

  Recovery
    S1 bare-stale      a window on a stale socket opens.
    S2 real-leftover   a server with a tab is killed (SIGKILL), leaving its socket, token and lock files: a window
                       opens, with a new server.
    S3 two-windows     two windows started at once on a stale socket both open, with one server between them.
    S4 server-direct   a server on a stale socket answers `hello` within 5 s.
  Controls: a live server is never removed or replaced (the same socket file and the same process)
    C1 live-boltty     a window attaches to a live server and its tab is still there; a second server on the same
                       socket exits nonzero within 5 s.
    C2 live-other      something else listens (accepts, says nothing; the token files are in order): a window exits
                       nonzero within 25 s and a server within 5 s; the listener still accepts.
    C3 lock-held       the socket refuses while the instance lock is held, as a live server holds it: a window and a
                       server exit nonzero within 15 s.
  Refused, never deleted: for a window and for a server, each on a fresh setup, it exits nonzero within 15 s, no
  server is left, and what is there stays as it was (type, inode, mode, owner, bytes or link target, and a link's
  target too)
    R1 file            a regular file at the socket path.
    R2 link-file       a symbolic link to a file elsewhere.
    R3 link-stale      a symbolic link to a stale socket elsewhere.
    R4 link-dangling   a symbolic link to nothing; its target is not created.
    R5 fifo            a FIFO (and nothing hangs on it).
    R6 folder          a folder with a file in it.
    R7 shared-folder   a stale socket in a folder of mode 0777; the folder's mode stays too.
    R8 other-user      a stale socket owned by another user, in a private folder. If the gate cannot make one, the
                       check FAILS.
    R9 linked-folder   the socket's folder is a symbolic link.
  Message
    M  message         for R1 to R9, C2 and C3, what the window and the server write to stderr names the path (R7
                       and R9: the folder) and says why and what to do: R1 R5 R6 "is not a socket"; R2 R3 R4 "is a
                       symbolic link"; R8 "belongs to another user"; these seven also "move it away"; R7 "chmod
                       700"; R9 "symbolic link". C2 and C3: the path.

Faults (planted through BOLTTY_CONTROL_FAULT):

  stale-socket-refused     a stale socket is treated as before the fix. Expected: FAIL exactly S1 S2 S3 S4.
  stale-socket-unlink-any  the server, holding its instance lock, removes whatever is at the socket path (a folder
                           excepted) before it binds, without looking at its kind, its owner or whether it answers;
                           its check of the socket's folder stays. Expected: FAIL exactly C2 R1 R2 R3 R4 R5 R8 M.

Exit status: 0 PASS, 1 FAIL, 2 bad use.
"""

from __future__ import annotations

import argparse
import contextlib
import fcntl
import functools
import json
import os
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

from boltty_config_xml import mark_logo_shown
from boltty_gate_app import (
    clean_up_on_exit,
    closed,
    isolated_env,
    pin_binaries,
    render_env,
    start_xvfb,
    window_servers,
)

REPO = Path(__file__).resolve().parents[1]
SCRIPT = str(Path(__file__).resolve())
FAULTS = ("stale-socket-refused", "stale-socket-unlink-any")
NAMES = {
    "S1": "bare-stale",
    "S2": "real-leftover",
    "S3": "two-windows",
    "S4": "server-direct",
    "C1": "live-boltty",
    "C2": "live-other",
    "C3": "lock-held",
    "R1": "file",
    "R2": "link-file",
    "R3": "link-stale",
    "R4": "link-dangling",
    "R5": "fifo",
    "R6": "folder",
    "R7": "shared-folder",
    "R8": "other-user",
    "R9": "linked-folder",
    "M": "message",
}
OPEN_SECONDS = 15.0
REFUSE_SECONDS = 15.0
SECOND_SERVER_SECONDS = 5.0
SILENT_WINDOW_SECONDS = 25.0
DROPPED = ("XDG_", "BOLTTY", "WAYLAND", "DBUS", "GNOME", "GSETTINGS", "VTE", "DISPLAY", "TMUX")
results: dict[str, bool] = {}


class Fail(Exception):
    """A check could not be carried out as written."""


def until(ready: Callable[[], Any], what: str, seconds: float) -> Any:
    """The first true value `ready` returns within `seconds`."""
    end = time.monotonic() + seconds
    while True:
        value = ready()
        if value:
            return value
        if time.monotonic() > end:
            raise Fail(f"not within {seconds:.0f} s: {what}")
        time.sleep(0.05)


def ask(path: Path, requests: list[tuple[int, str, dict[str, object]]]) -> list[dict[str, Any]]:
    """The results of `requests` on one new owner connection to the server at `path`."""
    token = Path(f"{path}.owner").read_text(encoding="ascii")
    everything: list[tuple[int, str, dict[str, object]]] = [(3, "auth", {"token": token}), *requests]
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
        stream.settimeout(5)
        stream.connect(str(path))
        reader = stream.makefile("rb")
        found = []
        for number, (version, op, args) in enumerate(everything, 1):
            message = {"v": version, "id": str(number), "op": op, **args}
            stream.sendall(json.dumps(message).encode() + b"\n")
            reply = json.loads(reader.readline())
            if not reply.get("ok"):
                raise Fail(f"{op}: {reply.get('error')}")
            found.append(reply["result"])
        return found[1:]


def make_stale(path: Path) -> None:
    """A socket file with nobody listening, as a server that ended without cleaning up leaves it."""
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
        stream.bind(str(path))
    path.chmod(0o600)


def private_file(path: Path, text: str) -> None:
    """A file of mode 0600 holding `text`."""
    path.write_text(text, encoding="ascii")
    path.chmod(0o600)


def identity(path: Path) -> tuple[int, int] | None:
    """Which file is at `path`: its inode and change time, so a new file that reuses an inode still differs."""
    try:
        found = path.lstat()
    except FileNotFoundError:
        return None
    return found.st_ino, found.st_ctime_ns


def snapshot(path: Path) -> object:
    """Everything about the thing at `path` that must stay as it is; None when there is nothing."""
    try:
        found = path.lstat()
    except FileNotFoundError:
        return None
    holds: object = None
    if stat.S_ISLNK(found.st_mode):
        holds = os.readlink(path)
    elif stat.S_ISREG(found.st_mode):
        holds = path.read_bytes()
    elif stat.S_ISDIR(found.st_mode):
        holds = sorted(entry.name for entry in path.iterdir())
    return found.st_mode, found.st_ino, found.st_uid, holds


class Case:
    """One check's own folder, socket and environment, and the processes started in them."""

    def __init__(self, suite: Suite, name: str) -> None:
        self.suite = suite
        self.folder = suite.work / name
        self.folder.mkdir(mode=0o700)
        for part in ("home", "config", "data", "state", "cache", "runtime"):
            (self.folder / part).mkdir(mode=0o700)
        self.socket_folder = self.folder / "r"
        self.sock = self.socket_folder / "s.sock"
        self.processes: list[subprocess.Popen[bytes]] = []
        self.started = 0
        suite.cases.append(self)

    def make_socket_folder(self) -> None:
        """The usual private folder for the socket."""
        self.socket_folder.mkdir(mode=0o700)

    def start(
        self, arguments: list[str], program: Path | None = None
    ) -> tuple[subprocess.Popen[bytes], Path, Path]:
        """Starts `program` (the window unless given) with `arguments`; returns it, its error output's file and its control record's file."""
        self.started += 1
        errors = self.folder / f"{self.started}.err"
        record = self.folder / f"{self.started}.controls.jsonl"
        environment = dict(self.suite.environment)
        mark_logo_shown(str(self.folder / "state"))
        environment.update(
            HOME=str(self.folder / "home"),
            XDG_CONFIG_HOME=str(self.folder / "config"),
            XDG_DATA_HOME=str(self.folder / "data"),
            XDG_STATE_HOME=str(self.folder / "state"),
            XDG_CACHE_HOME=str(self.folder / "cache"),
            XDG_RUNTIME_DIR=str(self.folder / "runtime"),
            BOLTTY_CONTROL_RECORD=str(record),
        )
        with errors.open("wb") as log:
            process = subprocess.Popen(
                [str(program or self.suite.app), *arguments],
                env=environment,
                cwd=self.folder / "home",
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=log,
            )
        self.processes.append(process)
        return process, errors, record

    def window(self) -> tuple[subprocess.Popen[bytes], Path, Path]:
        """A window on this case's socket."""
        return self.start(["--socket", str(self.sock)])

    def server(self) -> tuple[subprocess.Popen[bytes], Path, Path]:
        """A session server on this case's socket."""
        program = Path(self.suite.app).with_name("boltty-server")
        return self.start(["--server", "--socket", str(self.sock)], program)

    def servers(self) -> list[int]:
        """Every session server running for this case's socket."""
        return window_servers(self.sock)

    def live_server(self) -> subprocess.Popen[bytes]:
        """A server that is up and answering."""
        process, errors, _ = self.server()

        def answers() -> bool:
            if process.poll() is not None:
                raise Fail(f"the server exited: {said(errors)}")
            try:
                ask(self.sock, [])
            except (OSError, ValueError, Fail):
                return False
            return True

        until(answers, "the setup's server answers", 10)
        return process

    def close(self) -> None:
        """Stops this case's own processes, then any session server left on its socket."""
        for process in self.processes:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)
        for number in (signal.SIGTERM, signal.SIGKILL):
            for pid in self.servers():
                with contextlib.suppress(ProcessLookupError):
                    os.kill(pid, number)
            with contextlib.suppress(Fail):
                until(lambda: not self.servers(), "the servers stop", 5)


class Suite:
    """The run's work folder, display, binary and cases."""

    def __init__(self, work: Path, app: Path, fault: str | None) -> None:
        self.work, self.app = work, app
        self.cases: list[Case] = []
        self.messages: list[tuple[str, str, Path, str]] = []  # check, who, case folder, what it wrote
        self.display: subprocess.Popen[bytes] | None = None
        clean_up_on_exit(self)
        base = isolated_env()
        self.environment = {key: value for key, value in base.items() if not key.startswith(DROPPED)}
        self.environment.update(SHELL="/bin/bash", TZ="UTC", GSETTINGS_BACKEND="memory", LP_NUM_THREADS=os.environ.get("LP_NUM_THREADS", "8"))
        render_env(self.environment)
        if fault:
            self.environment["BOLTTY_CONTROL_FAULT"] = fault
        self.display, self.environment["DISPLAY"] = start_xvfb("1440x1000x24")

    def close(self) -> None:
        """Ends every case's processes and the display."""
        for case in self.cases:
            case.close()
        if self.display and self.display.poll() is None:
            self.display.terminate()
            self.display.wait(timeout=10)
        closed(self)


def said(errors: Path) -> str:
    """The last of what a process wrote to its error output."""
    text = errors.read_text(encoding="utf-8", errors="replace").strip()
    return text[-300:] if text else "(nothing on stderr)"


def drawn(record: Path) -> bool:
    """Whether the window's control record shows its main window."""
    try:
        text = record.read_text(encoding="utf-8", errors="replace")
    except FileNotFoundError:
        return False
    for line in text.splitlines():
        with contextlib.suppress(ValueError):
            entry = json.loads(line)
            if entry.get("record") == "screen" and entry.get("screen") == "main-window":
                return True
    return False


def served_by(spawned: int) -> int:
    """The session server a started boltty-server runs: the started process itself, or, when that process is the
    server's reaper (`--reaper` in its command line, a server without a unit of its own), its child running the same
    program. A process that cannot be read is returned as it is."""
    try:
        argv = Path(f"/proc/{spawned}/cmdline").read_bytes().split(b"\0")
        exe = os.readlink(f"/proc/{spawned}/exe")
    except OSError:
        return spawned
    if b"--reaper" not in argv:
        return spawned
    found = []
    for task in Path(f"/proc/{spawned}/task").iterdir():
        for child in (task / "children").read_text().split():
            try:
                if os.readlink(f"/proc/{child}/exe") == exe:
                    found.append(int(child))
            except OSError:
                continue
    return found[0] if len(found) == 1 else spawned


def live(pid: int) -> bool:
    """Whether `pid` is a live process (a zombie counts as gone)."""
    try:
        return "State:\tZ" not in Path(f"/proc/{pid}/status").read_text()
    except OSError:
        return False


def opened(case: Case, windows: list[tuple[subprocess.Popen[bytes], Path, Path]], before: object) -> list[str]:
    """The problems with "these windows opened on this socket", which held the file `before`."""
    state = ["nothing yet"]
    found_pid = [0]

    def all_open() -> bool:
        for process, errors, _ in windows:
            if process.poll() is not None:
                raise Fail(f"a window exited {process.returncode}: {said(errors)}")
        missing = sum(not drawn(record) for _, _, record in windows)
        if missing:
            state[0] = f"{missing} window(s) have not drawn the main window"
            return False
        try:
            hello, tabs = ask(case.sock, [(3, "hello", {}), (1, "list_tabs", {})])
        except (OSError, ValueError, Fail) as problem:
            state[0] = f"no owner connection: {problem}"
            return False
        servers = case.servers()
        if servers != [hello["server_pid"]]:
            state[0] = f"server processes {servers}, hello names {hello['server_pid']}"
            return False
        if not tabs["tabs"]:
            state[0] = "the server lists no tab"
            return False
        found_pid[0] = hello["server_pid"]
        return True

    try:
        until(all_open, "the window opens", OPEN_SECONDS)
    except Fail as problem:
        return [f"{problem} ({state[0]})"]
    return new_socket(case.sock, before)


def new_socket(path: Path, before: object) -> list[str]:
    """The problems with "a new socket of mode 0600 stands where the stale one did"."""
    try:
        found = path.lstat()
    except FileNotFoundError:
        return ["no socket afterwards"]
    problems = []
    if not stat.S_ISSOCK(found.st_mode) or identity(path) == before:
        problems.append("the socket path does not hold a new socket")
    if stat.S_IMODE(found.st_mode) != 0o600:
        problems.append(f"socket mode {stat.S_IMODE(found.st_mode):o}, expected 600")
    return problems


def exits_nonzero(process: subprocess.Popen[bytes], errors: Path, seconds: float) -> list[str]:
    """The problems with "this process exits nonzero within `seconds`"."""
    try:
        code = process.wait(timeout=seconds)
    except subprocess.TimeoutExpired:
        return [f"still running after {seconds:.0f} s"]
    return [] if code != 0 else [f"exit status 0: {said(errors)}"]


def prefixed(who: str, problems: list[str]) -> list[str]:
    """`problems`, each saying which of the window and the server it is about."""
    return [f"{who}: {problem}" for problem in problems]


# ---------------------------------------------------------------- recovery


def stale_case(suite: Suite, name: str) -> tuple[Case, object]:
    """A case whose socket path holds a bare stale socket, and which file that is."""
    case = Case(suite, name)
    case.make_socket_folder()
    make_stale(case.sock)
    return case, identity(case.sock)


def bare_stale(suite: Suite) -> list[str]:
    """S1."""
    case, before = stale_case(suite, "S1")
    return opened(case, [case.window()], before)


def real_leftover(suite: Suite) -> list[str]:
    """S2: what a killed server really leaves."""
    case = Case(suite, "S2")
    case.make_socket_folder()
    server = case.live_server()
    tab = ask(case.sock, [(1, "open_tab", {"allow_agent": False})])[0]["tab_id"]
    ask(case.sock, [(1, "run", {"tab_id": tab, "argv": ["sleep", "60"], "cwd": str(case.folder)})])
    # SIGKILL to the started process (the server's reaper) would reach the server as a SIGTERM, a clean stop, so the
    # server hello names is killed itself, then the reaper.
    pid = served_by(server.pid)
    os.kill(pid, signal.SIGKILL)
    until(lambda: not live(pid), "the killed server is gone", 5)
    server.kill()
    server.wait(timeout=5)
    left = [Path(f"{case.sock}{suffix}") for suffix in ("", ".owner", ".lock")]
    if missing := [path.name for path in left if not path.exists()]:
        return [f"the setup is not as written: the killed server left no {', '.join(missing)}"]
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as probe:
        try:
            probe.connect(str(case.sock))
        except ConnectionRefusedError:
            pass
        else:
            return ["the setup is not as written: something still listens"]
    return opened(case, [case.window()], identity(case.sock))


def two_windows(suite: Suite) -> list[str]:
    """S3."""
    case, before = stale_case(suite, "S3")
    return opened(case, [case.window(), case.window()], before)


def server_direct(suite: Suite) -> list[str]:
    """S4."""
    case, before = stale_case(suite, "S4")
    process, errors, _ = case.server()

    def answers() -> bool:
        if process.poll() is not None:
            raise Fail(f"the server exited {process.returncode}: {said(errors)}")
        try:
            hello = ask(case.sock, [(3, "hello", {})])[0]
        except (OSError, ValueError, Fail):
            return False
        return bool(hello["server_pid"] == served_by(process.pid))

    try:
        until(answers, "the server answers hello", 5)
    except Fail as problem:
        return [str(problem)]
    return new_socket(case.sock, before)


# ---------------------------------------------------------------- controls


def live_boltty(suite: Suite) -> list[str]:
    """C1."""
    case = Case(suite, "C1")
    case.make_socket_folder()
    server = case.live_server()
    tab = ask(case.sock, [(1, "open_tab", {"allow_agent": False})])[0]["tab_id"]
    ask(case.sock, [(1, "run", {"tab_id": tab, "argv": ["sleep", "600"], "cwd": str(case.folder)})])
    before = identity(case.sock)
    window = case.window()
    try:
        until(lambda: drawn(window[2]) or window[0].poll() is not None, "the window draws", OPEN_SECONDS)
    except Fail as problem:
        return [f"window: {problem}"]
    problems = []
    if window[0].poll() is not None:
        problems.append(f"window: exited {window[0].returncode}: {said(window[1])}")
    second, errors, _ = case.server()
    problems += prefixed("second server", exits_nonzero(second, errors, SECOND_SERVER_SECONDS))
    if server.poll() is not None:
        return [*problems, "the live server ended"]
    hello, tabs = ask(case.sock, [(3, "hello", {}), (1, "list_tabs", {})])
    pid = served_by(server.pid)
    if hello["server_pid"] != pid or case.servers() != [pid]:
        problems.append(f"another server: hello {hello['server_pid']}, processes {case.servers()}, not {pid}")
    if tab not in [entry["tab_id"] for entry in tabs["tabs"]]:
        problems.append(f"its tab {tab} is gone")
    if identity(case.sock) != before:
        problems.append("the live socket was removed, replaced or changed")
    return problems


def still_accepts(path: Path, accepted: list[socket.socket]) -> list[str]:
    """The problems with "the listener at `path` still accepts a new connection"."""
    count = len(accepted)
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as probe:
        probe.connect(str(path))
        try:
            until(lambda: len(accepted) > count, "the listener accepts", 2)
        except Fail as problem:
            return [str(problem)]
    return []


def live_other(suite: Suite) -> list[str]:
    """C2: something that is not Boltty, or not answering, listens on the path."""
    problems = []
    for who in ("window", "server"):
        case = Case(suite, f"C2-{who}")
        case.make_socket_folder()
        private_file(Path(f"{case.sock}.owner"), "ab" * 32)
        private_file(Path(f"{case.sock}.owner.lock"), "")
        accepted: list[socket.socket] = []
        listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        listener.bind(str(case.sock))
        case.sock.chmod(0o600)
        listener.listen(64)

        def accept(listening: socket.socket = listener, held: list[socket.socket] = accepted) -> None:
            with contextlib.suppress(OSError):
                while True:
                    held.append(listening.accept()[0])

        threading.Thread(target=accept, daemon=True).start()
        try:
            before = identity(case.sock)
            process, errors, _ = case.window() if who == "window" else case.server()
            limit = SILENT_WINDOW_SECONDS if who == "window" else SECOND_SERVER_SECONDS
            found = exits_nonzero(process, errors, limit)
            suite.messages.append(("C2", who, case.folder, errors.read_text(encoding="utf-8", errors="replace")))
            if identity(case.sock) != before:
                found.append("the listening socket was removed, replaced or changed")
            else:
                found += still_accepts(case.sock, accepted)
            problems += prefixed(who, found)
        finally:
            case.close()
            listener.close()
            for held in accepted:
                held.close()
    return problems


def lock_held(suite: Suite) -> list[str]:
    """C3: the instance lock is held, as by a server that is starting or no longer listens."""
    problems = []
    for who in ("window", "server"):
        case, before = stale_case(suite, f"C3-{who}")
        lock = Path(f"{case.sock}.lock")
        private_file(lock, "")
        with lock.open("rb+") as held:
            fcntl.flock(held, fcntl.LOCK_EX | fcntl.LOCK_NB)
            process, errors, _ = case.window() if who == "window" else case.server()
            found = exits_nonzero(process, errors, REFUSE_SECONDS)
            suite.messages.append(("C3", who, case.folder, errors.read_text(encoding="utf-8", errors="replace")))
            if identity(case.sock) != before:
                found.append("the socket was removed, replaced or changed under a held lock")
            case.close()
        problems += prefixed(who, found)
    return problems


# ---------------------------------------------------------------- refused, never deleted

Setup = Callable[[Case], list[Path]]


def a_file(case: Case) -> list[Path]:
    """R1."""
    case.make_socket_folder()
    private_file(case.sock, "keep me\n")
    return [case.sock]


def elsewhere(case: Case) -> Path:
    """A private folder beside the socket's, for a link's target."""
    folder = case.folder / "elsewhere"
    folder.mkdir(mode=0o700)
    return folder


def a_link_to_a_file(case: Case) -> list[Path]:
    """R2."""
    case.make_socket_folder()
    target = elsewhere(case) / "file"
    private_file(target, "keep me\n")
    case.sock.symlink_to(target)
    return [case.sock, target]


def a_link_to_a_stale_socket(case: Case) -> list[Path]:
    """R3."""
    case.make_socket_folder()
    target = elsewhere(case) / "t.sock"
    make_stale(target)
    case.sock.symlink_to(target)
    return [case.sock, target]


def a_dangling_link(case: Case) -> list[Path]:
    """R4."""
    case.make_socket_folder()
    target = elsewhere(case) / "nothing"
    case.sock.symlink_to(target)
    return [case.sock, target]


def a_fifo(case: Case) -> list[Path]:
    """R5."""
    case.make_socket_folder()
    os.mkfifo(case.sock, 0o600)
    return [case.sock]


def a_folder(case: Case) -> list[Path]:
    """R6."""
    case.make_socket_folder()
    case.sock.mkdir(mode=0o700)
    private_file(case.sock / "kept", "keep me\n")
    return [case.sock, case.sock / "kept"]


def a_shared_folder(case: Case) -> list[Path]:
    """R7."""
    case.make_socket_folder()
    make_stale(case.sock)
    case.socket_folder.chmod(0o777)
    return [case.socket_folder, case.sock]


def another_users_socket(case: Case) -> list[Path]:
    """R8: the first subordinate user id takes the socket over, which needs no root."""
    case.make_socket_folder()
    make_stale(case.sock)
    command = ["unshare", "--user", "--map-auto", "--map-root-user", "chown", "1:1", str(case.sock)]
    done = subprocess.run(command, check=False, capture_output=True, text=True, timeout=10)
    if done.returncode != 0 or case.sock.lstat().st_uid == os.getuid():
        raise Fail(f"cannot make a socket owned by another user: {done.stderr.strip() or done.returncode}")
    return [case.sock]


def a_linked_folder(case: Case) -> list[Path]:
    """R9."""
    real = case.folder / "real"
    real.mkdir(mode=0o700)
    make_stale(real / case.sock.name)
    case.socket_folder.symlink_to(real)
    return [case.socket_folder, real, real / case.sock.name]


def refused(suite: Suite, number: str, setup: Setup) -> list[str]:
    """One refusal, for a window and for a server, each on a fresh setup."""
    problems = []
    for who in ("window", "server"):
        case = Case(suite, f"{number}-{who}")
        watched = setup(case)
        before = [snapshot(path) for path in watched]
        process, errors, _ = case.window() if who == "window" else case.server()
        found = exits_nonzero(process, errors, REFUSE_SECONDS)
        if not found and case.servers():
            found.append(f"a server is left running: {case.servers()}")
        suite.messages.append((number, who, case.folder, errors.read_text(encoding="utf-8", errors="replace")))
        for path, was in zip(watched, before, strict=True):
            if snapshot(path) != was:
                now = "is gone" if snapshot(path) is None else "changed" if was is not None else "was created"
                found.append(f"{path.relative_to(case.folder)} {now}")
        case.close()
        problems += prefixed(who, found)
    return problems


# ---------------------------------------------------------------- the messages

PHRASES: dict[str, tuple[str, tuple[str, ...]]] = {
    "R1": ("r/s.sock", ("is not a socket", "move it away")),
    "R2": ("r/s.sock", ("is a symbolic link", "move it away")),
    "R3": ("r/s.sock", ("is a symbolic link", "move it away")),
    "R4": ("r/s.sock", ("is a symbolic link", "move it away")),
    "R5": ("r/s.sock", ("is not a socket", "move it away")),
    "R6": ("r/s.sock", ("is not a socket", "move it away")),
    "R7": ("r", ("chmod 700",)),
    "R8": ("r/s.sock", ("belongs to another user", "move it away")),
    "R9": ("r", ("symbolic link",)),
    "C2": ("r/s.sock", ()),
    "C3": ("r/s.sock", ()),
}


def messages(suite: Suite) -> list[str]:
    """M, over what the refusals and the controls wrote; each of them must have been run."""
    problems = []
    seen = {(number, who) for number, who, _, _ in suite.messages}
    for number, (named, phrases) in PHRASES.items():
        for who in ("window", "server"):
            if (number, who) not in seen:
                problems.append(f"{number} {who}: nothing to judge")
    for number, who, folder, text in suite.messages:
        named, phrases = PHRASES[number]
        missing = [phrase for phrase in (str(folder / named), *phrases) if phrase not in text]
        if missing:
            last = text.strip().splitlines()[-1] if text.strip() else "(nothing)"
            shortened = last.replace(str(folder), "<case>")
            wanted = [phrase.replace(str(folder), "<case>") for phrase in missing]
            problems.append(f"{number} {who} lacks {wanted} in: {shortened[-200:]}")
    return problems


# ---------------------------------------------------------------- the run


def check(number: str, problems: list[str]) -> None:
    """Records and prints one check's result: it passes when there are no problems."""
    results[number] = not problems
    print(f"{'FAIL' if problems else 'PASS'} {number} {NAMES[number]}", flush=True)
    for problem in problems:
        print(f"  {problem}", flush=True)


def run_checks(app: Path, fault: str | None, keep: bool) -> None:
    """All checks, with every process stopped however they end."""
    work = Path(tempfile.mkdtemp(prefix="ss-", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    suite = None
    refusals: dict[str, Setup] = {
        "R1": a_file,
        "R2": a_link_to_a_file,
        "R3": a_link_to_a_stale_socket,
        "R4": a_dangling_link,
        "R5": a_fifo,
        "R6": a_folder,
        "R7": a_shared_folder,
        "R8": another_users_socket,
        "R9": a_linked_folder,
    }
    checks: dict[str, Callable[[Suite], list[str]]] = {
        "S1": bare_stale,
        "S2": real_leftover,
        "S3": two_windows,
        "S4": server_direct,
        "C1": live_boltty,
        "C2": live_other,
        "C3": lock_held,
    }
    for number, setup in refusals.items():
        checks[number] = functools.partial(refused, number=number, setup=setup)
    checks["M"] = messages
    errors = (Fail, OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError)
    try:
        suite = Suite(work, app, fault)
        for number, body in checks.items():
            try:
                check(number, body(suite))
            except errors as problem:
                check(number, [f"stopped: {problem!r}"])
            for case in suite.cases:
                case.close()
    except errors as problem:
        for number in checks:
            if number not in results:
                check(number, [f"not run: {problem!r}"])
    finally:
        if suite:
            suite.close()
        if keep:
            print(f"note: work folder kept: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


def main() -> int:
    """Takes the gate lock, pins the binary, runs the checks and prints the verdict."""
    parser = argparse.ArgumentParser(description="A stale socket is replaced; nothing else is ever removed.")
    default = os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty")
    parser.add_argument("--app", type=Path, default=Path(default))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--keep", action="store_true")
    options = parser.parse_args()
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        folder = os.environ.get("BOLTTY_GATE_TMP") or tempfile.gettempdir()
        lock = os.environ.get("BOLTTY_GATE_LOCK") or f"{folder}/boltty-gate.lock"
        environment = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe("flock", ["flock", lock, sys.executable, "-B", SCRIPT, *sys.argv[1:]], environment)
    if not options.app.is_file():
        print(
            f"FAIL no window binary at {options.app} (scripts/build-programs.sh "
            "--faults --release)"
        )
        return 1
    pinned = Path(tempfile.mkdtemp(prefix="ss-pin-", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    try:
        (app,) = pin_binaries([options.app.resolve()], pinned)
        run_checks(app, options.fault, options.keep)
    finally:
        shutil.rmtree(pinned, ignore_errors=True)
    failed = [number for number in NAMES if not results.get(number)]
    print(f"gate-stale-socket: FAIL {' '.join(failed)}" if failed else "gate-stale-socket: PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
