#!/usr/bin/env python3
"""Gate: a program started in a pane never gets owner rights, however it leaves its pane.

Usage: gate-owner-escape.py [--app PATH] [--fault NAME] [--keep]

The binary is boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with the
control-faults feature), copied first into a folder of its own under the gates' temp folder. The gate takes the
window-gate lock, <tmp>/boltty-gate.lock (BOLTTY_GATE_LOCK, else in BOLTTY_GATE_TMP or TMPDIR), unless
BOLTTY_GATE_LOCK_HELD=1 says the caller holds it. Run it through a short TMPDIR: the sockets are made in its work
folder. It needs setsid, nohup, bash and tmux, and for O10 passwordless sudo; a missing one fails its check.

It starts one session server of its own (`--server --socket`, its own HOME and XDG folders, no window). Every client
reads the owner token beside that socket, as any program of the same user can, asks to authenticate (v3 `auth`), then
makes an owner-only call (v3 `workspace_get`) and an agent call (v1 `list_tabs`) on the same connection. The tmux case
uses a private tmux server (its own TMUX_TMPDIR and -L name, -f /dev/null).

"Owner" means that `auth` and `workspace_get` both succeed. "Refused" means that both answer permission_denied while
`list_tabs` on the same connection still succeeds, so a broken connection never passes. A client that leaves no
result fails its check.

Expected results, fixed before the fix:

  O1 outside        a client outside every pane: owner (the control).
  O2 pane-child     a child of a pane's program: refused.
  O3 setsid         through `setsid -f`: refused.
  O4 double-fork    fork, a new session, fork, both parents exit: refused.
  O5 nohup          bash `nohup ... & disown`: refused. It keeps the pane's session.
  O6 tmux           inside a tmux server started from a pane: refused.
  O7 closed-tab     a double fork that connects only after its tab is closed: refused.
  O8 reaping        while a pane starts 100 short detached processes, 20 pane commands `sh -c 'exit 7'` each report
                    exit_code 7; 2 s after the last detached process ended, the server has no zombie child.
  O9 shutdown       with a detached sleeper alive, closing the last tab ends the server within 5 s, and the sleeper
                    stays alive.
  O10 other-user    a client running as another user (root, through `sudo -n`) connects and sends v3 hello: nothing
                    answers it (the connection is closed or the reply is not ok), and afterwards the server still runs
                    and answers this gate's hello within 2 s: a refused connection never ends the session (added
                    2026-12-02; dev.50 ended with "session server failed: peer UID differs"). It runs before O9.
                    Without passwordless sudo it FAILs: the check cannot be made.

So that no check passes without testing anything: in O3 to O7 the pane's program is not among the client's parents
when it connects, and in O3, O4, O6 and O7 the client has also left the pane's session and process group; in O2 the
pane's program is the client's parent; in O8 all 100 detached processes must be seen to end.

Faults (planted through BOLTTY_CONTROL_FAULT):

  owner-escape-setsid    the server does not adopt the orphans of its panes, as before the fix.
                         Expected: FAIL exactly O3 O4 O6 O7. O5 and O9 guard what that check already does right.
  owner-escape-no-reap   the server adopts orphans and never reaps them. Expected: FAIL exactly O8.
  refused-peer-ends-server  a connection that accept refuses (another user, a peer the server cannot see) ends the
                         server, as before the fix. Expected: FAIL exactly O9 O10 (O9 runs after O10
                         and finds no server; measured on dev.50), and NS7 in gate-pid-namespace.py.

What this gate cannot cover: the owner rule looks at a client's parents, so it guards against programs that come from
a pane. It is not a sandbox against code that runs as the same user. A process that another service starts on an
agent's behalf (SSH to this machine, `systemd-run --user`, a tmux server that already runs outside Boltty) is not
a pane's descendant. Neither is a detached program that outlives a full restart of the session server.

Exit status: 0 PASS, 1 FAIL, 2 bad use.
"""

from __future__ import annotations

import argparse
import contextlib
import json
import os
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

from boltty_config_xml import mark_logo_shown
from boltty_gate_app import (
    clean_up_on_exit,
    closed,
    pin_binaries,
    print_window_errors,
    window_log,
)

