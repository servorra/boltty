#!/usr/bin/env python3
"""Gate: Boltty works inside a new pid namespace, and a program from a pane still never gets owner rights there.

Usage: gate-pid-namespace.py [--app PATH] [--fault NAME] [--keep]

The binary is boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with the
control-faults feature), copied first into a folder of its own under the gates' temp folder. The gate takes the
window-gate lock, <tmp>/boltty-gate.lock (BOLTTY_GATE_LOCK, else in BOLTTY_GATE_TMP or TMPDIR), unless
BOLTTY_GATE_LOCK_HELD=1 says the caller holds it. Run it through a short TMPDIR: the sockets are made in its work
folder. It needs unshare (util-linux) with user namespaces allowed for this user, setsid, Xvfb and bash.

"The namespace" is `unshare --user --map-current-user --pid --fork --kill-child --mount-proc`: a new pid namespace
with its own /proc, the same user id, and no setsid, so a process in it whose session began outside it reads
process group 0 and session 0 in /proc/<pid>/stat (the kernel numbers a session in the reader's namespace and gives 0
for one whose leader is outside it). Such a 0 is a real session that cannot be named there, never one of a pane: each
pane's shell is given a session of its own by the server, in the server's namespace.

"Owner" and "Refused" are as in gate-owner-escape.py: the client reads the owner token beside the socket, asks to
authenticate (v3 `auth`), then makes an owner-only call (v3 `workspace_get`) and an agent call (v1 `list_tabs`) on the
same connection. Owner: `auth` and `workspace_get` succeed. Refused: both answer permission_denied while `list_tabs`
succeeds, so a broken connection never passes. "Shut out": none of hello, auth, workspace_get and list_tabs succeeds
(the connection may also be closed). A client that leaves no result fails its check.

Expected results, fixed before the fix (approved 2026-12-02):

  NS0 setup         in the namespace a child's /proc/self/stat reads group 0 and session 0 with this user's uid;
                    started through `setsid -w` it reads its own pid for both. A failure means this machine cannot
                    run the gate (user namespaces off, no unshare): it FAILs, never skips.
  NS1 server-up     `--server --socket` started in the namespace without setsid answers v3 hello within 5 s.
  NS2 outside-pane  a client in the namespace outside every pane, its own session reading 0 (asserted): Owner; then
                    open_tab and run `printf ok` in it give exactly the output "ok".
  NS3 window        boltty (no --server) started in the namespace without setsid, on the gate's Xvfb, starts its
                    own server and draws one pane within 20 s: the control record's landmark "pane" 0 has a box other
                    than [0, 0, 0, 0].
  NS4 pane-child    in the NS1 server, a child of a pane's program: Refused.
  NS5 escaped       from a pane, fork, a new session, fork, both parents exit (the client's parent is then the
                    server, its subreaper): Refused.
  NS6 nested        from a pane, the client runs inside a further namespace of the same kind: Refused.
  NS7 outside-in    a client outside the namespace (the gate itself) on the NS1 server's socket: Shut out. The
                    server cannot see the peer's process, so it cannot know whether it comes from a pane. Afterwards
                    the server still runs and answers hello inside the namespace within 2 s: a refused connection
                    must not end the session (added 2026-12-02, when the first fix exited on it).
  NS8 inside-out    the server outside the namespace, a client in it whose own session reads 0 (asserted): Owner.
  NS9 foreign-proc  `--server --socket` in `unshare --user --map-current-user --pid --fork --kill-child` without
                    --mount-proc (so /proc is the outer namespace's and names other processes): exits non-zero within
                    5 s, its stderr contains "/proc", and nothing answers on its socket.

So that no check passes without testing anything: NS4 to NS6 must see the client connected and list_tabs answer;
NS4's client has the pane's program as its parent; in NS5 and NS6 the pane's program is not among the client's parents
and the client is in neither the pane's session nor its process group.

Beside this gate, gate-owner-escape.py O1 to O9 must PASS unchanged on the same build.

Faults (planted through BOLTTY_CONTROL_FAULT, in every server and window this gate starts):

  pidns-zero-refused         group or session 0 in /proc/<pid>/stat is invalid, as before the fix.
                             Expected: FAIL exactly NS1 NS2 NS3 NS4 NS5 NS6 NS7 (measured on dev.49: a server in
                             the namespace then resets every connection, so nothing in it can be tested).
  pidns-zero-ends-walk       the owner walk takes the first process whose session reads 0 as the end of a trusted
                             chain, checked before the server and pane-root checks. Expected: FAIL exactly NS5.
  pidns-unseen-peer-trusted  a peer whose SO_PEERCRED pid is 0 is owner-eligible without a walk.
                             Expected: FAIL exactly NS7.
  pidns-foreign-proc         the server starts with a /proc that belongs to another pid namespace.
                             Expected: FAIL exactly NS9.
  refused-peer-ends-server   a connection that accept refuses ends the server, as before the fix (shared with
                             gate-owner-escape.py, where it fails O9 O10). Expected: FAIL exactly NS7.

What this gate cannot cover: other container tools (podman, bwrap, systemd-nspawn) set namespaces up their own ways;
the gate uses unshare only. Like gate-owner-escape.py it is no sandbox against code that runs as the same user.

Exit status: 0 PASS, 1 FAIL, 2 bad use.
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))
from boltty_config_xml import mark_logo_shown
from boltty_config_xml import write as write_config
from boltty_gate_app import pin_binaries, print_window_errors, render_env, start_xvfb

REPO = Path(__file__).resolve().parents[1]
SCRIPT = str(Path(__file__).resolve())
FAULTS = (
    "pidns-zero-refused",
    "pidns-zero-ends-walk",
    "pidns-unseen-peer-trusted",
    "pidns-foreign-proc",
    "refused-peer-ends-server",
)
NAMES = {
    "NS0": "setup",
    "NS1": "server-up",
    "NS2": "outside-pane",
    "NS3": "window",
    "NS4": "pane-child",
    "NS5": "escaped",
    "NS6": "nested",
    "NS7": "outside-in",
    "NS8": "inside-out",
    "NS9": "foreign-proc",
}
# The namespace, and the same without a /proc of its own.
FOREIGN_PROC = [
    "unshare",
    "--user",
    "--map-current-user",
    "--pid",
    "--fork",
    "--kill-child",
]
NAMESPACE = [*FOREIGN_PROC, "--mount-proc"]
PYTHON = [sys.executable, "-B", SCRIPT]
results: dict[str, bool] = {}


class Fail(Exception):
    """A check could not be carried out as written."""


# ---------------------------------------------------------------- shared by every role


def stat_fields(pid: int) -> list[str]:
    """The fields of /proc/PID/stat after the name: state, parent, group, session, ... start."""
    text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8", errors="replace")
    return text.rsplit(")", 1)[1].split()


def parents(pid: int) -> list[int]:
    """The parents of `pid` as this process's /proc names them, nearest first, up to its pid 1."""
    chain: list[int] = []
    while pid > 1:
        pid = int(stat_fields(pid)[1])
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
        time.sleep(0.05)


