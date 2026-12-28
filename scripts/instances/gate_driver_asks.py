#!/usr/bin/env python3
"""Gate: an instance asks the pane's own server whether a program that wants to drive it is in a pane (P1 to P12).

Usage:
  gate_driver_asks.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only P1,P3] [--fault NAME] [--manual-ok] [--keep]

The server of a pane knows the pid and the start time of each program it started a pane with. An instance that lists
the pane's asks it, at the first request of a connection that wants to drive and when the pane had to be looked up
anew, whether the leader of the caller's session is one of them. A no refuses that request. It waits for the answer at
most 1 s and serves everybody else meanwhile; once it was a yes, the connection is not asked about again. A server of an
earlier release says that it does not know the question: then the rules of scripts/instances/gate_driver_pane.py hold
alone. Without an answer, with a broken one or when the server says it is busy, the request is refused with
SILENCE below, and the next request on the connection asks again. An answer counts only from the process that is the pane's server;
when another process listens on its socket, the caller is refused. The pane's server is the one that holds the pane at
that moment, so an update or a restart of it refuses nobody for good. The question is answered for every client of the
same user, an instance that was itself started from a pane included.

The question is the first line of a connection: {"v": 3, "id": ID, "op": "pane_program", "pid": PID, "start": START},
START as in /proc/PID/stat; the answer's result is {"in_pane": true} or {"in_pane": false}, and the connection closes.
It takes no agent's seat. For that a server reads the first line of at most 16 connections of programs in panes before
they have a seat, for at most 1 s each. A connection with another first line, with none after that second, or beyond
the 16 takes a seat as before; the question gets the error code `busy` there.

"Refused" and "allowed" are as in gate_driver_pane.py, whose sandbox and instances this gate uses.

Checks, expected results fixed before the build:
  P1  terminal-taken     a program that left the pane's session takes the pane's own terminal over once the program the
                         pane was started with has ended, while the pane still shows: refused on a new connection, and
                         on one it opened while it was in the pane.
  P2  in-the-pane        a program of the pane, and one in the background whose starter ended: allowed, also after
                         `update-server` of the pane's server.
  P3  no-answer          main's server is stopped with SIGSTOP: a program in its pane has its first answer from agents
                         within 1.5 s: refused with SILENCE; the owner's request to agents meanwhile takes at most
                         0.5 s. After SIGCONT the same connection works.
  P4  another-listener   another process listens on main's socket and answers the question, once with a yes and once as a
                         server that does not know it: a program in main's pane is refused both times, with "the
                         program that opened this connection is no longer in a pane of main".
  P5  each-other         agents and nested list each other: 5 rounds of 4 connections each way at the same time all
                         work, within 10 s together.
  P6  older-server       (--old-bin DIR, an earlier release; MANUAL without it) main runs that release: a program in its
                         pane is allowed.
  P7  update-and-restart a program in main's pane connects again and again while main's server is updated, and while it
                         is restarted with its shells kept: within 2 s of the command's end it is allowed, on a new
                         connection and on one it had open before.
  P8  started-in-a-pane  the server of nested was started from main's pane: a program in main's pane may drive it, and
                         one that took its pane's terminal over is refused, as in P1.
  P9  question-bounds    asked from main's pane, agents says true for the first program of its pane, and false for that
                         program's child and for a wrong start time; nothing is answered after the question. While 16
                         connections send nothing the question is answered `busy` (within 0.6 s of the first of them),
                         and a driver's and the owner's requests work; 1.5 s later it is answered again.
  P10 window-beside      a window attaches to agents and keys are typed into its pane, alone and while a program in
                         main's pane keeps 50 silent connections open and replaces them every 0.5 s: 3 rounds each, in
                         turn. The median time from the window's start to the first key that arrives is at most 0.5 s
                         longer beside them, the median time of a key at most 50 ms.
  P11 silent-takeover    P1's program, with main's server stopped once it has the terminal, and with the server stopped
                         before it takes it: refused on a new connection, and refused after SIGCONT too, on that
                         connection and on another.
  P12 full-line          nested's server runs in a pane of main, so who asks it waits in the line of 16. A program that
                         took over the terminal of a pane of nested asks agents, driven from nested, 20 times while a
                         program in main's pane keeps 50 silent connections to nested open: refused every time, at least
                         once with SILENCE (the line was full). With the line empty it is refused too, and a program in
                         a pane of nested is allowed.

Planted faults (BOLTTY_CONTROL_FAULT), each failing at least the checks named:
  pane-server-not-asked     P1, P8
  pane-silence-refused      P6 (an older server's answer refuses too)
  pane-silence-allowed      P3, P11, P12 (no answer lets the program through)
  pane-answer-awaited       P3 (no limit to the wait)
  pane-answer-any-process   P4 (who listens on the socket is not looked at)
  pane-answer-owner-only    P8, P9 (the question is answered for the owner alone)
  pane-question-unbounded   P9 (any number of connections may wait to ask)
  pane-look-in-accept       P10 (the first line is waited for where connections are accepted)

Prints "PASS Pn name", "FAIL Pn name: why" or "MANUAL Pn name: why" per check, then "gate-driver-asks: PASS" (exit 0)
or "gate-driver-asks: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import json
import os
import signal
import socket
import statistics
import sys
import threading
import time
from pathlib import Path
from typing import Any, Self

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_driver_pane import Actor, Rig, denied, held_by_server, same, stat_of, with_rig
from instance_kit import Bins, Fail, Manual, RpcConn, Sandbox, server_pid_of, until

ROUNDS = 5
# Fewer than the connections a Light instance takes from programs in panes.
AT_ONCE = 4
SILENT = 16
BESIDE = 50
SILENCE = "the server of {} did not answer whether this program is in one of its panes; try again"
KEYS = 20


class EachOther(Rig):
    MORE = ({"name": "nested", "profile": "light", "log": "off", "driven_from": ["agents"]},)

    def configure(self, drivers: list[str]) -> None:
        super().configure([*drivers, "nested"])


class InPane(Rig):
    MORE = ({"name": "nested", "profile": "light", "log": "off", "driven_from": ["main"]},)


class DrivenFromNested(InPane):
    def configure(self, drivers: list[str]) -> None:
        super().configure([*drivers, "nested"])


class ClassicInput(Rig):
    """Keys typed in a window go straight to the pane's program."""

    def configure(self, drivers: list[str]) -> None:
        light = {"profile": "light", "log": "off"}
        self.sb.write_config(
            {"restore_layout": False, "command_input": "classic"},
            instances=[{"name": "agents", **light, "driven_from": drivers}, {"name": "shells", **light}],
        )


