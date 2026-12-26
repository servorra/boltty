#!/usr/bin/env python3
"""Program Resume Protocol (OSC 7577) gate: which reports a session server believes, and that its tokens stay private.

Usage: gate_program_resume.py --server SERVER --old-server SERVER [--fault NAME] [--only P1,P2] [--keep]

Every expected result comes from the published specification, revision 0.6 of 2026-12-01
(https://www.superlogical.com/rex/docs/build/program-resume, its Markdown form with sha256 bc84790c82877f04...), except
where Boltty is stricter, which the specification leaves to the terminal: a report only names the conversation, and only
when its arguments are the agent's resume_conversation_command word for word. The gate signs its reports itself and
first checks its signing against the four hashes the specification prints.

The rig is gate_restore_agents.py's. The gate writes the reports to the pane's terminal, byte for byte as the program in
it would. Each case has its own pane and folder: an agent, a first report naming its conversation base-CASE, then
the case's own bytes; after a reboot the arguments the agent was started with show what the server made of them:
  new      `--resume next-CASE`: the report was accepted
  ignored  `--resume base-CASE`: the report had no effect
  rejected `--continue`: the report was refused and the owner's earlier record went with it
  nothing  no start at all

Checks (expected values fixed before the build):
  P1   accepted: two reports in one second (the last counts); BEL as the end; an absolute path as the program; base64
       without padding; an unknown key; a time 30 s off either way; 2,048 bytes in all; written one byte at a time;
       straight after a sequence that never ended
  P2   ignored: a wrong, missing, misplaced or upper-case mac; one changed byte; signed with another pane's token, with
       the token in the server's own environment or with none; no time, 90 s old, 90 s ahead, too large; an older report
       after a newer one; a report cut short; a body of `?`; a pid that is 0 or too large, which has no owner
  P3   rejected: a repeated key, a malformed pair, neither or both of argv and clear, clear=2, an empty first argument, a
       relative path or a leading `-` as the program, wrong padding, bytes that are not UTF-8, a control character, a
       relative cwd, `need` of an unknown key, an id with shell characters
  P4   other arguments than the conversation command's: nothing starts, the pane says why and shows none of them
  P5   clear: nothing starts and the pane says so; a report after a clear counts again
  P6   a report for a process that is not the pane's agent (another program's, another pane's, one that is gone, one of
       another user) leaves the agent's record alone, also when that report is refused
  P7   `cat` of a file holding a report signed with a token that is not the pane's: no conversation, no PWNED
  P8   tokens: 22 to 64 characters of [A-Za-z0-9_-], one of its own in each pane, its side shell and each pane after a
       reboot; never the one in the server's own environment; a report signed before the reboot is ignored after it
  P9   a pane that prints its token: the token is in no file of the run (state, saved output, logs, history, notices) and
       on no command line, scanned throughout, at the kill and after the restore
  P10  a sequence that never ends: its first 32 MiB make the server grow by at most 8 MiB more than the older server in
       the same run, 96 MiB more by less than 8 MiB; it answers within 1 s throughout and keeps the record
  P11  resets, screen switches, erasing and prompt marks leave the record alone
  P12  an update that keeps the shells: the record stays, the token still works
  P13  two reboots, the resumed agent silent: the same conversation again
  P14  a command of 64 arguments is accepted
  P15  the reported folder: gone at the restore, no start and the pane says so without its path; another than the pane's, the agent starts there; none, it
       starts in its own process's folder, whatever folder an OSC 7 in the output names

  P16  the sources disagree: the agent's own arguments name one conversation, its session file another, its report a third
       and resume_command the folder's latest. The report wins, also over a file written after it; without a report that
       counts (none, forged, refused) the file; after a clear, or with other options, nothing, whatever the file names.
       One conversation named by a report in one pane and by a file in another is resumed in one of them

Prints "PASS Pn name" or "FAIL Pn name: why" per check, then "gate-program-resume: PASS" (exit 0) or
"gate-program-resume: FAIL Pn ..." (exit 1). FAULTS lists each planted fault and the checks it must fail.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import sys
import threading
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from itertools import pairwise
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE))
import gate_restore_agents as agents_gate
from gate_restore_agents import (
    AGENT,
    CANARY,
    CONTINUE,
    QUIT_FOR,
    REREAD,
    RESUME_OWN,
    SESSION_FIELD,
    Rig,
    agent,
    own,
    settings,
)
from pane_gate_kit import Conn, Expect, need, take_lock, until, wait

GATE = "gate-program-resume"
VARIABLE = "OSC7577_TOKEN"
OPEN, ST, BEL = b"\x1b]7577;", b"\x1b\\", b"\x07"
# A token the server itself was started with, as when it is started from a pane of another terminal.
INHERITED = "inherited-token-of-the-parent-terminal"
OPTIONS = f"Not started here: {AGENT} was started with other options than its resume command."
CLEARED = f"Not started here: {AGENT} had no conversation open."
GONE = f"Not started here: the folder {AGENT} was working in is gone."
WINDOW = 60
FLOOD_MIB = 8

Arguments = tuple[str, ...]


def new(folder: str) -> Arguments:
    """What the agent of the pane in `folder` starts with when the case's report was accepted. Each pane has
    conversations of its own: one that two panes had open comes back in one of them only."""
    return ("--resume", f"next-{folder}")


def ignored(folder: str) -> Arguments:
    return ("--resume", f"base-{folder}")


def rejected(folder: str) -> Arguments:
    return tuple(CONTINUE)


# The specification's own examples: body, token, hash.
SPEC_TOKEN = "dummy-token-replace-me"
SPEC_EXAMPLES = [
    (
        "pid=74877:time=1795543200:argv=bnZpbQ==,LVM=,L2hvbWUvdXNlci8ubG9jYWwvc3RhdGUvbnZpbS9zZXNzaW9ucy84ZjJjMWQudmlt",
        "9dbb99bfb856749a87563839d7ce9062818d78cf25909db93f309e0cd3b1909b",
    ),
    ("pid=74877:time=1795543200:clear=1", "c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93"),
    (
        "pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==",
        "35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1",
    ),
    (
        "pid=90412:time=1795543200:argv=cmVzdW1lLXdyYXA=,c3No,ZGV2Ym94",
        "e76149d0ba54a83570ffab0583867dacdfa23928ba9d18604f0badea88b62b65",
    ),
]


def mac(body: str, token: str) -> str:
    """SHA-256 over the body before `:mac=`, one `:` and the token, as 64 lower-case hex digits."""
    return hashlib.sha256(f"{body}:{token}".encode()).hexdigest()


def b64(value: str | bytes) -> str:
    return base64.b64encode(value.encode() if isinstance(value, str) else value).decode()


def sequence(body: str, end: bytes = ST) -> bytes:
    return OPEN + body.encode() + end


def resume(conversation: str, program: str = "gate-agent") -> str:
    """The argv key of a report naming `conversation`, as resume_conversation_command has it."""
    return "argv=" + ",".join(b64(word) for word in (program, "--resume", conversation))


class Pane:
    """One case's pane: its agent's pid, its token and its terminal."""

    def __init__(self, rig: Rig, folder: str, command: str = "gate-agent first --unannounced") -> None:
        self.rig, self.folder = rig, folder
        mark = len(rig.log())
        self.tab = rig.pane(folder, command)
        self.pid = next(e["pid"] for e in rig.log()[mark:] if Path(e["cwd"]).name == folder)
        self.terminal = Path(os.readlink(f"/proc/{self.pid}/fd/1"))
        self.token = token_of(self.pid)

    @property
    def next(self) -> str:
        """The argv key of a report naming this pane's conversation `next`."""
        return resume(new(self.folder)[1])

    @property
    def base(self) -> str:
        return resume(ignored(self.folder)[1])

    def signed(self, *keys: str, at: int | None = None, pid: int | str | None = None, token: str | None = None) -> str:
        """A body of pid, time and `keys` with its mac. `at` is the time (now when left out)."""
        when = int(time.time()) if at is None else at
        body = ":".join((f"pid={self.pid if pid is None else pid}", f"time={when}", *keys))
        return self.sign(body, token)

    def sign(self, body: str, token: str | None = None) -> str:
        return f"{body}:mac={mac(body, self.token if token is None else token)}"

    def write(self, data: bytes, one_by_one: bool = False) -> None:
        with self.terminal.open("wb", buffering=0) as terminal:
            for piece in [data[i : i + 1] for i in range(len(data))] if one_by_one else [data]:
                view = memoryview(piece)
                while view:
                    view = view[terminal.write(view) :]
                if one_by_one:
                    time.sleep(0.002)

    def report(self, *keys: str, **options: Any) -> None:
        self.write(sequence(self.signed(*keys, **options)))