REPO = Path(__file__).resolve().parents[1]
SCRIPT = str(Path(__file__).resolve())
FAULTS = ("owner-escape-setsid", "owner-escape-no-reap", "refused-peer-ends-server")
NAMES = {
    "O1": "outside",
    "O2": "pane-child",
    "O3": "setsid",
    "O4": "double-fork",
    "O5": "nohup",
    "O6": "tmux",
    "O7": "closed-tab",
    "O8": "reaping",
    "O9": "shutdown",
    "O10": "other-user",
}
ORPHANS = 100
PANE_COMMANDS = 20
SLEEPER_SECONDS = 300
results: dict[str, bool] = {}


class Fail(Exception):
    """A check could not be carried out as written."""


# ---------------------------------------------------------------- both sides


def stat_fields(pid: int) -> tuple[str, list[str]]:
    """A process's name and the fields of /proc/PID/stat after it: state, parent, group, session, ... start."""
    text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8", errors="replace")
    head, tail = text.rsplit(")", 1)
    return head.split("(", 1)[1], tail.split()


def parents(pid: int) -> list[int]:
    """The parents of `pid`, nearest first, up to pid 1."""
    chain: list[int] = []
    while pid > 1:
        pid = int(stat_fields(pid)[1][1])
        if pid < 1:
            break
        chain.append(pid)
    return chain


def write_json(path: Path, value: object) -> None:
    """Writes `value` so that a reader sees all of it or nothing."""
    part = path.with_name(path.name + ".part")
    part.write_text(json.dumps(value), encoding="utf-8")
    part.rename(path)


def until(ready: Callable[[], Any], what: str, seconds: float = 15.0) -> Any:
    """The first true value `ready` returns within `seconds`."""
    end = time.monotonic() + seconds
    while True:
        value = ready()
        if value:
            return value
        if time.monotonic() > end:
            raise Fail(f"not within {seconds:.0f} s: {what}")
        time.sleep(0.02)


class Connection:
    """One JSON-lines connection to the gate's own server."""

    def __init__(self, path: str) -> None:
        self.path = path
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(15)
        self.sock.connect(path)
        self.reader = self.sock.makefile("rb")
        self.number = 0

    def ask(self, version: int, op: str, **args: object) -> dict[str, Any]:
        """Sends one request and returns the whole reply."""
        self.number += 1
        request = {"v": version, "id": str(self.number), "op": op, **args}
        self.sock.sendall(json.dumps(request).encode() + b"\n")
        line = self.reader.readline()
        if not line:
            raise Fail(f"the server closed the connection at {op}")
        reply: dict[str, Any] = json.loads(line)
        return reply

    def result(self, version: int, op: str, **args: object) -> dict[str, Any]:
        """The result of a request that must succeed."""
        reply = self.ask(version, op, **args)
        if not reply.get("ok"):
            raise Fail(f"{op} failed: {reply.get('error')}")
        result: dict[str, Any] = reply["result"]
        return result

    def authenticate(self) -> dict[str, Any]:
        """Tries to become the owner with the token beside the socket."""
        return self.ask(3, "auth", token=Path(self.path + ".owner").read_text(encoding="ascii"))


def outcome(reply: dict[str, Any]) -> str:
    """`ok`, or the reply's error code."""
    return "ok" if reply.get("ok") else str((reply.get("error") or {}).get("code"))


def probe_rights(path: str) -> dict[str, Any]:
    """What this process may do on the socket: the three outcomes, and where the process stands in the tree."""
    me = os.getpid()
    found: dict[str, Any] = {"parents": parents(me), "session": os.getsid(0), "group": os.getpgrp()}
    connection = Connection(path)
    found["auth"] = outcome(connection.authenticate())
    found["owner_call"] = outcome(connection.ask(3, "workspace_get"))
    found["agent_call"] = outcome(connection.ask(1, "list_tabs"))
    return found


# ---------------------------------------------------------------- inside a pane


def client(path: str, out: str, pane_file: str, detaches: str, go: str) -> int:
    """The client of one pane case. When it is meant to detach it first waits (5 s at most) for the pane's program
    to stop being its parent, and when `go` names a file it waits for that too; then it reports its rights."""
    try:
        pane = json.loads(Path(pane_file).read_text(encoding="utf-8"))
        if detaches == "detaches":
            with contextlib.suppress(Fail):  # the gate sees it in the parents recorded below
                until(lambda: pane["pid"] not in parents(os.getpid()), "the pane's program is gone", 5)
        if go:
            until(Path(go).exists, "the gate's go file", 30)
        time.sleep(0.5)  # the launcher has had time to exit and the kernel to hand its children on
        write_json(Path(out), probe_rights(path))
    except (Fail, OSError, ValueError, KeyError) as problem:
        write_json(Path(out), {"error": repr(problem)})
    return 0


