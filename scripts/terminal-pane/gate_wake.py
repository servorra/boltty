#!/usr/bin/env python3
"""A pane goes on working after the computer slept: keys reach its shell and what the shell prints is drawn.

Usage: gate_wake.py [--app WINDOW] [--fault NAME] [--only S1,S2] [--keep]

A sleeping computer stops every process and interrupts the calls they wait in. SIGSTOP and SIGCONT do the same to one
process, so each check uses them on a window of its own (private server, HOME and display) whose pane stands idle at its
prompt: the window's request for the pane's next change is then under way. After SIGCONT a command is typed that makes a
file and prints a bar of one colour.

Checks (expected values fixed before the build): the file exists and the bar is drawn within 2 s of Enter, and the
window shows no notice about a failed reply.
  S1  the window's process stopped for 1 s
  S2  the server's process stopped for 1 s
  S3  both stopped for 1 s
  S4  both stopped for 36 s, longer than the 30 s that request may wait and the 2 s it is given beyond them
  S5  both stopped for 1 s, three times, 0.3 s apart
  S6  the window's process stopped for 12 s
  S7  both stopped for 12 s
The command line holds connections of its own. With it and its server stopped for 1 s, and for 12 s:
  S8  `boltty-cli run` of a command that is still running: exit 0 and the command's output
  S9  `boltty-cli attach`, idle at the prompt: it goes on, and what is typed next is answered on its screen within 2.5 s

A bar of another colour, printed before the stop, must be drawn as well: it shows that the check can see one.

Planted faults: pane-link-stays-lost (an interrupted read ends a connection, and a pane makes no new one) must fail every
check but S2 and S9: the server alone does not interrupt the window's read. client-read-gives-up (an interrupted read ends
a connection) must fail S8 alone, since panes and an attached terminal connect again. No fault fails S9; version 2.6.6
does, where the attached terminal ends with "[lost the session server]".

Prints "PASS Sn name" or "FAIL Sn name: why" per check, then "gate-wake: PASS" (exit 0) or "gate-wake: FAIL Sn ..."
(exit 1).
"""

from __future__ import annotations

import argparse
import os
import signal
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
for _folder in (HERE.parent / "window-chrome", HERE.parent / "side-tabs", HERE.parent / "sessions", HERE.parent, HERE):
    sys.path.insert(0, str(_folder))
import pane_gate_kit as kit
from gate_restore import Server
from gate_sessions_p2b import Attached
from pane_gate_kit import Expect, PaneWindow, Suite, need, wait

GATE = "gate-wake"
BEFORE, AFTER = (20, 160, 230), (230, 40, 170)
DRAWN_SECONDS = 2.0
BAR_PIXELS = 2000
FAULTS = {
    "pane-link-stays-lost": ["S1", "S3", "S4", "S5", "S6", "S7", "S8"],
    "client-read-gives-up": ["S8"],
}


def script(name: str, colour: tuple[int, int, int]) -> str:
    red, green, blue = colour
    return f"touch ~/{name}\nprintf '\\033[48;2;{red};{green};{blue}m%60s\\033[0m\\n' ''\n"


def drawn(win: PaneWindow, colour: tuple[int, int, int]) -> int:
    """How many pixels of the window have `colour`, each channel within 6."""
    return int((np.abs(win.shot("now") - np.array(colour)) <= 6).all(axis=2).sum())


def asleep(names: str, seconds: float, times: int = 1) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        files = {"before.sh": script("made-before", BEFORE), "after.sh": script("made-after", AFTER)}
        with suite.window({"restore_layout": False}, files=files) as win:
            win.type_lines("sh ~/before.sh\n")
            need(wait(lambda: drawn(win, BEFORE) >= BAR_PIXELS, 10), "the first bar is drawn")
            need(wait(win.at_prompt, 10), "the pane is back at its prompt")
            time.sleep(2)
            pids = {"window": win.process.pid, "server": int(win.server)}
            stopped = [pids[name] for name in names.split()]
            for turn in range(times):
                if turn:
                    time.sleep(0.3)
                for pid in stopped:
                    os.kill(pid, signal.SIGSTOP)
                time.sleep(seconds)
                for pid in stopped:
                    os.kill(pid, signal.SIGCONT)
            time.sleep(1)
            win.type_lines("sh ~/after.sh")
            win.key("Return")
            entered = time.monotonic()
            made = wait((win.home / "made-after").exists, 10)
            expect.that(made, "the command did not run within 10 s")
            seen = wait(lambda: drawn(win, AFTER) >= BAR_PIXELS, 8)
            took = time.monotonic() - entered
            expect.that(seen, f"its output is not drawn {took:.0f} s later")
            expect.that(not seen or took <= DRAWN_SECONDS, f"its output was drawn after {took:.1f} s")
            notice = win.notice()
            expect.that("Reply" not in notice and "waiting for" not in notice, f"the window says {notice!r}")

    return check


