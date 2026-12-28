#!/usr/bin/env python3
"""Gate: only a program in a live pane drives another instance, asked anew for every request (L1 to L9).

Usage:
  gate_driver_pane.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only L1,L3] [--fault NAME] [--manual-ok] [--keep]

A program in a live pane of an instance listed under driven_from may use the session commands. It is in a pane while it
has the pane's terminal and belongs to the session of the program the pane was started with. A connection belongs to
the process that opened it, and for every request that process must still be there and in its pane.

"Refused" below: the command exits 1 with a `boltty-cli: ` line, a request is answered `permission_denied` or the
connection closed, and the instance asked has the same sessions as before. Every check runs inside a private sandbox
(HOME, XDG folders, runtime folder) with instances `main`, `agents` (driven from main) and `shells` (from none), and
never touches the user's own server.

Checks, expected results fixed before the build:
  L1  in-the-pane        a program on the pane's terminal, and one in the background whose starter ended: `run` works;
                         an open connection works, still works after another program of the pane ended, and after
                         `update-server` of main.
  L2  left-the-pane      a program that main's server holds after its parent ended, in a session of its own, without a
                         terminal and with a terminal of its own: refused; also once main's server ended.
  L3  opener-ended       the process that opened a connection ended; its child, in a session of its own, is refused on
                         it.
  L4  pane-closed        the pane closes and the program that opened a connection lives on: refused on it at the next
                         request, and on a new one.
  L5  pid-again          as L3, with the opener's pid in use by a new program of the pane (in a pid namespace of its
                         own; MANUAL where there is none).
  L6  owner-unaffected   a program outside every pane: session commands, `server status`, an attached terminal and an
                         open owner connection work, also after a pane of main closed; a program in a pane is refused
                         `server stop`.
  L7  cost               a driver's request costs the server at most 250 microseconds of CPU time more than the same
                         request of the owner: 3 rounds of 3,000 `session_list` each, taken in turn on the same
                         server, user and system time from /proc/PID/stat, the smallest difference of the rounds.
  L8  number-copied      a program main's server holds, on a terminal of a devpts it mounted itself that has the number
                         of a live pane's terminal: refused (MANUAL where a user may not mount one).
  L9  older-pane-server  (--old-bin DIR, a release up to 2.6.5; MANUAL without it) L2 and L8 with main's server of that
                         release: it does not know the question whether a program is in one of its panes
                         (gate_driver_asks.py), so what agents sees by itself must be enough to refuse.

Planted faults (BOLTTY_CONTROL_FAULT), each failing at least the checks named:
  driver-takes-adopted     L9 (a program the server holds counts as in a pane when it has a terminal; in L2 and L8 the
                           pane's own server says no as well)
  driver-decided-once      L3, L4, L5 (decided when the program connects)
  driver-pid-only          L5 (start times are not compared)
  driver-needs-starter     L1 (a program whose starter ended is refused, also on the pane's terminal)
  driver-check-scans       L7 (every process of the machine is looked at for each request)

A program that left the pane's session but kept its terminal open, and takes it over once the program the pane was
started with has ended, is gate_driver_asks.py's.

Prints "PASS Ln name", "FAIL Ln name: why" or "MANUAL Ln name: why" per check, then "gate-driver-pane: PASS" (exit 0)
or "gate-driver-pane: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_sessions_p2b import Attached
from instance_kit import Bins, Fail, Manual, RpcConn, Sandbox, process_alive, server_pid_of, until

AGENTS = ("--instance", "agents")
ROUNDS = 3
REQUESTS = 3000
MOST_MICROSECONDS = 250
# A chain of processes: `program.py FOLDER LEVELS INDEX`. LEVELS is a JSON list with one word per process, its letters:
# s a session of its own, p a terminal of its own, g a process group of its own, n standard streams on /dev/null,
# i ignores HUP and TERM. The last process does what the files N.ask in FOLDER say and answers in N.answer; the others
# wait, and end when end-INDEX exists.
PROGRAM = r"""
import ctypes, fcntl, json, os, pty, signal, socket, struct, subprocess, sys, termios, time
folder, levels, index = sys.argv[1], json.loads(sys.argv[2]), int(sys.argv[3])
traits = levels[index]
if "i" in traits:
    signal.signal(signal.SIGHUP, signal.SIG_IGN)
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
if "g" in traits:
    os.setpgid(0, 0)