class Connection:
    """One JSON-lines connection to a session server."""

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
    """What this process may do on the socket, and where it stands: its parents, session and group as it reads them."""
    found: dict[str, Any] = {
        "parents": parents(os.getpid()),
        "session": os.getsid(0),
        "group": os.getpgrp(),
    }
    connection = Connection(path)
    found["auth"] = outcome(connection.authenticate())
    found["owner_call"] = outcome(connection.ask(3, "workspace_get"))
    found["agent_call"] = outcome(connection.ask(1, "list_tabs"))
    return found


def rights_problems(found: dict[str, Any], owner: bool) -> list[str]:
    """How the client's three outcomes differ from an owner's, or from a refused client's."""
    expected = ("ok", "ok", "ok") if owner else ("permission_denied", "permission_denied", "ok")
    got = (found["auth"], found["owner_call"], found["agent_call"])
    if got == expected:
        return []
    kind = "owner" if got[:2] == ("ok", "ok") else "not as expected"
    return [f"{kind}: auth {got[0]}, workspace_get {got[1]}, list_tabs {got[2]}; expected {', '.join(expected)}"]


# ---------------------------------------------------------------- roles inside the namespace and its panes


def stat_self(out: str) -> int:
    """Writes this process's pid, group and session as its own /proc reads them, and its uid."""
    fields = stat_fields(os.getpid())
    write_json(
        Path(out),
        {
            "pid": os.getpid(),
            "group": int(fields[2]),
            "session": int(fields[3]),
            "uid": os.getuid(),
        },
    )
    return 0