def takes_over(rig: Rig, name: str, actor: Actor, instance: str = "main", shows: bool = True) -> None:
    """The pane's program ends and the actor, in a session of its own, takes the pane's terminal. `shows`: the pane's
    server is asked whether the pane is still there."""
    terminal = stat_of(actor.pid(0))["terminal"]
    for index in reversed(range(actor.last)):
        actor.end(index)
    if instance == "main":
        held_by_server(rig, name, actor)
    else:
        same(f"{name}: its parent", stat_of(actor.pid())["parent"], server_pid_of(rig.sb.socket_path(instance)))
    same(f"{name}: take the pane's terminal", actor.do("take_terminal"), None)
    now = stat_of(actor.pid())
    same(f"{name}: its session and terminal", (now["session"], now["terminal"]), (actor.pid(), terminal))
    if shows:
        same(f"{name}: the pane still shows", name in rig.sessions(instance), True)


def check_p1(rig: Rig) -> None:
    actor = rig.chain("taken", ("", "", "si"))
    takes_over(rig, "taken", actor)
    rig.refused("on the terminal it took", actor)
    actor = rig.chain("connected", ("", "i"))
    rig.opens("in the pane", actor)
    actor.do("new_session")
    takes_over(rig, "connected", actor)
    rig.refused_on("on the terminal it took, the open connection", actor)