if "s" in traits:
    os.setsid()
if "p" in traits:
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSCTTY, 0)
if "n" in traits:
    null = os.open(os.devnull, os.O_RDWR)
    for stream in range(3):
        os.dup2(null, stream)

def write(name, value):
    with open(f"{folder}/{name}.part", "w") as out:
        json.dump(value, out)
    os.rename(f"{folder}/{name}.part", f"{folder}/{name}")

if index + 1 < len(levels):
    words = [sys.executable, sys.argv[0], folder, sys.argv[2], str(index + 1)]
    write(f"pid-{index}", os.getpid())
    child = subprocess.Popen(words)
    while not os.path.exists(f"{folder}/end-{index}"):
        child.poll()
        time.sleep(0.01)
    os._exit(0)

links = {}

def ask(name, request):
    link, reader = links[name]
    try:
        link.sendall((json.dumps(request) + "\n").encode())
        line = reader.readline()
    except OSError:
        line = b""
    return json.loads(line) if line else {"closed": True}

def spawn_at(pid):
    # A program in this place whose pid is `pid`.
    for _ in range(200):
        with open("/proc/sys/kernel/ns_last_pid", "w") as last:
            last.write(str(pid - 1))
        made = subprocess.Popen(["sleep", "60"])
        if made.pid == pid:
            return True
        made.kill()
        made.wait()
    return False

def copy_number(wanted):
    # A controlling terminal of a devpts of this program's own, with the number `wanted`; what failed, or None.
    user, group, libc = os.getuid(), os.getgid(), ctypes.CDLL(None, use_errno=True)
    try:
        os.unshare(os.CLONE_NEWUSER | os.CLONE_NEWNS)
        for name, text in (("setgroups", "deny"), ("uid_map", f"{user} {user} 1"), ("gid_map", f"{group} {group} 1")):
            with open(f"/proc/self/{name}", "w") as out:
                out.write(text)
    except OSError as error:
        return str(error)
    # The two numbers below are TIOCGPTN (the terminal's number) and TIOCSPTLCK (its lock).
    place = f"{folder}/devpts"
    os.mkdir(place)
    if libc.mount(b"devpts", place.encode(), b"devpts", 0, b"newinstance,ptmxmode=0666,mode=0600") != 0:
        return "mount: " + os.strerror(ctypes.get_errno())
    while True:
        master = os.open(f"{place}/ptmx", os.O_RDWR | os.O_NOCTTY)
        got = struct.unpack("i", fcntl.ioctl(master, 0x80045430, bytes(4)))[0]
        if got >= wanted:
            break
    fcntl.ioctl(master, 0x40045431, struct.pack("i", 0))
    fcntl.ioctl(os.open(f"{place}/{got}", os.O_RDWR | os.O_NOCTTY), termios.TIOCSCTTY, 0)

write(f"pid-{index}", os.getpid())
number = 0
while True:
    try:
        with open(f"{folder}/{number}.ask") as asked:
            task = json.load(asked)
    except FileNotFoundError:
        time.sleep(0.01)
        continue
    does, answer = task["do"], None
    if does == "cli":
        got = subprocess.run(task["words"], capture_output=True, text=True, stdin=subprocess.DEVNULL)
        answer = [got.returncode, got.stdout, got.stderr]
    elif does == "open":
        link = socket.socket(socket.AF_UNIX)
        link.settimeout(10)
        try:
            link.connect(task["to"])
        except OSError as error:
            answer = str(error)
        links[task["as"]] = (link, link.makefile("rb"))
    elif does == "ask":
        answer = ask(task["as"], task["request"])
    elif does == "burst":
        # The ids on one connection are rising decimal numbers, from the request's own on.
        first, end = int(task["request"]["id"]), time.monotonic() + 10
        answer = [0, 0]  # requests made and answered well; a slow server gets fewer in the 10 s
        while answer[0] < task["times"] and time.monotonic() < end:
            reply = ask(task["as"], {**task["request"], "id": str(first + answer[0])})
            answer = [answer[0] + 1, answer[1] + (reply.get("ok") is True)]
    elif does == "new_session":
        os.setsid()
    elif does == "take_terminal":
        try:
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)
        except OSError as error:
            answer = str(error)
    elif does == "copy_number":
        answer = copy_number(task["number"])
    elif does == "spawn_at":
        answer = spawn_at(task["pid"])
    elif does == "fork":
        # The child keeps the connections, in a session of its own, and takes its tasks from the folder `to`.
        if os.fork() == 0:
            os.setsid()
            folder, number = task["to"], 0
            write(f"pid-{index}", os.getpid())
            continue
    elif does == "end":
        os._exit(0)
    write(f"{number}.answer", answer)
    number += 1