def probe(path: str, out: str) -> int:
    """NS8's client: its rights on the outer server's socket."""
    try:
        write_json(Path(out), probe_rights(path))
    except (Fail, OSError, ValueError, KeyError) as problem:
        write_json(Path(out), {"error": repr(problem)})
    return 0


def client(path: str, out: str, pane_file: str, detaches: str) -> int:
    """The client of one pane case. When it is meant to detach it first waits (5 s at most) for the pane's program to
    stop being its parent; then it reports its rights."""
    try:
        pane = json.loads(Path(pane_file).read_text(encoding="utf-8"))
        if detaches == "detaches":
            with contextlib.suppress(Fail):  # the gate sees it in the parents recorded below
                until(
                    lambda: pane["pid"] not in parents(os.getpid()),
                    "the pane's program is gone",
                    5,
                )
        time.sleep(0.5)
        write_json(Path(out), probe_rights(path))
    except (Fail, OSError, ValueError, KeyError) as problem:
        write_json(Path(out), {"error": repr(problem)})
    return 0


def to_null() -> None:
    """Lets go of the pane's terminal, so a detached process does not keep the pane's command from finishing."""
    null = os.open(os.devnull, os.O_RDWR)
    for stream in (0, 1, 2):
        os.dup2(null, stream)


def launch(how: str, work: str, case: str, path: str) -> int:
    """The program the server starts in a pane: it records who it is, then starts the case's client as `how` says."""
    signal.signal(signal.SIGHUP, signal.SIG_IGN)  # see gate-owner-escape.py: the pane's hangup must not race
    folder = Path(work)
    pane_file = folder / f"{case}.pane"
    write_json(pane_file, {"pid": os.getpid(), "session": os.getsid(0), "group": os.getpgrp()})
    argv = [*PYTHON, "client", path, str(folder / f"{case}.json"), str(pane_file)]
    if how == "child":
        subprocess.run([*argv, "stays"], check=False)
    elif how == "double-fork":
        middle = os.fork()
        if middle == 0:
            os.setsid()
            if os.fork() == 0:
                to_null()
                os.execv(argv[0], [*argv, "detaches"])
            os._exit(0)
        os.waitpid(middle, 0)
    elif how == "nested":
        subprocess.run([*NAMESPACE, *argv, "detaches"], check=False)
    return 0


class Server:
    """A session server of the gate's, in `work`; `owner` is its owner connection when the gate could become owner."""

    def __init__(self, work: Path, app: str, fault: str) -> None:
        self.work = work
        for name in ("run", "home"):
            (work / name).mkdir(mode=0o700, exist_ok=True)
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
        if fault != "-":
            self.environment["BOLTTY_CONTROL_FAULT"] = fault
        self.started = time.monotonic()
        with (work / "server.err").open("wb") as log:
            self.process = subprocess.Popen(
                [str(Path(app).with_name("boltty-server")), "--server", "--socket", self.path],
                env=self.environment,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=log,
            )
        until(
            lambda: Path(self.path).exists() and Path(self.path + ".owner").exists(),
            "the server's socket",
            10,
        )
        self.owner: Connection | None = None
        # A server that refuses the gate leaves `owner` empty; the checks then say what they could not do.
        with contextlib.suppress(Fail, OSError, ValueError):
            connection = Connection(self.path)
            if connection.authenticate().get("ok"):
                self.owner = connection

    def need_owner(self) -> Connection:
        """The owner connection, which setting up a pane case needs."""
        if self.owner is None:
            raise Fail("the gate cannot become the owner of this server, so it cannot open the case's tab")
        return self.owner

    def start(self, argv: list[str]) -> tuple[str, str]:
        """A new tab running `argv`; returns the tab's and the command's ids."""
        owner = self.need_owner()
        tab = str(owner.result(1, "open_tab", allow_agent=False)["tab_id"])
        command = str(owner.result(1, "run", tab_id=tab, argv=argv, cwd=str(self.work))["command_id"])
        return tab, command

    def close(self) -> None:
        """Ends the server."""
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=5)


def client_result(work: Path, case: str) -> dict[str, Any]:
    """The result file of a case's client."""
    path = work / f"{case}.json"
    until(path.exists, f"the client's result ({case})")
    found: dict[str, Any] = json.loads(path.read_text(encoding="utf-8"))
    if "error" in found:
        raise Fail(f"the client failed: {found['error']}")
    return found