def frozen(pids: list[int], seconds: float) -> None:
    for pid in pids:
        os.kill(pid, signal.SIGSTOP)
    time.sleep(seconds)
    for pid in pids:
        os.kill(pid, signal.SIGCONT)


@contextmanager
def command_line(suite: Suite) -> Iterator[tuple[Server, Path]]:
    """A private server at the default place below its own runtime folder, and the boltty-cli that finds it there."""
    folder = suite.folder()
    folder.chmod(0o700)
    server = Server(suite.app.with_name("boltty-server"), folder, suite.fault, {}, default_socket=True)
    server.sock.parent.mkdir(mode=0o700)
    server.sock.parent.chmod(0o700)
    try:
        yield server.start(), suite.app.with_name("boltty-cli")
    finally:
        if server.pid:
            server.close()


def run_goes_on(suite: Suite, expect: Expect) -> None:
    with command_line(suite) as (server, cli):
        for seconds in (1, 12):
            words = [
                str(cli),
                "run",
                f"job-{seconds}",
                "--new",
                "--",
                "sh",
                "-c",
                f"sleep {seconds + 3}; echo to-the-end",
            ]
            client = subprocess.Popen(
                words, env=server.env(), cwd=server.home, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
            )
            time.sleep(1)
            need(client.poll() is None, f"the run ended before the stop: {client.returncode}")
            frozen([client.pid, server.pid], seconds)
            try:
                out, err = client.communicate(timeout=15)
            except subprocess.TimeoutExpired:
                client.kill()
                out, err = client.communicate()
                err += " (still waiting after 15 s)"
            got = (client.returncode, out.strip())
            expect.that(got == (0, "to-the-end"), f"{seconds} s: exit and output {got}, {err.strip()[-160:]!r}")


def attached_goes_on(suite: Suite, expect: Expect) -> None:
    with command_line(suite) as (server, cli):
        made = [str(cli), "new", "-d", "-s", "work"]
        subprocess.run(made, env=server.env(), cwd=server.home, check=True, capture_output=True, timeout=20)
        for seconds in (1, 12):
            terminal = Attached(cli, ["attach", "work"], server.env())
            try:
                terminal.write(f"echo before-{seconds}-$((40+2))\r")
                need(terminal.shows(f"before-{seconds}-42", 10), "the attached terminal shows its shell")
                time.sleep(2)
                frozen([terminal.process.pid, server.pid], seconds)
                time.sleep(0.5)
                left = terminal.process.poll()
                if not expect.that(left is None, f"{seconds} s: it left with exit {left}: {terminal.text()[-80:]!r}"):
                    continue
                terminal.write(f"echo after-{seconds}-$((40+2))\r")
                expect.that(terminal.shows(f"after-{seconds}-42", 2.5), f"{seconds} s: no answer on its screen")
            finally:
                terminal.close()


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "S4": ("both-for-36-s", asleep("window server", 36)),
    "S6": ("window-for-12-s", asleep("window", 12)),
    "S7": ("both-for-12-s", asleep("window server", 12)),
    "S1": ("window", asleep("window", 1)),
    "S2": ("server", asleep("server", 1)),
    "S3": ("both", asleep("window server", 1)),
    "S8": ("run-of-the-command-line", run_goes_on),
    "S9": ("attached-terminal", attached_goes_on),
    "S5": ("both-three-times", asleep("window server", 1, 3)),
}


class SleepSuite(Suite):
    """The kit's runner; its folders are made one at a time so that checks may run at once."""

    def folder(self) -> Path:
        path = self.work / f"w{time.monotonic_ns()}"
        path.mkdir()
        return path


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN", "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    kit.take_lock(Path(__file__).resolve(), sys.argv[1:])
    suite = SleepSuite(Path(arguments.app).resolve(), arguments.fault, arguments.keep, "wk")
    # At most two windows at a time beside other gates' windows.
    with ThreadPoolExecutor(2) as pool:
        for number in sorted(wanted, key=list(CHECKS).index):
            pool.submit(suite.run, number, *CHECKS[number])
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