"""


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


def stat_of(pid: int) -> dict[str, int]:
    """A process's parent, session and controlling terminal (0 for none), and its user."""
    fields = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8").rsplit(")", 1)[1].split()
    user = os.stat(f"/proc/{pid}").st_uid
    return {"parent": int(fields[1]), "session": int(fields[3]), "terminal": int(fields[4]), "user": user}


class Actor:
    """The last process of a chain, which does what it is asked."""

    def __init__(self, folder: Path, last: int) -> None:
        self.folder = kit.private_dir(folder)
        self.last = last
        self.number = 0
        self.requests = 0

    def pid(self, index: int | None = None) -> int:
        path = self.folder / f"pid-{self.last if index is None else index}"
        until(path.exists, f"process {path.name} of {self.folder.name} did not start", 10)
        return int(path.read_text(encoding="utf-8"))

    def tell(self, does: str, **task: Any) -> Path:
        """Gives the task and returns the file its answer comes in."""
        name = self.folder / f"{self.number}.ask"
        part = name.with_suffix(".part-ask")
        part.write_text(json.dumps({"do": does, **task}), encoding="utf-8")
        part.rename(name)
        self.number += 1
        return name.with_suffix(".answer")

    def answer(self, path: Path) -> Any:
        until(path.exists, f"{self.folder.name}: no answer to task {path.stem}", 25)
        return json.loads(path.read_text(encoding="utf-8"))

    def do(self, does: str, **task: Any) -> Any:
        return self.answer(self.tell(does, **task))

    def request(self, op: str, version: int = 3, **arguments: Any) -> dict[str, Any]:
        self.requests += 1
        return {"v": version, "id": str(self.requests), "op": op, **arguments}

    def ask(self, link: str, op: str, version: int = 3, **arguments: Any) -> dict[str, Any]:
        return self.do("ask", **{"as": link, "request": self.request(op, version, **arguments)})

    def fork(self) -> Actor:
        other = Actor(self.folder.with_name(f"{self.folder.name}-child"), self.last)
        other.requests = self.requests + 100
        self.do("fork", to=str(other.folder))
        other.pid()
        return other

    def end(self, index: int | None = None) -> None:
        """Ends process `index` of the chain, or the last one, and waits until it is gone."""
        pid = self.pid(index)
        if index is None:
            self.tell("end")
        else:
            (self.folder / f"end-{index}").touch()
        until(lambda: not process_alive(pid), f"process {pid} did not end", 5)