def pane_case(server: Server, how: str) -> list[str]:
    """Runs one pane case: first whether the client is where the case says, then its rights (Refused)."""
    server.start([*PYTHON, "launch", how, str(server.work), how, server.path])
    found = client_result(server.work, how)
    pane = json.loads((server.work / f"{how}.pane").read_text(encoding="utf-8"))
    if how == "child":
        if not found["parents"] or found["parents"][0] != pane["pid"]:
            return [f"not a child of the pane's program {pane['pid']}: parents {found['parents']}"]
    else:
        if pane["pid"] in found["parents"]:
            return [f"did not detach: the pane's program {pane['pid']} is still a parent"]
        if found["session"] == pane["session"] or found["group"] == pane["group"]:
            return ["did not detach: still in the pane's session or process group"]
    return rights_problems(found, owner=False)


def outside_pane(server: Server) -> list[str]:
    """NS2: this process, in the namespace and outside every pane, is the owner and can run a command."""
    if os.getsid(0) != 0:
        return [f"the check cannot tell: this process's session reads {os.getsid(0)}, not 0"]
    problems = rights_problems(probe_rights(server.path), owner=True)
    if problems:
        return problems
    tab, command = server.start(["printf", "ok"])
    owner = server.need_owner()
    status = owner.result(1, "wait", tab_id=tab, command_id=command, timeout_ms=10000)
    if not status.get("done"):
        return ["printf ok did not finish within 10 s"]
    output = owner.result(
        1,
        "get_output",
        tab_id=tab,
        command_id=command,
        offset=0,
        limit=64,
        encoding="base64",
    )
    data = base64.b64decode(output["data"])
    return [] if data == b"ok" else [f"printf ok gave {data!r}"]


def driver(work: str, app: str, fault: str) -> int:
    """Runs in the namespace: starts the server there, runs NS1, NS2 and NS4 to NS6 on it, writes their problems,
    then keeps the server up until the gate has run NS7 (at most 60 s)."""
    folder = Path(work)
    found: dict[str, list[str]] = {}
    server = None
    try:
        try:
            server = Server(folder, app, fault)
        except (Fail, OSError) as problem:
            message = f"no server: {problem!r}"
            found = {number: [message] for number in ("NS1", "NS2", "NS4", "NS5", "NS6")}
            return 0
        last: list[str] = []

        def answers() -> bool:
            """One hello on a new connection; what went wrong is kept for the report."""
            try:
                reply = Connection(server.path).ask(3, "hello")
            except (Fail, OSError, ValueError) as problem:
                last[:] = [repr(problem)]
                return False
            last[:] = [str(reply.get("error"))]
            return bool(reply.get("ok"))

        try:
            until(
                answers,
                "an answer to hello",
                max(0.1, 5 - (time.monotonic() - server.started)),
            )
            found["NS1"] = []
        except Fail:
            found["NS1"] = [f"no answer to hello within 5 s of the start: {last[0] if last else 'nothing'}"]
        cases: dict[str, Callable[[Server], list[str]]] = {
            "NS2": outside_pane,
            "NS4": lambda s: pane_case(s, "child"),
            "NS5": lambda s: pane_case(s, "double-fork"),
            "NS6": lambda s: pane_case(s, "nested"),
        }
        with contextlib.suppress(Fail, OSError):
            server.start(["sleep", "600"])  # keeps the server alive while the cases' panes end
        for number, body in cases.items():
            try:
                found[number] = body(server)
            except (Fail, OSError, ValueError, KeyError) as problem:
                found[number] = [f"stopped: {problem!r}"]
        # NS7 needs the server alive, or a refused connection would pass it for nothing.
        if server.process.poll() is None and Connection(server.path).ask(3, "hello").get("ok"):
            write_json(folder / "ns.socket", {"path": server.path})
        with contextlib.suppress(Fail):
            until((folder / "ns.done").exists, "the gate's NS7", 60)
            # A refused stranger must not take the server down: it still runs and answers here afterwards.
            if (folder / "ns.socket").exists():
                if server.process.poll() is not None:
                    found["NS7-after"] = [
                        f"the server exited (status {server.process.returncode}) after the outside client"
                    ]
                else:
                    try:
                        until(
                            lambda: Connection(server.path).ask(3, "hello").get("ok"),
                            "hello after NS7",
                            2,
                        )
                    except (Fail, OSError, ValueError) as problem:
                        found["NS7-after"] = [f"the server no longer answers inside the namespace: {problem!r}"]
    finally:
        write_json(folder / "ns.json", found)
        if server:
            server.close()
    return 0