def check_p2(rig: Rig) -> None:
    actor = rig.chain("plain", ("", ""))
    behind = rig.chain("background", ("", "", "g"))
    behind.end(1)
    held_by_server(rig, "background", behind)
    for when in ("before", "after"):
        for label, program in (("plain", actor), ("background", behind)):
            rig.allowed(f"{label}, {when} the update", program)
        if when == "before":
            rig.owner("main", "update-server")


def silent(label: str, reply: dict[str, Any], instance: str = "main") -> None:
    """Refused because the pane's server gave no answer, in just those words."""
    got = reply.get("error") or reply
    same(label, (got.get("code"), got.get("message")), ("permission_denied", SILENCE.format(instance)))


def check_p3(rig: Rig) -> None:
    actor = rig.chain("plain", ("", ""))
    with RpcConn.connect_owner(rig.sb.socket_path("agents")) as owner:
        os.kill(rig.pids["main"], signal.SIGSTOP)
        try:
            begun = time.monotonic()
            actor.tell("open", **{"as": "held", "to": rig.agents})
            waits = actor.tell("ask", **{"as": "held", "request": actor.request("session_list")})
            time.sleep(0.1)
            asked = time.monotonic()
            owner.call(3, "session_list")
            owners = time.monotonic() - asked
            reply = actor.answer(waits)
            took = time.monotonic() - begun
        finally:
            os.kill(rig.pids["main"], signal.SIGCONT)
    silent("the program in the pane", reply)
    rig.works_on("after SIGCONT, the same connection", actor)
    if took > 1.5 or owners > 0.5:
        raise Fail(f"the driver's answer took {took:.2f} s (at most 1.5), the owner's {owners:.2f} s (at most 0.5)")


class Listener:
    """While entered, this process listens on the socket at `path` and gives each request the answer `says`."""

    def __init__(self, path: Path, says: dict[str, Any]) -> None:
        self.path, self.says = path, says

    def serve(self) -> None:
        while True:
            try:
                link, _ = self.socket.accept()
            except OSError:
                return
            with link, link.makefile("rb") as lines:
                link.settimeout(2)
                try:
                    request = json.loads(lines.readline())
                    link.sendall(json.dumps({"id": request["id"], **self.says}).encode() + b"\n")
                except (OSError, ValueError, KeyError):
                    continue

    def __enter__(self) -> Self:
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.bind(str(self.path))
        self.socket.listen()
        threading.Thread(target=self.serve, daemon=True).start()
        return self

    def __exit__(self, *_exc: object) -> None:
        # Closing alone does not wake a thread that waits in accept.
        self.socket.shutdown(socket.SHUT_RDWR)
        self.socket.close()
        self.path.unlink()


def check_p4(rig: Rig) -> None:
    actor = rig.chain("plain", ("", ""))
    rig.allowed("main's own socket", actor)
    path = rig.sb.socket_path("main")
    aside = path.with_name("aside.sock")
    path.rename(aside)
    wrong = []
    try:
        for label, says in (
            ("a yes", {"ok": True, "result": {"in_pane": True}}),
            ("the question unknown", {"ok": False, "error": {"code": "permission_denied", "message": "Owner authentication required"}}),
        ):
            with Listener(path, says):
                link = f"other-{label}"
                same("connect", actor.do("open", **{"as": link, "to": rig.agents}), None)
                error = actor.ask(link, "session_new", name="planted-raw").get("error") or {}
                want = "the program that opened this connection is no longer in a pane of main"
                if (error.get("code"), error.get("message")) != ("permission_denied", want):
                    wrong.append(f"another process answers {label}: got {error or 'a session'}, want {want!r}")
                else:
                    rig.refused(f"another process answers {label}", actor)
    finally:
        aside.rename(path)
    if wrong:
        raise Fail("; ".join(wrong))