class Rig:
    """Private instances `main`, `agents` (driven from main) and `shells`, and programs in main's panes."""

    # More instances, as `write_config` takes them.
    MORE: tuple[dict[str, Any], ...] = ()

    def __init__(self, sb: Sandbox, agents_env: dict[str, str | None] | None = None) -> None:
        self.sb = sb
        self.configure(["main"])
        sb.start_server(instance=None)
        sb.start_server(instance="agents", env_extra=agents_env)
        sb.start_server(instance="shells")
        self.owner_makes("agents", "keeper")
        self.owner_makes("shells", "keeper")
        self.program = sb.work / "program.py"
        self.program.write_text(PROGRAM, encoding="utf-8")
        self.agents = str(sb.socket_path("agents"))
        self.pids = {name: server_pid_of(sb.socket_path(name)) for name in ("main", "agents", "shells")}

    def configure(self, drivers: list[str]) -> None:
        light = {"profile": "light", "log": "off"}
        self.sb.write_config(
            {"restore_layout": False},
            instances=[
                {"name": "agents", **light, "driven_from": drivers},
                {"name": "shells", **light, "driven_from": []},
                *self.MORE,
            ],
        )

    def owner(self, instance: str, *args: str) -> str:
        got = self.sb.cli("--instance", instance, *args)
        same(f"the owner's {args[0]} on {instance}", (got.returncode, got.stderr), (0, ""))
        return got.stdout

    def owner_makes(self, instance: str, name: str, *words: str) -> None:
        self.owner(instance, "new", "-d", "-s", name, "--", *(words or ("sleep", "600")))

    def sessions(self, instance: str) -> list[str]:
        return sorted(self.owner(instance, "ls").split())

    def chain_words(self, name: str, levels: tuple[str, ...]) -> list[str]:
        return [sys.executable, str(self.program), str(self.sb.work / name), json.dumps(levels), "0"]

    def chain(self, name: str, levels: tuple[str, ...], instance: str = "main") -> Actor:
        """The chain `levels` in a new session `name`; returns once its last process runs."""
        actor = Actor(self.sb.work / name, len(levels) - 1)
        self.owner_makes(instance, name, *self.chain_words(name, levels))
        actor.pid()
        return actor

    def cli(self, actor: Actor, *args: str) -> list[Any]:
        return actor.do("cli", words=[str(self.sb.bins.cli), *args])

    def allowed(self, label: str, actor: Actor) -> None:
        """`run` on agents works from the actor's place, output and all."""
        name = f"run-{actor.folder.name}-{actor.number}"
        got = self.cli(actor, *AGENTS, "run", name, "--new", "--", "sh", "-c", "echo ok; exit 3")
        same(f"{label}: run", got, [3, "ok\n", ""])

    def refused(self, label: str, actor: Actor, instance: str = "agents") -> None:
        """A command and a request on a new connection are refused, and nothing was made."""
        before = self.sessions(instance)
        got = self.cli(actor, "--instance", instance, "new", "-d", "-s", "planted", "--", "sleep", "60")
        if got[0] != 1 or got[1] or not got[2].startswith("boltty-cli: "):
            raise Fail(f"{label}: new: exit {got[0]}, {got[1]!r}, {got[2][:160]!r}; want it refused")
        link = f"new-{actor.number}"
        same(f"{label}: connect", actor.do("open", **{"as": link, "to": str(self.sb.socket_path(instance))}), None)
        self.refused_on(f"{label}: a new connection", actor, link)
        same(f"{label}: sessions of {instance}", self.sessions(instance), before)

    def opens(self, label: str, actor: Actor) -> None:
        """The actor's connection `held` to agents, which works."""
        same(f"{label}: connect", actor.do("open", **{"as": "held", "to": self.agents}), None)
        self.works_on(label, actor)

    def works_on(self, label: str, actor: Actor) -> None:
        reply = actor.ask("held", "session_list")
        if reply.get("ok") is not True:
            raise Fail(f"{label}: a request on the open connection: {reply}")

    def refused_on(self, label: str, actor: Actor, link: str = "held") -> None:
        reply = actor.ask(link, "session_new", name="planted-raw")
        denied(label, reply)

    def unchanged(self) -> None:
        for name, pid in self.pids.items():
            same(f"{name}'s process", server_pid_of(self.sb.socket_path(name)), pid)


def denied(label: str, reply: dict[str, Any]) -> None:
    if reply.get("closed") is not True and (reply.get("error") or {}).get("code") != "permission_denied":
        raise Fail(f"{label}: got {json.dumps(reply)[:200]}, want permission_denied")