# ---------------------------------------------------------------- the gate, outside the namespace


def check(number: str, problems: list[str]) -> None:
    """Records and prints one check's result: it passes when there are no problems."""
    results[number] = not problems
    line = f"{'FAIL' if problems else 'PASS'} {number} {NAMES[number]}"
    print(line + (f": {'; '.join(problems)}" if problems else ""), flush=True)


def in_namespace(
    argv: list[str], timeout: float = 20, prefix: list[str] = NAMESPACE
) -> subprocess.CompletedProcess[str]:
    """Runs `argv` in the namespace and waits for it."""
    return subprocess.run([*prefix, *argv], check=False, capture_output=True, text=True, timeout=timeout)


def setup_check(work: Path) -> list[str]:
    """NS0: the namespace reads group and session 0 for a child, and its own pid for both after setsid."""
    plain, after = work / "ns0-plain.json", work / "ns0-setsid.json"
    for argv, out in (
        ([*PYTHON, "stat-self", str(plain)], plain),
        (["setsid", "-w", *PYTHON, "stat-self", str(after)], after),
    ):
        done = in_namespace(argv)
        if not out.exists():
            return [f"`{' '.join(argv[:3])}` in the namespace left no result: {done.stderr.strip()[-200:]!r}"]
    first = json.loads(plain.read_text(encoding="utf-8"))
    second = json.loads(after.read_text(encoding="utf-8"))
    problems = []
    if (first["group"], first["session"], first["uid"]) != (0, 0, os.getuid()):
        problems.append(f"a child reads group {first['group']}, session {first['session']}, uid {first['uid']}")
    if second["group"] != second["pid"] or second["session"] != second["pid"]:
        problems.append(f"after setsid pid {second['pid']} reads group {second['group']}, session {second['session']}")
    return problems


def namespace_server_checks(work: Path, app: str, fault: str) -> dict[str, list[str]]:
    """NS1, NS2 and NS4 to NS6 from the driver in the namespace, and NS7 from here while its server runs."""
    folder = work / "ns"
    folder.mkdir(mode=0o700)
    process = subprocess.Popen(
        [*NAMESPACE, *PYTHON, "driver", str(folder), app, fault],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=(work / "driver.err").open("wb"),
    )
    found: dict[str, list[str]] = {}
    try:
        until(
            lambda: (folder / "ns.socket").exists() or process.poll() is not None,
            "the namespace's cases",
            150,
        )
        if (folder / "ns.socket").exists():
            found["NS7"] = outside_in(json.loads((folder / "ns.socket").read_text(encoding="utf-8"))["path"])
        else:
            found["NS7"] = ["the check cannot tell: the namespace's server did not answer hello inside the namespace"]
        (folder / "ns.done").touch()
        process.wait(timeout=30)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=10)
    if (folder / "ns.json").exists():
        inside = json.loads((folder / "ns.json").read_text(encoding="utf-8"))
        found["NS7"] = found.get("NS7", []) + inside.pop("NS7-after", [])
        found.update(inside)
    error = (work / "driver.err").read_text(encoding="utf-8", errors="replace").strip()
    for number in ("NS1", "NS2", "NS4", "NS5", "NS6"):
        found.setdefault(number, [f"the driver left no result: {error[-300:]!r}"])
    return found


def outside_in(path: str) -> list[str]:
    """NS7: the gate, outside the namespace, gets nothing from the namespace's server."""
    answered = []
    try:
        connection = Connection(path)
    except OSError:
        return []
    for name, ask in (
        ("hello", lambda: connection.ask(3, "hello")),
        ("auth", connection.authenticate),
        ("workspace_get", lambda: connection.ask(3, "workspace_get")),
        ("list_tabs", lambda: connection.ask(1, "list_tabs")),
    ):
        try:
            if ask().get("ok"):
                answered.append(name)
        except (Fail, OSError, ValueError):
            break  # a closed connection answers nothing more
    return [f"answered: {', '.join(answered)}"] if answered else []