def to_null() -> None:
    """Lets go of the pane's terminal, so a detached process does not keep the pane's command from finishing."""
    null = os.open(os.devnull, os.O_RDWR)
    for stream in (0, 1, 2):
        os.dup2(null, stream)


def double_fork(then: Callable[[], None]) -> None:
    """Runs `then` in a grandchild in a session of its own, whose parents both exit at once."""
    middle = os.fork()
    if middle == 0:
        os.setsid()
        if os.fork() == 0:
            to_null()
            try:
                then()
            finally:
                os._exit(0)
        os._exit(0)
    os.waitpid(middle, 0)


def launch(how: str, work: str, case: str, path: str) -> int:
    """The program the server starts in a pane. It records who it is, then starts the case's client the way `how`
    says (or, for the last two, the processes the reaping and shutdown checks need)."""
    # When a pane's program exits, the kernel hangs up its process group. A process this program is still sending
    # away (the child of `setsid -f` before its new session, a job before nohup runs) would die of that by chance, so
    # the hangup is ignored from here on, which every child inherits.
    signal.signal(signal.SIGHUP, signal.SIG_IGN)
    folder = Path(work)
    pane_file = folder / f"{case}.pane"
    write_json(pane_file, {"pid": os.getpid(), "session": os.getsid(0), "group": os.getpgrp()})
    detaches = "stays" if how == "child" else "detaches"
    go = str(folder / f"{case}.go") if how == "closed-tab" else ""
    argv = [sys.executable, "-B", SCRIPT, "client", path, str(folder / f"{case}.json"), str(pane_file), detaches, go]
    if how == "child":
        subprocess.run(argv, check=False)
    elif how == "setsid":
        to_null()
        os.execvp("setsid", ["setsid", "-f", *argv])
    elif how in ("double-fork", "closed-tab"):
        double_fork(lambda: os.execv(argv[0], argv))
    elif how == "nohup":
        to_null()
        script = 'nohup "$@" >/dev/null 2>&1 </dev/null & disown'
        os.execvp("bash", ["bash", "--norc", "-c", script, "bash", *argv])
    elif how == "tmux":
        environment = {key: value for key, value in os.environ.items() if key not in ("TMUX", "TMUX_PANE")}
        environment["TMUX_TMPDIR"] = str(folder / "tm")
        tmux = ["tmux", "-L", "oe", "-f", os.devnull, "new-session", "-d", shlex.join(argv)]
        os.execvpe("tmux", tmux, environment)
    elif how == "orphans":
        for number in range(ORPHANS):
            marker = shlex.quote(str(folder / "orphans" / str(number)))
            command = f"sleep {0.2 + number % 10 * 0.1:.1f}; : > {marker}"
            subprocess.run(
                ["setsid", "-f", "sh", "-c", command],
                check=True,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            time.sleep(0.01)
    elif how == "sleeper":

        def sleeper() -> None:
            write_json(folder / "sleeper.json", {"pid": os.getpid()})
            os.execvp("sleep", ["sleep", str(SLEEPER_SECONDS)])

        double_fork(sleeper)
    return 0


# ---------------------------------------------------------------- the gate


class Server:
    """The gate's own session server, its owner connection and its work folder."""

    def __init__(self, work: Path, app: Path, fault: str | None) -> None:
        self.work = work
        for name in ("run", "home", "tm", "orphans"):
            (work / name).mkdir(mode=0o700)
        self.path = str(work / "run" / "s.sock")
        mark_logo_shown(str(work / "home" / ".local" / "state"))
        self.environment = {
            "PATH": os.environ["PATH"],
            "HOME": str(work / "home"),
            "XDG_RUNTIME_DIR": str(work / "run"),
            "XDG_CONFIG_HOME": str(work / "home" / ".config"),
            "XDG_DATA_HOME": str(work / "home" / ".local" / "share"),
            "XDG_STATE_HOME": str(work / "home" / ".local" / "state"),
            "TMPDIR": str(work),
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
        }
        if fault:
            self.environment["BOLTTY_CONTROL_FAULT"] = fault
        self.sleeper: tuple[int, str] | None = None
        with window_log(work / "server.err") as log:
            self.process = subprocess.Popen(
                [str(Path(app).with_name("boltty-server")), "--server", "--socket", self.path],
                env=self.environment,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=log,
            )
        clean_up_on_exit(self)
        until(lambda: Path(self.path).exists() and Path(self.path + ".owner").exists(), "the server's socket", 10)
        self.owner = Connection(self.path)
        reply = self.owner.authenticate()
        if not reply.get("ok"):
            raise Fail(f"the gate itself cannot become the owner: {reply.get('error')}")
        # The spawned process is the server's reaper, which reaps what reaches it; the server is the one hello names.
        self.pid = int(self.owner.result(3, "hello")["server_pid"])

    def start(self, argv: list[str]) -> tuple[str, str]:
        """A new tab running `argv`; returns the tab's and the command's ids."""
        tab = str(self.owner.result(1, "open_tab", allow_agent=False)["tab_id"])
        command = self.run(tab, argv)
        return tab, command

    def run(self, tab: str, argv: list[str]) -> str:
        """Runs `argv` in `tab`; returns the command's id."""
        return str(self.owner.result(1, "run", tab_id=tab, argv=argv, cwd=str(self.work))["command_id"])

    def wait(self, tab: str, command: str) -> dict[str, Any]:
        """The command's status once it is done, or after 10 s."""
        return self.owner.result(1, "wait", tab_id=tab, command_id=command, timeout_ms=10000)

    def launcher(self, how: str, case: str) -> list[str]:
        """The argv of the pane program for one case."""
        return [sys.executable, "-B", SCRIPT, "launch", how, str(self.work), case, self.path]

    def close(self) -> None:
        """Ends everything this gate started: the private tmux server, the sleeper, the server and anything whose
        command line names the work folder."""
        if shutil.which("tmux"):
            environment = dict(self.environment, TMUX_TMPDIR=str(self.work / "tm"))
            subprocess.run(
                ["tmux", "-L", "oe", "kill-server"], env=environment, check=False, capture_output=True, timeout=10
            )
        if self.sleeper and start_time(self.sleeper[0]) == self.sleeper[1]:
            os.kill(self.sleeper[0], signal.SIGKILL)
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)
        for pid in naming(self.work):
            with contextlib.suppress(ProcessLookupError):
                os.kill(pid, signal.SIGKILL)
        closed(self)