def check_p5(rig: Rig) -> None:
    rig.sb.start_server(instance="nested")
    ways = [(rig.chain("to-nested", ("", ""), "agents"), "nested"), (rig.chain("to-agents", ("", ""), "nested"), "agents")]
    begun = time.monotonic()
    waits = []
    for _ in range(ROUNDS):
        for number in range(AT_ONCE):
            for actor, to in ways:
                # The link of the round before closes when its name is used again.
                link = f"link-{number}"
                actor.tell("open", **{"as": link, "to": str(rig.sb.socket_path(to))})
                asked = actor.tell("ask", **{"as": link, "request": actor.request("session_list")})
                waits.append((actor, to, asked))
    for actor, to, asked in waits:
        same(f"a request to {to}", actor.answer(asked).get("ok"), True)
    if (took := time.monotonic() - begun) > 10:
        raise Fail(f"{len(waits)} connections took {took:.1f} s, at most 10")


def check_p6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")

    class OlderMain(Sandbox):
        def start_server(self, *, instance: str | None = None, **options: object) -> kit.ServerProc:
            if instance is None:
                options["binary"] = ns.old_bin / "boltty-server"
            return super().start_server(instance=instance, **options)

    with OlderMain(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        rig.allowed("a pane of the older server", rig.chain("plain", ("", "")))


def check_p7(rig: Rig) -> None:
    actor = rig.chain("plain", ("", ""))
    rig.opens("before", actor)
    for words in (("update-server",), ("server", "restart")):
        label = " ".join(words)
        done = threading.Event()
        failed: list[Exception] = []

        def change(words: tuple[str, ...] = words, done: threading.Event = done, failed: list[Exception] = failed) -> None:
            try:
                rig.owner("main", *words)
            except Exception as why:  # noqa: BLE001 (raised again below)
                failed.append(why)
            finally:
                done.set()

        def connects() -> bool:
            actor.do("open", **{"as": "again", "to": rig.agents})
            return actor.ask("again", "session_list").get("ok") is True

        thread = threading.Thread(target=change)
        thread.start()
        while not done.is_set():
            connects()
        thread.join()
        if failed:
            raise failed[0]
        until(connects, f"after {label}: still refused 2 s later", 2)
        rig.works_on(f"after {label}, the connection from before", actor)
        rig.allowed(f"after {label}", actor)


def check_p8(rig: Rig) -> None:
    actor = rig.chain("plain", ("", ""))
    nested = ("--instance", "nested")
    made = rig.cli(actor, *nested, "new", "-d", "-s", "keeper", "--", "sleep", "600")
    same("a session on nested from main's pane", (made[0], made[2]), (0, ""))
    above = server_pid_of(rig.sb.socket_path("nested"))
    while above not in (rig.pids["main"], 1):
        above = stat_of(above)["parent"]
    same("nested's server is below main's", above, rig.pids["main"])
    same("ls on nested", rig.cli(actor, *nested, "ls"), [0, "keeper\n", ""])
    taken = rig.chain("taken", ("", "", "si"))
    takes_over(rig, "taken", taken)
    rig.refused("on the terminal it took", taken, "nested")


def start_of(pid: int) -> int:
    """When a process started, in clock ticks since the machine did."""
    return int(Path(f"/proc/{pid}/stat").read_text(encoding="utf-8").rsplit(")", 1)[1].split()[19])


def check_p9(rig: Rig) -> None:
    pane = rig.chain("pane", ("", ""), "agents")
    actor = rig.chain("asks", ("", ""))
    first, child = pane.pid(0), pane.pid()

    def ask(link: str, pid: int, start: int) -> dict[str, Any]:
        actor.tell("open", **{"as": link, "to": rig.agents})
        return actor.ask(link, "pane_program", pid=pid, start=start)

    for label, pid, start, want in (
        ("the first program", first, start_of(first), True),
        ("its child", child, start_of(child), False),
        ("a wrong start time", first, start_of(first) + 1, False),
    ):
        reply = ask("question", pid, start)
        same(label, (reply.get("ok"), reply.get("result")), (True, {"in_pane": want}))
    same("a request after the question", actor.ask("question", "session_list"), {"closed": True})

    with RpcConn.connect_owner(rig.sb.socket_path("agents")) as owner:
        begun = time.monotonic()
        for number in range(SILENT):
            actor.tell("open", **{"as": f"silent-{number}", "to": rig.agents})
        # A connection joins the line a moment after it is opened, so the line may not be full yet: ask until it is.
        reply = ask("one-more", first, start_of(first))
        while (reply.get("error") or {}).get("code") != "busy" and time.monotonic() - begun < 0.6:
            reply = ask("one-more", first, start_of(first))
        actor.tell("open", **{"as": "driver", "to": rig.agents})
        same("a driver's request meanwhile", actor.ask("driver", "session_list").get("ok"), True)
        owner.call(3, "session_list")
        if (took := time.monotonic() - begun) > 0.9:
            raise Fail(f"the setup took {took:.2f} s: too slow to say anything about the 1 s limit; run it again")
    got = (reply.get("ok"), (reply.get("error") or {}).get("code"))
    same("the question beside 16 silent connections", got, (False, "busy"))
    time.sleep(1.5)
    reply = ask("later", first, start_of(first))
    same("the question 1.5 s later", (reply.get("ok"), reply.get("result")), (True, {"in_pane": True}))


class SilentConnections:
    """While entered, the actor holds BESIDE connections to an instance that send nothing, renewed every 0.5 s."""

    def __init__(self, rig: Rig, actor: Actor, instance: str = "agents") -> None:
        self.to = str(rig.sb.socket_path(instance))
        self.actor = actor
        self.done = threading.Event()
        self.thread = threading.Thread(target=self.renew)

    def renew(self) -> None:
        while not self.done.is_set():
            for number in range(BESIDE):
                # The one of the round before closes when its name is used again.
                last = self.actor.tell("open", **{"as": f"beside-{number}", "to": self.to})
            end = time.monotonic() + 30
            while not last.exists() and time.monotonic() < end:
                time.sleep(0.02)
            self.done.wait(0.5)

    def __enter__(self) -> None:
        self.thread.start()
        time.sleep(0.3)

    def __exit__(self, *_exc: object) -> None:
        self.done.set()
        self.thread.join()


def window_times(rig: Rig, typed: Path) -> tuple[float, float]:
    """Seconds from a window's start to the first key that reaches its pane, and the median of the keys after it."""

    def arrives(key: str, timeout: float) -> bool:
        size = typed.stat().st_size
        window.xdotool("key", key)
        end = time.monotonic() + timeout
        while typed.stat().st_size == size and time.monotonic() < end:
            time.sleep(0.002)
        return typed.stat().st_size > size

    begun = time.monotonic()
    window = rig.sb.open_window(instance="agents", timeout=60)
    try:
        window.xdotool("search", "--sync", "--onlyvisible", "--class", "boltty", "windowfocus", "--sync")
        while not arrives("a", 0.2):
            if time.monotonic() - begun > 60:
                raise Fail("no key reached the window's pane within 60 s")
        attached = time.monotonic() - begun
        # Keys sent before the pane was there may still arrive.
        time.sleep(1)
        times = []
        for _ in range(KEYS):
            pressed = time.monotonic()
            same("a key arrives within 10 s", arrives("b", 10), True)
            times.append(time.monotonic() - pressed)
        return attached, statistics.median(times)
    finally:
        window.close()


def check_p10(rig: Rig) -> None:
    typed = rig.sb.work / "typed"
    typed.touch()
    rig.owner_makes("agents", "typed", "sh", "-c", 'stty raw -echo; exec cat >>"$0"', str(typed))
    rig.owner("agents", "kill", "keeper")
    actor = rig.chain("beside", ("", ""))
    alone, beside = [], []
    for _ in range(3):
        alone.append(window_times(rig, typed))
        with SilentConnections(rig, actor):
            beside.append(window_times(rig, typed))
    (start, key), (start_beside, key_beside) = (
        [statistics.median(column) for column in zip(*times, strict=True)] for times in (alone, beside)
    )
    print(
        f"P10: the first key after {start:.2f} s alone and {start_beside:.2f} s beside {BESIDE} connections; "
        f"a key {key * 1000:.0f} and {key_beside * 1000:.0f} ms",
        flush=True,
    )
    if start_beside - start > 0.5 or key_beside - key > 0.05:
        raise Fail("the window is slower beside silent connections: at most 0.5 s for the first key and 50 ms for a key")


def check_p11(rig: Rig) -> None:
    for name, stopped_first in (("before", False), ("during", True)):
        actor = rig.chain(name, ("", "", "si"))
        if not stopped_first:
            takes_over(rig, name, actor)
        os.kill(rig.pids["main"], signal.SIGSTOP)
        try:
            if stopped_first:
                takes_over(rig, name, actor, shows=False)
            same(f"{name}: connect", actor.do("open", **{"as": "held", "to": rig.agents}), None)
            silent(f"{name}: with main stopped", actor.ask("held", "session_new", name="planted-raw"))
        finally:
            os.kill(rig.pids["main"], signal.SIGCONT)
        rig.refused_on(f"{name}: after SIGCONT, the same connection", actor)
        rig.refused(f"{name}: after SIGCONT", actor)
    same("sessions of agents", rig.sessions("agents"), ["keeper"])


def check_p12(rig: Rig) -> None:
    outer = rig.chain("outer", ("", ""))

    def chain(name: str, levels: tuple[str, ...]) -> Actor:
        """A chain in a new pane of nested, whose server the first one starts from main's pane."""
        actor = Actor(rig.sb.work / name, len(levels) - 1)
        made = rig.cli(outer, "--instance", "nested", "new", "-d", "-s", name, "--", *rig.chain_words(name, levels))
        same(f"{name}: a session on nested", (made[0], made[2]), (0, ""))
        actor.pid()
        return actor

    rig.allowed("a pane of nested", chain("plain", ("", "")))
    taken = chain("taken", ("", "", "si"))
    takes_over(rig, "taken", taken, "nested")
    rig.refused("the line empty", taken)
    before = rig.sessions("agents")
    said = []
    with SilentConnections(rig, outer, "nested"):
        for number in range(20):
            link = f"try-{number}"
            same("connect", taken.do("open", **{"as": link, "to": rig.agents}), None)
            reply = taken.ask(link, "session_new", name="planted-raw")
            denied(f"try {number + 1} beside {BESIDE} silent connections", reply)
            said.append((reply.get("error") or {}).get("message"))
            time.sleep(0.1)
    full = said.count(SILENCE.format("nested"))
    print(f"P12: {full} of {len(said)} tries met a full line", flush=True)
    if not full:
        raise Fail(f"no try met a full line, so this shows nothing: {sorted(set(map(str, said)))}")
    same("sessions of agents after the tries", rig.sessions("agents"), before)


CHECKS = [
    ("P1", "terminal-taken", with_rig(check_p1)),
    ("P2", "in-the-pane", with_rig(check_p2)),
    ("P3", "no-answer", with_rig(check_p3)),
    ("P4", "another-listener", with_rig(check_p4)),
    ("P5", "each-other", with_rig(check_p5, rig=EachOther)),
    ("P6", "older-server", check_p6),
    ("P7", "update-and-restart", with_rig(check_p7)),
    ("P8", "started-in-a-pane", with_rig(check_p8, rig=InPane)),
    ("P9", "question-bounds", with_rig(check_p9)),
    ("P10", "window-beside", with_rig(check_p10, rig=ClassicInput)),
    ("P11", "silent-takeover", with_rig(check_p11)),
    ("P12", "full-line", with_rig(check_p12, rig=DrivenFromNested)),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="P6: a folder with an earlier release's programs")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "pane-server-not-asked": ("P1", "P8"),
    "pane-silence-refused": ("P6",),
    "pane-silence-allowed": ("P3", "P11", "P12"),
    "pane-answer-awaited": ("P3",),
    "pane-answer-any-process": ("P4",),
    "pane-answer-owner-only": ("P8", "P9"),
    "pane-question-unbounded": ("P9",),
    "pane-look-in-accept": ("P10",),
}


def main() -> int:
    ns = kit.make_arg_parser("Gate for asking the pane's own server", extra=_extra_args).parse_args()
    return kit.run_suite("gate-driver-asks", "BOLTTY_DRIVER_ASKS_WORK", "boltty-dasks-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