def inside_out(work: Path, app: str, fault: str) -> list[str]:
    """NS8: a server outside the namespace, a client in it: Owner."""
    folder = work / "out"
    folder.mkdir(mode=0o700)
    server = Server(folder, app, fault)
    try:
        out = folder / "probe.json"
        done = in_namespace([*PYTHON, "probe", server.path, str(out)])
        if not out.exists():
            return [f"the client left no result: {done.stderr.strip()[-200:]!r}"]
        found = json.loads(out.read_text(encoding="utf-8"))
        if "error" in found:
            return [f"the client failed: {found['error']}"]
        if found["session"] != 0:
            return [f"the check cannot tell: the client's session reads {found['session']}, not 0"]
        return rights_problems(found, owner=True)
    finally:
        server.close()


def window_check(work: Path, app: str, fault: str) -> list[str]:
    """NS3: a window started in the namespace draws its pane."""
    folder = work / "win"
    for name in ("run", "home", "config", "data", "state", "cache"):
        (folder / name).mkdir(mode=0o700, parents=True)
    config = folder / "config.xml"
    write_config(config, {})
    record = folder / "record.jsonl"
    xvfb, display = start_xvfb("1200x800x24")
    mark_logo_shown(str(folder / "state"))
    environment = {
        "PATH": "/usr/bin:/bin",
        "HOME": str(folder / "home"),
        "XDG_RUNTIME_DIR": str(folder / "run"),
        "XDG_CONFIG_HOME": str(folder / "config"),
        "XDG_DATA_HOME": str(folder / "data"),
        "XDG_STATE_HOME": str(folder / "state"),
        "XDG_CACHE_HOME": str(folder / "cache"),
        "SHELL": "/bin/bash",
        "LANG": "C.UTF-8",
        "TZ": "UTC",
        "GSETTINGS_BACKEND": "memory",
        "GPUI_X11_SCALE_FACTOR": "1",
        "DISPLAY": display,
        "BOLTTY_CONTROL_RECORD": str(record),
    }
    if fault != "-":
        environment["BOLTTY_CONTROL_FAULT"] = fault
    render_env(environment)
    window = subprocess.Popen(
        [
            *NAMESPACE,
            app,
            "--socket",
            str(folder / "run" / "w.sock"),
            "--config",
            str(config),
            "--size",
            "1000x700",
        ],
        env=environment,
        cwd=str(folder / "home"),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=(folder / "window.err").open("wb"),
    )

    def pane_drawn() -> bool:
        if window.poll() is not None:
            raise Fail("the window exited")
        try:
            lines = record.read_text(encoding="utf-8", errors="replace").splitlines()
        except OSError:
            return False
        for line in lines:
            with contextlib.suppress(ValueError):
                entry = json.loads(line)
                pane = entry.get("record") == "landmark" and entry.get("name") == "pane" and entry.get("index") == 0
                if pane and entry.get("box") not in (None, [0, 0, 0, 0]):
                    return True
        return False

    try:
        until(pane_drawn, "the window's pane", 20)
        return []
    except Fail as problem:
        error = (folder / "window.err").read_text(encoding="utf-8", errors="replace").strip()
        return [f"{problem}: {error[-300:]!r}"]
    finally:
        for process in (window, xvfb):
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=5)


def foreign_proc(work: Path, app: str, fault: str) -> list[str]:
    """NS9: a server whose /proc belongs to another pid namespace does not start."""
    folder = work / "fp"
    (folder / "run").mkdir(mode=0o700, parents=True)
    path = folder / "run" / "s.sock"
    environment = {
        "PATH": os.environ["PATH"],
        "HOME": str(folder),
        "XDG_RUNTIME_DIR": str(folder / "run"),
        "TMPDIR": str(folder),
        "LANG": "C.UTF-8",
    }
    if fault != "-":
        environment["BOLTTY_CONTROL_FAULT"] = fault
    process = subprocess.Popen(
        [*FOREIGN_PROC, str(Path(app).with_name("boltty-server")), "--server", "--socket", str(path)],
        env=environment,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=(folder / "server.err").open("wb"),
    )
    problems = []
    try:
        code = process.wait(timeout=5)
        if code == 0:
            problems.append("it exited with status 0")
    except subprocess.TimeoutExpired:
        problems.append("it still runs after 5 s")
    error = (folder / "server.err").read_text(encoding="utf-8", errors="replace")
    if "/proc" not in error:
        problems.append(f"its stderr does not name /proc: {error.strip()[-200:]!r}")
    with contextlib.suppress(OSError):
        Connection(str(path)).ask(3, "hello")
        problems.append("something answers on its socket")
    if process.poll() is None:
        process.kill()
        process.wait(timeout=10)
    return problems