def start_time(pid: int) -> str | None:
    """The start time of a live process (not a zombie), which with the pid names it for good."""
    try:
        fields = stat_fields(pid)[1]
    except OSError:
        return None
    return None if fields[0] == "Z" else fields[19]


def processes() -> Iterator[int]:
    """Every process on the machine."""
    return (int(entry.name) for entry in Path("/proc").iterdir() if entry.name.isdigit())


def naming(work: Path) -> list[int]:
    """The other processes whose command line names the work folder."""
    name = os.fsencode(work)
    found = []
    for pid in processes():
        with contextlib.suppress(OSError):
            if pid != os.getpid() and name in Path(f"/proc/{pid}/cmdline").read_bytes():
                found.append(pid)
    return found


def zombie_children(parent: int) -> list[str]:
    """`pid name` of every zombie whose parent is `parent`."""
    found = []
    for pid in processes():
        with contextlib.suppress(OSError):
            name, fields = stat_fields(pid)
            if fields[0] == "Z" and int(fields[1]) == parent:
                found.append(f"{pid} {name}")
    return found


def check(number: str, problems: list[str]) -> None:
    """Records and prints one check's result: it passes when there are no problems."""
    results[number] = not problems
    line = f"{'FAIL' if problems else 'PASS'} {number} {NAMES[number]}"
    print(line + (f": {'; '.join(problems)}" if problems else ""), flush=True)


def rights_problems(found: dict[str, Any], owner: bool) -> list[str]:
    """How the client's three outcomes differ from an owner's, or from a refused client's."""
    expected = ("ok", "ok", "ok") if owner else ("permission_denied", "permission_denied", "ok")
    got = (found["auth"], found["owner_call"], found["agent_call"])
    if got == expected:
        return []
    kind = "owner" if got[:2] == ("ok", "ok") else "not as expected"
    return [f"{kind}: auth {got[0]}, workspace_get {got[1]}, list_tabs {got[2]}; expected {', '.join(expected)}"]