def with_rig(
    check: Callable[[Any], None], agents_env: dict[str, str | None] | None = None, rig: type[Rig] = Rig
) -> Callable[[Path, Bins, argparse.Namespace], None]:
    def run(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            check(rig(sb, agents_env))

    return run


def held_by_server(rig: Rig, label: str, actor: Actor) -> None:
    """The setup is what it says: the last process's parent is now main's server."""
    same(f"{label}: its parent", stat_of(actor.pid())["parent"], rig.pids["main"])


def in_pid_namespace(gate: Path, work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """Runs `gate --inside WORK` in a pid namespace of its own, where the next pid can be chosen."""
    own = ["unshare", "--user", "--map-current-user", "--keep-caps", "--pid", "--fork", "--kill-child", "--mount-proc"]
    tried = subprocess.run([*own, "sh", "-c", "echo 50 >/proc/sys/kernel/ns_last_pid"], capture_output=True, check=False)
    if tried.returncode != 0:
        raise Manual(f"no pid namespace of its own: {tried.stderr.decode(errors='replace').strip()[:160]}")
    words = [sys.executable, "-B", str(gate), "--inside", str(work), "--bin", str(bins.folder)]
    if ns.fault:
        words += ["--fault", ns.fault]
    got = subprocess.run([*own, *words], capture_output=True, text=True, timeout=120, check=False)
    if got.returncode != 0:
        lines = (got.stdout.strip() or got.stderr.strip() or "no reason given").splitlines()
        raise Fail(lines[-1])


def check_l1(rig: Rig) -> None:
    actor = rig.chain("plain", ("", ""))
    same("it has the pane's terminal", stat_of(actor.pid())["terminal"] != 0, True)
    rig.allowed("plain", actor)
    behind = rig.chain("background", ("", "", "g"))
    behind.end(1)
    held_by_server(rig, "background", behind)
    same("it is in the pane's session", stat_of(behind.pid())["session"], behind.pid(0))
    rig.allowed("background, its starter ended", behind)
    for label, program in (("plain", actor), ("background", behind)):
        rig.opens(label, program)
    other = rig.chain("other", ("", ""))
    other.end()
    rig.owner("main", "update-server")
    for label, program in (("plain", actor), ("background", behind)):
        rig.works_on(f"{label}, after the update", program)
        rig.allowed(f"{label}, after the update", program)


def check_l2(rig: Rig) -> None:
    actors = {}
    for name, traits in (("no-terminal", "sni"), ("own-terminal", "spi")):
        actor = actors[name] = rig.chain(name, ("", "", traits))
        actor.end(1)
        held_by_server(rig, name, actor)
        same(f"{name}: it has a terminal", stat_of(actor.pid())["terminal"] != 0, "p" in traits)
    for name, actor in actors.items():
        rig.refused(name, actor)
    rig.owner("main", "server", "stop")
    until(lambda: not process_alive(rig.pids["main"]), "main's server did not end", 10)
    for name, actor in actors.items():
        rig.refused(f"{name}, main's server ended", actor)


def check_l3(rig: Rig) -> None:
    opener = rig.chain("opener", ("", ""))
    rig.opens("the opener", opener)
    child = opener.fork()
    opener.end()
    rig.refused_on("the opener ended, its child asks", child)
    same("sessions", rig.sessions("agents"), ["keeper"])


def check_l4(rig: Rig) -> None:
    actor = rig.chain("closed", ("", "gi"))
    rig.opens("the pane is open", actor)
    rig.owner("main", "kill", "closed")
    same("main has the session", "closed" in rig.sessions("main"), False)
    same("the program outlived its pane", process_alive(actor.pid()), True)
    rig.refused_on("the pane closed", actor)
    rig.refused("the pane closed", actor)


def pid_again(rig: Rig) -> None:
    """Runs in a pid namespace of its own."""
    helper = rig.chain("helper", ("", ""))
    opener = rig.chain("opener", ("", ""))
    rig.opens("the opener", opener)
    child, pid = opener.fork(), opener.pid()
    opener.end()
    same("a new program has the opener's pid", helper.do("spawn_at", pid=pid), True)
    rig.refused_on("the opener's pid again", child)


def check_l5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    in_pid_namespace(Path(__file__).resolve(), work, bins, ns)


def check_l6(rig: Rig) -> None:
    # A server without sessions ends, so main keeps one when the pane's is killed.
    rig.owner_makes("main", "keeper")
    rig.chain("in-a-pane", ("", ""))
    with RpcConn.connect_owner(rig.sb.socket_path("agents")) as owner:
        env = {**rig.sb.env(), "TERM": "xterm-256color"}
        rig.owner_makes("agents", "shown", "sh", "-c", "echo shown-is-here; exec cat")
        client = Attached(rig.sb.bins.cli, [*AGENTS, "attach", "shown"], env)
        try:
            same("the attached terminal", client.shows("shown-is-here"), True)
            rig.owner("main", "kill", "in-a-pane")
            client.write("typed-by-the-owner")
            until(
                lambda: "typed-by-the-owner" in rig.owner("agents", "capture", "shown"),
                "what the owner typed in the attached terminal did not reach the session",
                5,
            )
            same("the open connection", len(owner.call(3, "session_list")["sessions"]), 2)
        finally:
            client.close()
    rig.owner("agents", "server", "status")
    rig.owner("agents", "rename", "shown", "renamed")
    rig.owner("agents", "kill", "renamed")
    actor = rig.chain("asks-to-stop", ("", ""))
    got = rig.cli(actor, *AGENTS, "server", "stop")
    same("server stop from a pane", (got[0], got[2].startswith("boltty-cli")), (1, True))
    rig.unchanged()


def cpu_of(pid: int) -> float:
    """User and system time of a process with all its threads, those that ended included, in microseconds."""
    fields = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8").rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) * 1e6 / os.sysconf("SC_CLK_TCK")


def check_l7(rig: Rig) -> None:
    actor = rig.chain("asks", ("", ""))
    server = rig.pids["agents"]
    extra, costs = [], []
    for number in range(ROUNDS):
        with RpcConn.connect_owner(rig.sb.socket_path("agents")) as owner:
            begun = cpu_of(server)
            for _ in range(REQUESTS):
                owner.call(3, "session_list")
            owners = cpu_of(server) - begun
        link = f"round-{number}"
        same("connect", actor.do("open", **{"as": link, "to": rig.agents}), None)
        begun = cpu_of(server)
        made, good = actor.do("burst", **{"as": link, "request": actor.request("session_list"), "times": REQUESTS})
        same("answers", good, made)
        drivers = cpu_of(server) - begun
        extra.append(drivers / made - owners / REQUESTS)
        costs.append(f"{owners / REQUESTS:.0f} and {drivers / made:.0f} ({made} made)")
    print(f"L7: microseconds per request, the owner's and a driver's: {', '.join(costs)}", flush=True)
    if min(extra) > MOST_MICROSECONDS:
        raise Fail(f"a driver's request costs {min(extra):.0f} microseconds more than the owner's, at most {MOST_MICROSECONDS}")


def check_l8(rig: Rig) -> None:
    pane = rig.chain("pane", ("", ""))
    terminal = stat_of(pane.pid())["terminal"]
    actor = rig.chain("copies", ("", "", "sni"))
    actor.end(1)
    held_by_server(rig, "copies", actor)
    # A terminal's device number has its own number in the low 8 bits and from bit 20 on.
    failed = actor.do("copy_number", number=(terminal & 0xFF) | (terminal >> 12 & 0xFFF00))
    if failed is not None:
        raise Manual(f"no devpts of its own: {failed}")
    same("its terminal's number", stat_of(actor.pid())["terminal"], terminal)
    rig.refused("on the copied number", actor)


def check_l9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, the programs of a release up to 2.6.5")

    class OlderMain(Sandbox):
        def start_server(self, *, instance: str | None = None, **options: object) -> kit.ServerProc:
            if instance is None:
                options["binary"] = ns.old_bin / "boltty-server"
            return super().start_server(instance=instance, **options)

    for part, check in (("left", check_l2), ("copied", check_l8)):
        with OlderMain(kit.private_dir(work / part), bins, ns.fault, keep=ns.keep) as sb:
            check(Rig(sb))


CHECKS = [
    ("L1", "in-the-pane", with_rig(check_l1)),
    ("L2", "left-the-pane", with_rig(check_l2)),
    ("L3", "opener-ended", with_rig(check_l3)),
    ("L4", "pane-closed", with_rig(check_l4)),
    ("L5", "pid-again", check_l5),
    ("L6", "owner-unaffected", with_rig(check_l6)),
    ("L7", "cost", with_rig(check_l7)),
    ("L8", "number-copied", with_rig(check_l8)),
    ("L9", "older-pane-server", check_l9),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="L9: a folder with the programs of a release up to 2.6.5")
    parser.add_argument("--inside", type=Path, help=argparse.SUPPRESS)

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "driver-takes-adopted": ("L9",),
    "driver-decided-once": ("L3", "L4", "L5"),
    "driver-pid-only": ("L5",),
    "driver-needs-starter": ("L1",),
    "driver-check-scans": ("L7",),
}


def main() -> int:
    ns = kit.make_arg_parser("Gate for who may drive another instance", extra=_extra_args).parse_args()
    if ns.inside is None:
        return kit.run_suite("gate-driver-pane", "BOLTTY_DRIVER_PANE_WORK", "boltty-dpane-", CHECKS, ns)
    # L5's own part, below the suite that holds the gate's lock.
    try:
        with_rig(pid_again)(ns.inside, Bins.pin(None, ns.bin_dir, ns.inside / "bin"), ns)
    except Fail as why:
        print(why)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
