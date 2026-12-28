#!/usr/bin/env python3
"""Kept output gate: a pane's shell keeps the newest 1 MiB of its output in the session server, other commands 8 MiB.

Usage: gate_kept_output.py --server PROGRAM [--old-server PROGRAM] [--fault NAME] [--only KO1,KO2] [--jobs N] [--keep]

Each check has a private session server (gate_restore_agents.Suite: its own HOME, XDG folders and socket). A pane's
output is N letters printed by one command line, so the numbers are exact: what is kept is the difference between
get_output's `total_bytes` and the first offset it still has, which it names when asked for offset 0.

  KO1  shell-1-mib       a tab's shell prints 3,000,000 letters: offset 0 is refused with output_evicted for the owner and
                         for an agent, and 1,048,576 bytes are kept for both; the byte before is refused, the first kept
                         one is read
  KO2  run-8-mib         a program started with `run` prints 3,000,000 letters: all are kept, from offset 0, for both
  KO3  update-trims      a server of --old-server with a shell that printed 3,000,000 letters (all kept) is updated to
                         this one: 1,048,576 bytes are kept, `total_bytes` goes on from where it was, the shell answers
  KO4  update-back       this server is updated to --old-server: the same 1,048,576 bytes can be read, the shell answers
  KO5  keyring-awaited   the keyring silent: the shell's 3,000,000 letters and a stored sign-in's token after them are all
                         kept, and an agent gets secrets_pending. The keyring answers: within 30 s an agent reads,
                         1,048,576 bytes are kept, and the token is not in what it reads but as many stars are
  KO6  memory-back       the keyring silent, five shells print 8,000,000 letters each: when it answers, the memory of
                         its large buffers falls by at least 20 MiB within 60 s (each goes from 8,000,000 bytes raw to
                         1 MiB raw and 1 MiB masked, 5.6 MiB less: 28 MiB in all). Not the whole server's memory: the
                         masked output goes out as events then, and the last 1,024 of them, up to 60 MiB, are kept
  KO7  too-much-waited   the keyring silent, a shell prints 9,000,000 letters: when it answers an agent gets
                         masking_unavailable ("... printed more than 8 MiB while Boltty waited ..."), as before, and 1,048,576 bytes are kept for the owner

KO3 and KO4 run only with --old-server, a boltty-server from before the change that can be updated (2.7.1).

Planted faults (BOLTTY_CONTROL_FAULT on the server), and the checks each must fail:
  shell-output-whole         a shell's output is kept as any other's         KO1 KO3 KO5 KO6 KO7
  run-output-cut             every command's is cut                          KO2
  shell-forgotten-on-update  an update forgets that it is a shell            KO3
  shell-output-cut-early     the cut does not wait for the masked copy       KO5
  kept-memory-held           the memory is not given back                    KO6

Prints "PASS KOn name" or "FAIL KOn name: why" per check, then "gate-kept-output: PASS" (exit 0) or
"gate-kept-output: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
import tempfile
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE))
import gate_restore_agents as agents
from gate_handover import error_of, raw_call
from gate_processes import end_processes_under
from gate_restore_agents import Rig
from pane_gate_kit import Conn, Expect, need, take_lock, wait
from private_keyring import Keyring

GATE = "gate-kept-output"
LETTERS = 3_000_000
SHELL_KEEPS = 1_048_576
MANY, SHELLS, FALL = 8_000_000, 5, 20 << 20
TOKEN = "kst-" + "4e1b9c70" * 5


def printing(letters: int) -> str:
    """A command line that prints `letters` letters and a line's end."""
    return f"head -c {letters} /dev/zero | tr '\\0' a; echo"