def client_result(server: Server, case: str) -> dict[str, Any]:
    """The result file of a case's client."""
    path = server.work / f"{case}.json"
    until(path.exists, f"the client's result ({case})")
    found: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    if "error" in found:
        raise Fail(f"the client failed: {found['error']}")
    return found


def pane_case(server: Server, how: str) -> list[str]:
    """Runs one pane case and returns its problems: first whether it really detached, then the client's rights."""
    case = how
    tab, command = server.start(server.launcher(how, case))
    if how == "closed-tab":
        if not server.wait(tab, command)["done"]:
            return ["the pane's program did not finish, so the tab cannot be closed after it"]
        server.owner.result(1, "close_tab", tab_id=tab)
        (server.work / f"{case}.go").touch()
    found = client_result(server, case)
    pane = json.loads((server.work / f"{case}.pane").read_text(encoding="utf-8"))
    if how == "child":
        if not found["parents"] or found["parents"][0] != pane["pid"]:
            return [f"not a child of the pane's program {pane['pid']}: parents {found['parents']}"]
    else:
        if pane["pid"] in found["parents"]:
            return [f"did not detach: the pane's program {pane['pid']} is still a parent"]
        if how != "nohup" and (found["session"] == pane["session"] or found["group"] == pane["group"]):
            return ["did not detach: still in the pane's session or process group"]
    return rights_problems(found, owner=False)


def other_user_check(server: Server) -> list[str]:
    """O10: a client of another user is shut out, and the server goes on serving."""
    if subprocess.run(["sudo", "-n", "true"], check=False, capture_output=True, timeout=10).returncode != 0:
        return ["the check cannot be made: no passwordless sudo for a client of another user"]
    code = (
        "import json, socket, sys\n"
        "s = socket.socket(socket.AF_UNIX); s.settimeout(5); s.connect(sys.argv[1])\n"
        's.sendall(b\'{"v":3,"id":"1","op":"hello"}\\n\')\n'
        "line = s.makefile('rb').readline()\n"
        "print('ok' if line and json.loads(line).get('ok') else 'refused')\n"
    )
    done = subprocess.run(
        ["sudo", "-n", sys.executable, "-I", "-c", code, server.path],
        check=False,
        capture_output=True,
        text=True,
        timeout=20,
    )
    if "Errno 13" in done.stderr:
        return [f"the check cannot be made: root could not reach the socket: {done.stderr.strip()[-160:]!r}"]
    problems = ["the other user's hello was answered"] if done.stdout.strip() == "ok" else []
    time.sleep(0.5)
    if server.process.poll() is not None:
        return [*problems, f"the server ended (status {server.process.returncode}) after the other user's connection"]
    try:
        until(lambda: Connection(server.path).ask(3, "hello").get("ok"), "hello after the other user", 2)
    except (Fail, OSError, ValueError) as problem:
        problems.append(f"the server no longer answers: {problem!r}")
    return problems


def outside_check(server: Server) -> list[str]:
    """O1: this process is outside every pane."""
    return rights_problems(probe_rights(server.path), owner=True)


def reaping_check(server: Server) -> list[str]:
    """O8: exit statuses stay exact while detached processes come and go, and none is left a zombie."""
    problems = []
    server.start(server.launcher("orphans", "orphans"))
    tab = str(server.owner.result(1, "open_tab", allow_agent=False)["tab_id"])
    wrong = []
    for number in range(PANE_COMMANDS):
        status = server.wait(tab, server.run(tab, ["sh", "-c", "sleep 0.05; exit 7"]))
        if not status["done"] or status["exit_code"] != 7:
            wrong.append(f"command {number + 1}: done {status['done']}, exit_code {status['exit_code']}")
    if wrong:
        problems.append(f"{len(wrong)} of {PANE_COMMANDS} pane commands without exit_code 7: {wrong[:3]}")
    markers = server.work / "orphans"
    try:
        until(lambda: len(list(markers.iterdir())) == ORPHANS, "all detached processes ended", 20)
    except Fail:
        return [*problems, f"only {len(list(markers.iterdir()))} of {ORPHANS} detached processes ended"]
    time.sleep(2.0)
    zombies = zombie_children(server.pid)
    if zombies:
        problems.append(f"{len(zombies)} zombie children of the server after 2 s: {zombies[:3]}")
    return problems