def token_of(pid: int) -> str:
    """The token in process `pid`'s environment."""
    prefix = f"{VARIABLE}=".encode()
    entries = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
    return next((entry[len(prefix) :].decode() for entry in entries if entry.startswith(prefix)), "")


def need_own_token(pane: Pane) -> None:
    need(pane.token and pane.token != INHERITED, "the pane has no token of its own")


def reporting(**changed: Any) -> dict[str, Any]:
    """Settings whose agent names its conversation by reports alone."""
    return settings(agents=[{**agent(), "resume_conversation_command": RESUME_OWN}], **changed)


class ReportRig(Rig):
    def env(self) -> dict[str, str]:
        return {**super().env(), VARIABLE: INHERITED}


class Suite(agents_gate.Suite):
    rig = ReportRig

    @contextmanager
    def server(self, config: dict[str, Any] | None = None, **options: Any) -> Iterator[Rig]:
        with super().server(reporting() if config is None else config, **options) as rig:
            yield rig

    def finish(self) -> int:
        agents_gate.end_processes_under([self.work])
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        failed = [number for number in CHECKS if self.results.get(number) is False]
        print(f"{GATE}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
        return 1 if failed else 0


Case = Callable[[Pane], bytes]


def settled_reboot(h: Rig, starts: int) -> int:
    """A reboot; waits until `starts` agents are back (or 20 s passed), then for any start too many."""
    h.settle()
    mark = len(h.log())
    h.reboot()
    h.back(mark)
    wait(lambda: len(h.starts(mark)) >= starts, 20)
    time.sleep(2)
    return mark


def outcomes(
    suite: Suite, expect: Expect, cases: dict[str, Case], want: Callable[[str], Arguments], hold: int = 0
) -> None:
    """Each case in a pane of its own after a report naming `base`; what each agent was resumed with."""
    with suite.server() as h:
        h.pane("c0", CANARY)
        for name, case in cases.items():
            pane = Pane(h, name)
            need_own_token(pane)
            pane.report(pane.base)
            pane.write(case(pane), one_by_one=name == "split")
        # Longer than an ended agent may be held for an orderly shutdown, where a case could seem to end one.
        time.sleep(hold)
        mark = settled_reboot(h, len(cases))
        got = {folder: argv for _, argv, folder in h.starts(mark)}
        expect.equal("starts", len(h.starts(mark)), len(cases))
        for name in cases:
            expect.equal(name, got.get(name), want(name))
        expect.equal("PWNED files", h.pwned(), [])


def now() -> int:
    return int(time.time())


def full_length(pane: Pane) -> bytes:
    """An accepted report of exactly 2,048 bytes from ESC to the end of ST, filled with a key nobody knows."""
    bare = len(sequence(pane.signed(pane.next, "pad=")))
    data = sequence(pane.signed(pane.next, "pad=" + "x" * (2048 - bare)))
    need(len(data) == 2048, f"the gate's own report has {len(data)} bytes")
    return data


def p1(suite: Suite, expect: Expect) -> None:
    cases: dict[str, Case] = {
        "twice": lambda p: sequence(p.signed(resume("middle"))) + sequence(p.signed(p.next)),
        "bel": lambda p: sequence(p.signed(p.next), BEL),
        "path": lambda p: sequence(p.signed(resume(new(p.folder)[1], f"{p.rig.folder}/bin/gate-agent"))),
        "unpadded": lambda p: sequence(p.signed(p.next.replace("=", "").replace("argv", "argv="))),
        "unknown-key": lambda p: sequence(p.signed("later=1", p.next)),
        "ahead": lambda p: sequence(p.signed(p.next, at=now() + WINDOW // 2)),
        "full-length": full_length,
        "split": lambda p: sequence(p.signed(p.next)),
        "after-unended": lambda p: OPEN + b"pid=1:time=" + sequence(p.signed(p.next)),
    }
    outcomes(suite, expect, cases, new)
    # A report 30 s old counts too, but only where no newer one came first.
    with suite.server() as h:
        h.pane("c0", CANARY)
        pane = Pane(h, "behind")
        need_own_token(pane)
        pane.report(pane.next, at=now() - WINDOW // 2)
        mark = settled_reboot(h, 1)
        expect.equal("behind", h.starts(mark), [("gate-agent", new("behind"), "behind")])


def p2(suite: Suite, expect: Expect) -> None:
    def altered(p: Pane) -> bytes:
        right = new(p.folder)[1]
        return sequence(p.signed(p.next)).replace(b64(right).encode(), b64(right[:-1] + "x").encode())

    def misplaced(p: Pane) -> bytes:
        body = f"pid={p.pid}:time={now()}:{p.next}"
        return sequence(f"mac={mac(body, p.token)}:{body}")

    def neighbour(p: Pane) -> bytes:
        other = Pane(p.rig, p.folder + "-other", "gate-prog neighbour")
        need(other.token != p.token, "two panes share a token")
        return sequence(p.signed(p.next, token=other.token))

    def older(p: Pane) -> bytes:
        return sequence(p.signed(p.next, at=now() - 5))

    # One key missing at a time, the rest signed as it should be.
    cases: dict[str, Case] = {
        "zero-mac": lambda p: sequence(f"pid={p.pid}:time={now()}:{p.next}:mac={'0' * 64}"),
        "no-mac": lambda p: sequence(f"pid={p.pid}:time={now()}:{p.next}"),
        "mac-first": misplaced,
        "upper-mac": lambda p: sequence(re.sub(r"mac=.*", lambda m: "mac=" + m[0][4:].upper(), p.signed(p.next))),
        "altered": altered,
        "neighbour": neighbour,
        "inherited": lambda p: sequence(p.signed(p.next, token=INHERITED)),
        "no-token": lambda p: sequence(p.signed(p.next, token="")),
        "no-time": lambda p: sequence(p.sign(f"pid={p.pid}:{p.next}")),
        "stale": lambda p: sequence(p.signed(p.next, at=now() - WINDOW - 30)),
        "future": lambda p: sequence(p.signed(p.next, at=now() + WINDOW + 30)),
        "huge-time": lambda p: sequence(p.signed(p.next, at=10**30)),
        "older": older,
        "cut-short": lambda p: sequence(p.signed(p.next))[:-20] + ST,
        "query": lambda p: sequence("?"),
        "pid-zero": lambda p: sequence(p.signed(p.next, pid=0)),
        "pid-huge": lambda p: sequence(p.signed(p.next, pid=10**30)),
    }
    outcomes(suite, expect, cases, ignored)


def p3(suite: Suite, expect: Expect) -> None:
    def first(program: str) -> Case:
        return lambda p: sequence(p.signed(resume("next", program)))

    def keys(*pairs: str) -> Case:
        return lambda p: sequence(p.signed(*pairs))

    agent64, flag64, good = b64("gate-agent"), b64("--resume"), resume("next")
    cases: dict[str, Case] = {
        "repeated": keys(good, good),
        "malformed": keys(good, "Later=1"),
        "neither": keys("later=1"),
        "both": keys(good, "clear=1"),
        "clear-two": keys("clear=2"),
        "empty-argv": keys("argv="),
        "relative": first("./gate-agent"),
        "dash": first("-gate-agent"),
        "bad-padding": keys(f"argv={agent64},{flag64},bmV4dA="),
        "not-utf8": keys(f"argv={agent64},{flag64},{b64(b'next' + bytes([0xFF]))}"),
        "control": keys(f"argv={agent64},{flag64},{b64('next' + chr(10) + 'touch PWNED')}"),
        "c1-control": keys(f"argv={agent64},{flag64},{b64('next' + chr(0x9B))}"),
        "relative-cwd": keys(good, f"cwd={b64('project')}"),
        "need": keys(good, "need=later"),
        "shell-id": keys(resume("x; touch PWNED")),
        "option-id": keys(resume("--dangerous")),
    }
    outcomes(suite, expect, cases, rejected)


def nothing(suite: Suite, expect: Expect, cases: dict[str, Case], line: str, secret: str = "") -> None:
    """Each case after a report naming `base`: no start, and the pane's text after the restored line says `line`."""
    with suite.server() as h:
        h.pane("c0", CANARY)
        for name, case in cases.items():
            pane = Pane(h, name)
            need_own_token(pane)
            pane.report(pane.base)
            pane.write(case(pane))
        mark = settled_reboot(h, 0)
        expect.equal("started", h.starts(mark), [])
        for name, tab in zip(cases, h.panes()[1:], strict=True):
            said = h.says(tab).partition("Restored after restart")[2]
            expect.that(line in said, f"{name}: the pane does not say {line!r}")
            expect.that(not secret or secret not in said, f"{name}: the pane shows the report's arguments")


def p4(suite: Suite, expect: Expect) -> None:
    base, shown = resume("next"), "private-option"
    cases: dict[str, Case] = {
        "more": lambda p: sequence(p.signed(f"{base},{b64('--' + shown)}")),
        "more-first": lambda p: sequence(p.signed(base.replace("=", f"={b64('gate-agent')},{b64('--' + shown)},", 1))),
        "other": lambda p: sequence(p.signed(base.replace(b64("--resume"), b64("--" + shown)))),
    }
    nothing(suite, expect, cases, OPTIONS, shown)


def p5(suite: Suite, expect: Expect) -> None:
    nothing(suite, expect, {"cleared": lambda p: sequence(p.signed("clear=1"))}, CLEARED)
    again: dict[str, Case] = {
        "again": lambda p: sequence(p.signed("clear=1")) + sequence(p.signed(p.next)),
    }
    outcomes(suite, expect, again, new)


def p6(suite: Suite, expect: Expect) -> None:
    def gone(p: Pane) -> int:
        """The pid of a process that has just ended."""
        pid = os.posix_spawn("/bin/true", ["true"], {})
        os.waitpid(pid, 0)
        return pid

    def other_program(p: Pane) -> int:
        return Pane(p.rig, p.folder + "-prog", "gate-prog neighbour").pid

    def other_agent(p: Pane) -> int:
        pane = Pane(p.rig, p.folder + "-agent")
        pane.report(resume("theirs"))
        return pane.pid

    owners: dict[str, Callable[[Pane], int]] = {
        "gone": gone,
        "first-process": lambda p: 1,
        "other-program": other_program,
        "other-agent": other_agent,
    }
    with suite.server() as h:
        h.pane("c0", CANARY)
        for name, owner in owners.items():
            pane = Pane(h, name)
            need_own_token(pane)
            pane.report(pane.base)
            other = owner(pane)
            pane.report(pane.next, pid=other)
            pane.report(resume("next", "./gate-agent"), pid=other)
        mark = settled_reboot(h, len(owners) + 1)
        want = [("gate-agent", ignored(name), name) for name in owners]
        want.append(("gate-agent", ("--resume", "theirs"), "other-agent-agent"))
        expect.equal("started", h.starts(mark), sorted(want))


def p7(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        file = h.home / "notes.txt"
        tab = h.shell(h.home)
        # The file is shown by a real `cat` while the agent has the terminal.
        h.type(tab, f"until [ -s {file} ]; do sleep 0.1; done && cat {file} &\r")
        h.run_in(tab, "gate-agent first --unannounced")
        pid = h.alive("first", "--unannounced")[0]
        need(token_of(pid) not in ("", INHERITED), "the pane has no token of its own")
        reports = b""
        for guess in ("", "guessed-token-of-22-characters", INHERITED):
            # The last report counts, so the one that would be believed without its signature comes last.
            for conversation in ("x; touch PWNED", "planted"):
                body = f"pid={pid}:time={now()}:{resume(conversation)}"
                reports += sequence(f"{body}:mac={mac(body, guess)}")
        staged = h.home / "staged"
        staged.write_bytes(reports + b"cat-was-here\n")
        staged.rename(file)
        until(lambda: any("cat-was-here" in row for row in h.text(tab)), "the file shown", 5)
        mark = settled_reboot(h, 1)
        expect.equal("started", h.starts(mark), [("gate-agent", rejected("home"), "home")])
        expect.equal("PWNED files", h.pwned(), [])


def p8(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        panes = [Pane(h, folder) for folder in ("one", "two")]
        side = h.folder / "side-token"
        assert h.owner
        script = f'printf %s "${VARIABLE}" > {side}.new && mv {side}.new {side}; exec sleep 3600'
        h.owner.call(
            3,
            "side_shell_open",
            tab_id=panes[0].tab,
            argv=["/bin/sh", "-c", script],
            cwd=str(h.home),
            rows=10,
            cols=80,
        )
        until(side.exists, "the side shell's token", 10)
        tokens = {"one": panes[0].token, "two": panes[1].token, "side shell": side.read_text()}
        # A report signed in time but with a token of before the reboot, for the agent that comes back.
        need_own_token(panes[0])
        panes[0].report(panes[0].base)
        mark = settled_reboot(h, 2)
        back = {Path(e["cwd"]).name: e["pid"] for e in h.log()[mark:]}
        need({"one", "two"} <= set(back), f"only {sorted(back)} came back")
        tokens["one after the reboot"] = token_of(back["one"])
        tokens["two after the reboot"] = token_of(back["two"])
        for where, token in tokens.items():
            expect.that(re.fullmatch(r"[A-Za-z0-9_-]{22,64}", token), f"{where}: not a token of 22 to 64 characters")
            expect.that(token != INHERITED, f"{where}: the token of the server's own environment")
        expect.equal("different tokens", len(set(tokens.values())), len(tokens))
        body = f"pid={back['one']}:time={now()}:{resume('next')}"
        terminal = Path(os.readlink(f"/proc/{back['one']}/fd/1"))
        terminal.write_bytes(sequence(f"{body}:mac={mac(body, panes[0].token)}"))
        mark = settled_reboot(h, 2)
        started = {folder: argv for _, argv, folder in h.starts(mark)}
        expect.equal("a report signed with the old token", started.get("one"), ignored("one"))


def p9(suite: Suite, expect: Expect) -> None:
    with suite.server(reporting(log="commands_and_output")) as h:
        h.pane("c0", CANARY)
        pane = Pane(h, "work")
        need_own_token(pane)
        secrets = {pane.token.encode()}
        found: set[str] = set()
        stop = threading.Event()

        def scan() -> None:
            while not stop.is_set():
                for path in h.folder.rglob("*"):
                    try:
                        data = path.read_bytes() if path.is_file() and not path.is_symlink() else b""
                    except OSError:
                        continue
                    found.update(str(path.relative_to(h.folder)) for secret in secrets if secret in data)
                for path in Path("/proc").glob("[0-9]*/cmdline"):
                    try:
                        data = path.read_bytes()
                    except OSError:
                        continue
                    found.update("a command line" for secret in secrets if secret in data)
                stop.wait(0.1)

        scanner = threading.Thread(target=scan, daemon=True)
        scanner.start()
        try:
            pane.report(pane.base)
            # A shell that prints its own token, alone and within its whole environment.
            probe = Pane(h, "probe", "gate-prog probe")
            h.quit(probe.tab)
            secrets.add(probe.token.encode())
            h.type(probe.tab, f'echo "${VARIABLE}"; env; echo shown-$((6*7))\r')
            until(lambda: any(row.strip() == "shown-42" for row in h.text(probe.tab)), "the environment", 10)
            logs = h.state / "boltty/logs"
            need(wait(lambda: any(p.is_file() for p in logs.rglob("*")), 5), "the server keeps no log to look into")
            # One full save of the output, then the reboot.
            time.sleep(6)
            settled_reboot(h, 1)
            time.sleep(1)
        finally:
            stop.set()
            scanner.join(5)
        expect.equal("the token is in", sorted(found), [])


def memory(pid: int) -> int:
    """Process `pid`'s resident memory in bytes."""
    line = next(x for x in Path(f"/proc/{pid}/status").read_text().splitlines() if x.startswith("VmRSS:"))
    return int(line.split()[1]) * 1024


def flood(h: Rig, pane: Pane) -> tuple[float, float, float]:
    """A sequence that never ends, 32 MiB and then 96 MiB more: the server's growth in MiB by the first and by the
    second part, and its slowest answer in seconds."""
    slowest, sizes = 0.0, [memory(h.pid)]
    for part in (OPEN + b"pid=1:argv=" + b"A" * (32 << 20), b"A" * (96 << 20)):
        writer = threading.Thread(target=pane.write, args=(part,), daemon=True)
        writer.start()
        while writer.is_alive():
            asked = time.monotonic()
            h.workspace()
            slowest = max(slowest, time.monotonic() - asked)
            time.sleep(0.05)
        time.sleep(1)
        sizes.append(memory(h.pid))
    first, second = ((after - before) / (1 << 20) for before, after in pairwise(sizes))
    return first, second, slowest


def p10(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        # The same panes on the older server, so that both are measured in the same way under the same load.
        h.kill()
        need(suite.old, "P10 compares with --old-server")
        h.program, h.fault = suite.old, None
        h.start()
        h.pane("c0", CANARY)
        usual, _, _ = flood(h, Pane(h, "flood"))
    with suite.server() as h:
        h.pane("c0", CANARY)
        pane = Pane(h, "flood")
        if own_token := pane.token not in ("", INHERITED):
            pane.report(pane.base)
        time.sleep(1)
        first, second, slowest = flood(h, pane)
        # 8 MiB more than the older server: the first part also fills buffers that any output fills once (24 to 26 MiB
        # on 2.6.4, whatever the sequence's length), which says nothing about reports.
        expect.that(first <= usual + FLOOD_MIB, f"32 MiB made it grow by {first:.1f} MiB, the older by {usual:.1f}")
        # Those buffers are full now, so what a longer sequence adds is the sequence itself being kept.
        expect.that(second < FLOOD_MIB, f"96 MiB more made the server grow by {second:.1f} MiB")
        expect.that(slowest < 1, f"the server took {slowest:.1f} s to answer")
        pane.write(ST + b"\r\nafter-the-flood\r\n")
        until(lambda: any("after-the-flood" in row for row in h.text(pane.tab)), "text after the sequence", 5)
        need(own_token, "the pane has no token of its own")
        mark = settled_reboot(h, 1)
        expect.equal("started", h.starts(mark), [("gate-agent", ignored("flood"), "flood")])


def p11(suite: Suite, expect: Expect) -> None:
    sequences = {
        "full-reset": b"\x1bc",
        "soft-reset": b"\x1b[!p",
        "alternate-screen": b"\x1b[?1049h\x1b[?1049l",
        "erase": b"\x1b[2J\x1b[3J",
        "prompt-mark": b"\x1b]133;D;0\x07\x1b]133;A\x07",
    }
    cases: dict[str, Case] = {name: lambda _, data=data: data for name, data in sequences.items()}
    outcomes(suite, expect, cases, ignored, hold=QUIT_FOR)


def p12(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        kept, changed = Pane(h, "kept"), Pane(h, "changed")
        for pane in (kept, changed):
            need_own_token(pane)
            pane.report(pane.base)
        h.settle()
        assert h.owner
        staged = h.program.with_name(f".staged-{h.pid}")
        shutil.copy2(h.program, staged)
        os.replace(staged, h.program)
        need(h.owner.call(3, "update_server").get("updating") is True, "the server took no update")
        time.sleep(3)
        h.owner = Conn(h.sock)
        h.owner.call(3, "auth", token=Path(str(h.sock) + ".owner").read_text().strip())
        h.pid = int(h.owner.call(3, "hello")["server_pid"])
        changed.report(changed.next)
        mark = settled_reboot(h, 2)
        want = [("gate-agent", new("changed"), "changed"), ("gate-agent", ignored("kept"), "kept")]
        expect.equal("started", h.starts(mark), sorted(want))


def p13(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        pane = Pane(h, "quiet")
        need_own_token(pane)
        pane.report(pane.base)
        for turn in ("first", "second"):
            mark = settled_reboot(h, 1)
            expect.equal(f"{turn} reboot: started", h.starts(mark), [("gate-agent", ignored("quiet"), "quiet")])


def p14(suite: Suite, expect: Expect) -> None:
    more = ["a"] * 61
    command = " ".join([RESUME_OWN, *more])
    with suite.server(settings(agents=[{**agent(), "resume_conversation_command": command}])) as h:
        h.pane("c0", CANARY)
        pane = Pane(h, "many")
        need_own_token(pane)
        words = ["gate-agent", *new("many"), *more]
        need(len(words) == 64, "the gate's own 64 arguments")
        pane.report("argv=" + ",".join(b64(word) for word in words))
        mark = settled_reboot(h, 1)
        expect.equal("started", h.starts(mark), [("gate-agent", (*new("many"), *more), "many")])


def p15(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        folders = {name: h.home / name for name in ("vanishing", "elsewhere", "spoofed")}
        for folder in folders.values():
            folder.mkdir()
        gone, moved, silent = (Pane(h, name) for name in ("gone", "moved", "silent"))
        need_own_token(gone)
        gone.report(gone.next, f"cwd={b64(str(folders['vanishing']))}")
        moved.report(moved.next, f"cwd={b64(str(folders['elsewhere']))}")
        silent.report(silent.next)
        silent.write(f"\x1b]7;file://{folders['spoofed']}\x07".encode())
        h.settle()
        folders["vanishing"].rmdir()
        mark = settled_reboot(h, 2)
        expect.equal(
            "started",
            h.starts(mark),
            [("gate-agent", new("moved"), "elsewhere"), ("gate-agent", new("silent"), "silent")],
        )
        said = h.says(h.panes()[1]).partition("Restored after restart")[2]
        expect.that(GONE in said, f"the pane does not say {GONE!r}")
        expect.that("vanishing" not in said, "the pane shows the reported folder")


def p16(suite: Suite, expect: Expect) -> None:
    def good(p: Pane) -> str:
        return resume(f"told-{p.folder}")

    def told(p: Pane) -> bytes:
        return sequence(p.signed(good(p)))

    def forged(p: Pane) -> bytes:
        return sequence(f"pid={p.pid}:time={now()}:{good(p)}:mac={'0' * 64}")

    # What each agent reports before its session file is written and after it, and what then starts: "told" or "filed"
    # for the conversation that source names, else the line of a pane where nothing does.
    cases: dict[str, tuple[Case | None, Case | None, str]] = {
        "file-alone": (None, None, "filed"),
        "report-last": (None, told, "told"),
        "file-last": (told, None, "told"),
        "forged": (None, forged, "filed"),
        "refused": (told, lambda p: sequence(p.signed(good(p), good(p))), "filed"),
        "cleared": (told, lambda p: sequence(p.signed("clear=1")), CLEARED),
        "options": (None, lambda p: sequence(p.signed(f"{good(p)},{b64('--more')}")), OPTIONS),
    }
    shared: dict[str, Case | None] = {
        "shared-report": lambda p: sequence(p.signed(resume("shared"))),
        "shared-file": None,
    }
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        h.sessions.mkdir(mode=0o700, parents=True)

        def prepare(name: str, before: Case | None, filed: str, after: Case | None) -> None:
            pane = Pane(h, name, f"gate-agent --resume typed-{name} --unannounced")
            need_own_token(pane)
            if before:
                pane.write(before(pane))
                # Read before the file exists, so that the file is the later of the two.
                time.sleep(0.5)
            (h.sessions / f"{pane.pid}.json").write_text(json.dumps({SESSION_FIELD: filed}), encoding="utf-8")
            if after:
                pane.write(after(pane))

        for name, (before, after, _) in cases.items():
            prepare(name, before, f"filed-{name}", after)
        for name, after in shared.items():
            prepare(name, None, "shared" if after is None else "filed-other", after)
        time.sleep(REREAD)
        starting = [name for name, (_, _, want) in cases.items() if want in ("told", "filed")]
        mark = settled_reboot(h, len(starting) + 1)
        started = h.starts(mark)
        expect.equal(
            "started",
            [start for start in started if start[2] not in shared],
            sorted(("gate-agent", ("--resume", f"{cases[name][2]}-{name}"), name) for name in starting),
        )
        both = [argv for _, argv, folder in started if folder in shared]
        expect.equal("starts of the shared conversation", both, [("--resume", "shared")])
        for name, tab in zip(cases, h.panes()[1:], strict=False):
            if name not in starting:
                line = cases[name][2]
                said = h.says(tab).partition("Restored after restart")[2]
                expect.that(line in said, f"{name}: the pane does not say {line!r}")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "P1": ("accepted", p1),
    "P2": ("ignored", p2),
    "P3": ("rejected", p3),
    "P4": ("other-options", p4),
    "P5": ("clear", p5),
    "P6": ("whose-report", p6),
    "P7": ("cat-of-a-file", p7),
    "P8": ("tokens", p8),
    "P9": ("token-kept-private", p9),
    "P10": ("never-ending", p10),
    "P11": ("other-sequences", p11),
    "P12": ("update-keeps-token", p12),
    "P13": ("two-reboots", p13),
    "P14": ("sixty-four-arguments", p14),
    "P15": ("reported-folder", p15),
    "P16": ("sources-disagree", p16),
}
# Each planted fault (BOLTTY_CONTROL_FAULT on the server) and the checks it must fail; every other check passes.
FAULTS: dict[str, list[str]] = {
    "report-limit-too-low": ["P1", "P14"],
    "report-needs-one-read": ["P1"],
    "report-unsigned": ["P2", "P7", "P8", "P16"],
    "report-time-unchecked": ["P2"],
    "older-report-wins": ["P2"],
    "refused-report-ignored": ["P3", "P16"],
    "conversation-unchecked": ["P3"],
    "report-options-dropped": ["P3", "P4", "P14", "P16"],
    "clear-ignored": ["P5", "P16"],
    "report-from-any-process": ["P6"],
    "token-shared": ["P2", "P8"],
    # Every check that starts an agent wants the pane to have a token of its own (P10 runs an old server).
    "token-inherited": [f"P{n}" for n in range(1, 17) if n != 10],
    "token-saved": ["P9"],
    "report-buffer-unbounded": ["P10"],
    "record-lost-on-reset": ["P11"],
    "prompt-mark-ends-agent": ["P11"],
    "refused-report-clears-all": ["P6"],
    "report-folder-ignored": ["P15"],
    "token-lost-on-update": ["P12"],
    "conversation-lost-on-second-restart": ["P13"],
    "file-before-report": ["P16"],
    "file-after-clear": ["P16"],
    "conversation-in-every-pane": ["P16"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--old-server", help="a boltty-server from before this feature (P10)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--jobs", type=int, default=5, help="checks run at once, each with its own server")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    if "P10" in wanted and not arguments.old_server:
        parser.error("P10 compares with --old-server")
    wrong = [body[:40] for body, published in SPEC_EXAMPLES if mac(body, SPEC_TOKEN) != published]
    need(not wrong, f"the gate signs otherwise than the specification: {wrong}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    suite = Suite(Path(arguments.server).resolve(), None, arguments.fault, arguments.keep, False)
    suite.old = Path(arguments.old_server).resolve() if arguments.old_server else None
    with ThreadPoolExecutor(arguments.jobs) as pool:
        for number in wanted:
            pool.submit(suite.run, number, *CHECKS[number])
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