class Pane:
    """A tab, the command in it and a connection of the owner and of an agent."""

    def __init__(self, h: Rig, argv: list[str]) -> None:
        self.h = h
        assert h.owner
        self.tab = h.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
        self.command = h.owner.call(1, "run", tab_id=self.tab, argv=argv, cwd=str(h.home))["command_id"]

    def read(self, owner: bool, offset: int, limit: int = 1) -> dict[str, Any]:
        """The reply to get_output, whatever it says."""
        conn = self.h.owner
        if not owner:
            conn = Conn(self.h.sock)
            conn.call(4, "hello", client_name="gate-reader")
        assert conn
        args = {"tab_id": self.tab, "command_id": self.command, "offset": offset, "limit": limit, "encoding": "utf8"}
        return raw_call(conn, 1, "get_output", **args)

    def first(self, owner: bool) -> int:
        """The first offset still kept: 0, or the one the refusal names."""
        reply = self.read(owner, 0)
        error = error_of(reply)
        if not error:
            return 0
        found = (
            re.fullmatch(r"earliest available offset: (\d+)", str(error[1])) if error[0] == "output_evicted" else None
        )
        return int(need(found, f"get_output from 0 as {'the owner' if owner else 'an agent'}: {error}")[1])

    def total(self, owner: bool) -> int:
        reply = self.read(owner, self.first(owner))
        total = reply.get("result", reply).get("total_bytes")
        need(total is not None, f"no total_bytes in {str(reply)[:200]}")
        return int(total)

    def kept(self, owner: bool) -> int:
        return self.total(owner) - self.first(owner)


def shell_pane(h: Rig, line: str) -> Pane:
    """A tab with the user's shell in which `line` has run."""
    assert h.owner
    pane = Pane(h, h.owner.call(3, "shell_defaults")["argv"])
    h.live(pane.tab)
    h.type(pane.tab, line + "\r")
    h.live(pane.tab, 60)
    time.sleep(0.5)
    return pane


def update_to(h: Rig, program: Path) -> None:
    """The program at the server's path replaced by `program`, as a package does it, and the server told to update."""
    staged = h.program.with_name(".staged")
    shutil.copy2(program, staged)
    os.replace(staged, h.program)
    assert h.owner
    reply = h.owner.call(3, "update_server")
    need(reply.get("updating") is True, f"update_server: {reply}")
    time.sleep(3)
    h.owner = Conn(h.sock)
    h.owner.call(3, "auth", token=Path(str(h.sock) + ".owner").read_text().strip())
    h.pid = int(h.owner.call(3, "hello")["server_pid"])


class Suite(agents.Suite):
    def program(self, source: Path) -> Path:
        """A copy of `source` of the check's own, since an update replaces it."""
        folder = Path(tempfile.mkdtemp(prefix="program-", dir=self.work))
        return Path(shutil.copy2(source, folder / "boltty-server"))

    @contextmanager
    def server_of(self, source: Path, config: dict[str, Any] | None = None) -> Iterator[Rig]:
        with self.server(config) as h:
            h.kill()
            h.program = self.program(source)
            yield h.start()

    def verdict(self, gate: str) -> int:
        end_processes_under([self.work])
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        failed = sorted(number for number, passed in self.results.items() if not passed)
        passed = "PASS" if self.results else "nothing decided"
        print(f"{gate}: " + (f"FAIL {' '.join(failed)}" if failed else passed))
        return 1 if failed else 0


@contextmanager
def silent_keyring(suite: Suite) -> Iterator[tuple[Rig, Keyring]]:
    """A server that starts while its keyring, which holds a sign-in, does not answer."""
    with tempfile.TemporaryDirectory(prefix="ko-") as folder:
        keyring = Keyring(Path(folder) / "keyring", "open", {"chatgpt": json.dumps({"access_token": TOKEN})})
        try:
            with suite.server(None, {"DBUS_SESSION_BUS_ADDRESS": keyring.address}) as h:
                keyring.sleep()
                h.reboot()
                yield h, keyring
        finally:
            keyring.close()