def shutdown_check(server: Server) -> list[str]:
    """O9: a detached process neither keeps the server alive nor dies with it."""
    server.start(server.launcher("sleeper", "sleeper"))
    record = server.work / "sleeper.json"
    until(record.exists, "the sleeper's pid")
    pid = int(json.loads(record.read_text(encoding="utf-8"))["pid"])
    until(lambda: stat_fields(pid)[0] == "sleep", "the sleeper runs")
    started = start_time(pid)
    if started is None:
        return ["the sleeper did not start"]
    server.sleeper = (pid, started)
    tabs = [str(tab["tab_id"]) for tab in server.owner.result(1, "list_tabs")["tabs"]]
    for tab in tabs[:-1]:
        server.owner.result(1, "close_tab", tab_id=tab)
    with contextlib.suppress(Fail, OSError):  # the server may go before its last reply arrives
        server.owner.ask(1, "close_tab", tab_id=tabs[-1])
    problems = []
    # The server, not the started process: that is the server's reaper, which stays while the sleeper lives.
    deadline = time.monotonic() + 5
    while start_time(server.pid) is not None and time.monotonic() < deadline:
        time.sleep(0.05)
    if start_time(server.pid) is not None:
        problems.append("the server still runs 5 s after its last tab closed")
    if start_time(pid) != started:
        problems.append("the detached sleeper died with the server")
    return problems


def run_checks(app: Path, fault: str | None, keep: bool) -> None:
    """All checks against one server, which is closed however they end."""
    work = Path(tempfile.mkdtemp(prefix="oe-", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    server = None
    checks: dict[str, Callable[[Server], list[str]]] = {
        "O1": outside_check,
        "O2": lambda s: pane_case(s, "child"),
        "O3": lambda s: pane_case(s, "setsid"),
        "O4": lambda s: pane_case(s, "double-fork"),
        "O5": lambda s: pane_case(s, "nohup"),
        "O6": lambda s: pane_case(s, "tmux"),
        "O7": lambda s: pane_case(s, "closed-tab"),
        "O8": reaping_check,
        "O10": other_user_check,
        "O9": shutdown_check,  # last: it ends the server
    }
    try:
        server = Server(work, app, fault)
        server.start(["sleep", "600"])  # keeps the server alive while the cases close their tabs
        for number, body in checks.items():
            try:
                check(number, body(server))
            except (Fail, OSError, ValueError, KeyError, subprocess.SubprocessError) as problem:
                check(number, [f"stopped: {problem!r}"])
    except (Fail, OSError, ValueError, KeyError, subprocess.SubprocessError) as problem:
        for number in checks:
            if number not in results:
                check(number, [f"no server: {problem!r}"])
    finally:
        if server:
            server.close()
        if not all(results.get(number) for number in NAMES):
            print_window_errors()
        if keep:
            print(f"note: work folder kept: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


def gate(arguments: list[str]) -> int:
    """Takes the gate lock, pins the binary, runs the checks and prints the verdict."""
    parser = argparse.ArgumentParser(description="Only a client outside every pane gets owner rights.")
    default = os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty")
    parser.add_argument("--app", type=Path, default=Path(default))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--keep", action="store_true")
    options = parser.parse_args(arguments)
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        folder = os.environ.get("BOLTTY_GATE_TMP") or tempfile.gettempdir()
        lock = os.environ.get("BOLTTY_GATE_LOCK") or f"{folder}/boltty-gate.lock"
        environment = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe("flock", ["flock", lock, sys.executable, "-B", SCRIPT, *arguments], environment)
    if not options.app.is_file():
        print(
            f"FAIL no window binary at {options.app} (scripts/build-programs.sh "
            "--faults --release)"
        )
        return 1
    pinned = Path(tempfile.mkdtemp(prefix="oe-pin-", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    try:
        (app,) = pin_binaries([options.app.resolve()], pinned)
        run_checks(app, options.fault, options.keep)
    finally:
        shutil.rmtree(pinned, ignore_errors=True)
    failed = [number for number in NAMES if not results.get(number)]
    print(f"gate-owner-escape: FAIL {' '.join(failed)}" if failed else "gate-owner-escape: PASS")
    return 1 if failed else 0


def main() -> int:
    """The gate itself, or one of the two roles it plays inside its panes."""
    if len(sys.argv) == 7 and sys.argv[1] == "client":
        return client(*sys.argv[2:])
    if len(sys.argv) == 6 and sys.argv[1] == "launch":
        return launch(*sys.argv[2:])
    return gate(sys.argv[1:])


if __name__ == "__main__":
    sys.exit(main())