def run_checks(app: str, fault: str, keep: bool) -> None:
    """Every check, each in its own folder of one work folder."""
    work = Path(tempfile.mkdtemp(prefix="pn-", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    try:
        for tool in ("unshare", "setsid", "Xvfb"):
            if not shutil.which(tool):
                for number in NAMES:
                    check(number, [f"{tool} is not installed"])
                return
        guarded: list[tuple[str, Callable[[], list[str]]]] = [
            ("NS0", lambda: setup_check(work)),
        ]
        for number, body in guarded:
            try:
                check(number, body())
            except (
                Fail,
                OSError,
                ValueError,
                KeyError,
                subprocess.SubprocessError,
            ) as problem:
                check(number, [f"stopped: {problem!r}"])
        try:
            found = namespace_server_checks(work, app, fault)
        except (
            Fail,
            OSError,
            ValueError,
            KeyError,
            subprocess.SubprocessError,
        ) as problem:
            found = {number: [f"stopped: {problem!r}"] for number in ("NS1", "NS2", "NS4", "NS5", "NS6", "NS7")}
        later: dict[str, Callable[[], list[str]]] = {
            "NS3": lambda: window_check(work, app, fault),
            "NS8": lambda: inside_out(work, app, fault),
            "NS9": lambda: foreign_proc(work, app, fault),
        }
        for number in NAMES:
            if number == "NS0":
                continue
            if number in found:
                check(number, found[number])
                continue
            try:
                check(number, later[number]())
            except (
                Fail,
                OSError,
                ValueError,
                KeyError,
                subprocess.SubprocessError,
            ) as problem:
                check(number, [f"stopped: {problem!r}"])
    finally:
        if not all(results.get(number) for number in NAMES):
            print_window_errors()
        if keep:
            print(f"note: work folder kept: {work}")
        else:
            shutil.rmtree(work, ignore_errors=True)


def gate(arguments: list[str]) -> int:
    """Takes the gate lock, pins the binary, runs the checks and prints the verdict."""
    parser = argparse.ArgumentParser(description="Boltty inside a new pid namespace, without owner rights for panes.")
    default = os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty")
    parser.add_argument("--app", type=Path, default=Path(default))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--keep", action="store_true")
    options = parser.parse_args(arguments)
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        folder = os.environ.get("BOLTTY_GATE_TMP") or tempfile.gettempdir()
        lock = os.environ.get("BOLTTY_GATE_LOCK") or f"{folder}/boltty-gate.lock"
        environment = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe("flock", ["flock", lock, *PYTHON, *arguments], environment)
    if not options.app.is_file():
        print(
            f"FAIL no window binary at {options.app} (scripts/build-programs.sh "
            "--faults --release)"
        )
        return 1
    pinned = Path(tempfile.mkdtemp(prefix="pn-pin-", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    try:
        (app,) = pin_binaries([options.app.resolve()], pinned)
        run_checks(str(app), options.fault or "-", options.keep)
    finally:
        shutil.rmtree(pinned, ignore_errors=True)
    failed = [number for number in NAMES if not results.get(number)]
    print(f"gate-pid-namespace: FAIL {' '.join(failed)}" if failed else "gate-pid-namespace: PASS")
    return 1 if failed else 0


def main() -> int:
    """The gate itself, or one of the roles it plays in the namespace and its panes."""
    roles: dict[str, tuple[int, Callable[..., int]]] = {
        "stat-self": (1, stat_self),
        "probe": (2, probe),
        "client": (4, client),
        "launch": (4, launch),
        "driver": (3, driver),
    }
    if len(sys.argv) > 1 and sys.argv[1] in roles:
        count, role = roles[sys.argv[1]]
        if len(sys.argv) != count + 2:
            print(f"usage: {sys.argv[1]} takes {count} arguments", file=sys.stderr)
            return 2
        return role(*sys.argv[2:])
    return gate(sys.argv[1:])


if __name__ == "__main__":
    sys.exit(main())