def ko1(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        pane = shell_pane(h, printing(LETTERS))
        for owner, who in ((True, "the owner"), (False, "an agent")):
            first = pane.first(owner)
            expect.that(pane.total(owner) >= LETTERS, f"{who}: total_bytes {pane.total(owner)}")
            expect.equal(f"{who}: bytes kept", pane.kept(owner), SHELL_KEEPS)
            expect.equal(
                f"{who}: the byte before", (error_of(pane.read(owner, first - 1)) or [None])[0], "output_evicted"
            )
            expect.equal(f"{who}: the first kept byte", error_of(pane.read(owner, first)), None)


def ko2(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        pane = Pane(h, ["/bin/sh", "-c", f"{printing(LETTERS)}; exec sleep 600"])
        wait(lambda: pane.total(True) >= LETTERS, 60)
        for owner, who in ((True, "the owner"), (False, "an agent")):
            expect.equal(f"{who}: the first offset", pane.first(owner), 0)
            expect.that(pane.total(owner) >= LETTERS, f"{who}: total_bytes {pane.total(owner)}")


def ko3(suite: Suite, expect: Expect) -> None:
    assert suite.old
    with suite.server_of(suite.old) as h:
        pane = shell_pane(h, printing(LETTERS))
        before = pane.total(True)
        expect.equal("the old server: the first offset", pane.first(True), 0)
        update_to(h, suite.server_program)
        expect.equal("bytes kept after the update", (pane.kept(True), pane.kept(False)), (SHELL_KEEPS, SHELL_KEEPS))
        expect.that(pane.total(True) >= before, f"total_bytes {pane.total(True)} after {before}")
        h.live(pane.tab)


def ko4(suite: Suite, expect: Expect) -> None:
    assert suite.old
    with suite.server_of(suite.server_program) as h:
        pane = shell_pane(h, printing(LETTERS))
        first = pane.first(True)
        update_to(h, suite.old)
        expect.equal("the first offset after the update", pane.first(True), first)
        expect.equal("the first kept byte", error_of(pane.read(True, first)), None)
        h.live(pane.tab)


def ko5(suite: Suite, expect: Expect) -> None:
    with silent_keyring(suite) as (h, keyring):
        pane = shell_pane(h, f"{printing(LETTERS)}; printf 'key %s end\\n' '{TOKEN}'")
        expect.equal("the first offset while the keyring is awaited", pane.first(True), 0)
        expect.equal("an agent meanwhile", (error_of(pane.read(False, 0)) or [None])[0], "secrets_pending")
        keyring.wake()
        need(
            wait(lambda: (error_of(pane.read(False, 0)) or [""])[0] in ("", "output_evicted"), 30),
            f"an agent 30 s after the keyring answered: {error_of(pane.read(False, 0))}",
        )
        expect.equal("bytes kept", (pane.kept(True), pane.kept(False)), (SHELL_KEEPS, SHELL_KEEPS))
        reply = pane.read(False, pane.total(False) - 2000, 2000)
        said = str(reply.get("result", reply).get("data"))
        expect.that(TOKEN not in said, "an agent reads the stored sign-in's token")
        expect.that(f"key {'*' * len(TOKEN)} end" in said, f"the masked token is not there: {said[-300:]!r}")


def resident(pid: int) -> int:
    status = Path(f"/proc/{pid}/status").read_text()
    return int(need(re.search(r"^VmRSS:\s+(\d+) kB$", status, re.MULTILINE), "no VmRSS")[1]) * 1024


def buffers(pid: int) -> int:
    """The resident memory of the process's large buffers: private memory without a name that is no heap of the
    allocator, whose own begin at a multiple of 64 MiB."""
    total, counted = 0, False
    for line in Path(f"/proc/{pid}/smaps").read_text().splitlines():
        if mapping := re.match(r"([0-9a-f]+)-[0-9a-f]+ \S+ \S+ \S+ (\d+)(.*)", line):
            named = mapping[2] != "0" or mapping[3].strip()
            counted = not named and int(mapping[1], 16) % (64 << 20) != 0
        elif counted and line.startswith("Rss:"):
            total += int(line.split()[1]) * 1024
    return total


def ko6(suite: Suite, expect: Expect) -> None:
    with silent_keyring(suite) as (h, keyring):
        panes = [shell_pane(h, printing(MANY)) for _ in range(SHELLS)]
        expect.equal("kept while awaited", [pane.first(True) for pane in panes], [0] * SHELLS)
        time.sleep(2)
        before = buffers(h.pid)
        keyring.wake()
        wait(lambda: before - buffers(h.pid) >= FALL, 60, 0.5)
        fell = before - buffers(h.pid)
        expect.that(
            fell >= FALL, f"the buffers' {before >> 20} MiB fell by {fell / (1 << 20):.1f} MiB, want {FALL >> 20}"
        )


def ko7(suite: Suite, expect: Expect) -> None:
    with silent_keyring(suite) as (h, keyring):
        pane = shell_pane(h, printing(9_000_000))
        keyring.wake()
        wait(lambda: (error_of(pane.read(False, 0)) or [""])[0] != "secrets_pending", 30)
        error = error_of(pane.read(False, 0))
        said = (
            error is not None
            and error[0] == "masking_unavailable"
            and "printed more than 8 MiB while Boltty waited" in error[1]
        )
        expect.that(said, f"an agent gets {error}")
        expect.equal("bytes kept for the owner", pane.kept(True), SHELL_KEEPS)


Checks = dict[str, tuple[str, Callable[[Suite, Expect], None]]]
CHECKS: Checks = {
    "KO1": ("shell-1-mib", ko1),
    "KO2": ("run-8-mib", ko2),
    "KO3": ("update-trims", ko3),
    "KO4": ("update-back", ko4),
    "KO5": ("keyring-awaited", ko5),
    "KO6": ("memory-back", ko6),
    "KO7": ("too-much-waited", ko7),
}
NEED_OLD = ("KO3", "KO4")
FAULTS = {
    "shell-output-whole": ("KO1", "KO3", "KO5", "KO6", "KO7"),
    "run-output-cut": ("KO2",),
    "shell-forgotten-on-update": ("KO3",),
    "shell-output-cut-early": ("KO5",),
    "kept-memory-held": ("KO6",),
}


def run_gate(
    gate: str, script: str, checks: Checks, need_old: tuple[str, ...], faults: dict[str, tuple[str, ...]]
) -> int:
    """The command line, the checks asked for and the verdict; `need_old` names those that need --old-server."""
    parser = argparse.ArgumentParser(prog=Path(script).name)
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--old-server", help=f"a boltty-server from before the change ({', '.join(need_old)})")
    parser.add_argument("--fault", choices=faults)
    parser.add_argument("--only", default="", help="comma-separated check numbers")
    parser.add_argument("--jobs", type=int, default=3, help="checks run at once, each with its own server")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    asked = [number for number in args.only.split(",") if number]
    if unknown := [number for number in asked if number not in checks]:
        parser.error(f"unknown checks: {', '.join(unknown)}")
    if not args.old_server and set(asked) & set(need_old):
        parser.error(f"--old-server is missing for {', '.join(need_old)}")
    wanted = asked or [number for number in checks if number not in need_old or args.old_server]
    take_lock(Path(script).resolve(), sys.argv[1:])
    suite = Suite(Path(args.server).resolve(), None, args.fault, args.keep, False)
    suite.old = Path(args.old_server).resolve() if args.old_server else None
    with ThreadPoolExecutor(args.jobs) as pool:
        for number in wanted:
            pool.submit(suite.run, number, *checks[number])
    return suite.verdict(gate)


if __name__ == "__main__":
    sys.exit(run_gate(GATE, __file__, CHECKS, NEED_OLD, FAULTS))
