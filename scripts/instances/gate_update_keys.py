#!/usr/bin/env python3
"""Gate: no key is lost, doubled or put out of order while a session server is replaced (T1 to T3).

Usage:
  gate_update_keys.py [--app WINDOW] [--bin DIR] [--only T1,T3] [--fault NAME] [--keep]

Each check types numbered words without a pause into a pane whose program records every byte it reads. Meanwhile the
server is asked for 20 updates to a fresh copy of its own build, then for 10 that are refused (the new program fails its
check) and 10 that are called off (the new program passes its check and is gone when it is to be started, so the server
has given its terminals away and takes them back). Every check runs inside a private sandbox and never touches the
user's own server.

Checks, expected results fixed before the build: the program reads exactly what was typed, every word once and in order;
an update ends with the same server process running the new file, a refused or called off one with the old file.
  T1  send      words sent one after another with `boltty-cli send`, each of which exits 0
  T2  attached  words typed into a terminal attached with `boltty-cli attach`, which stays attached
  T3  window    words typed into a window with the keyboard

Planted faults (BOLTTY_CONTROL_FAULT), each failing T1, T2 and T3:
  input-refused-in-update  input that comes while the server is replaced is refused, and its keys are lost
  input-answer-cut         input that was carried out gets no answer before the server is replaced, so it comes twice
  input-door-stays-shut    after a refused or called off update nothing can be typed

Prints "PASS Tn name" or "FAIL Tn name: why" per check, then "gate-update-keys: PASS" (exit 0) or
"gate-update-keys: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import sys
import threading
import time
from collections import Counter
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
for _folder in (HERE.parent / "window-chrome", HERE.parent / "side-tabs", HERE.parent / "sessions", HERE.parent, HERE):
    sys.path.insert(0, str(_folder))

import instance_kit as kit
import pane_gate_kit
from gate_attach_update import RECORDER, Rig, stays
from gate_runs_handover import install
from instance_kit import Bins, Fail, RpcConn, Sandbox, until

GATE = "gate-update-keys"
TIMES = {"update": 20, "refused": 10, "called off": 10}
WORD = 5
REFUSED = "#!/bin/sh\nexit 1\n"
# Passes the check as the real build does, and is gone before the server starts it.
VANISHES = """#!/bin/sh
case "$*" in
*--check-state*)
    "{real}" "$@"
    status=$?
    rm -f "$0"
    exit $status
    ;;
esac
exec "{real}" "$@"
"""


def image(pid: int) -> int:
    """The inode of the program file process `pid` runs; while a process changes its program there is none to read."""
    end = time.monotonic() + 2
    while True:
        try:
            return Path(f"/proc/{pid}/exe").stat().st_ino
        except FileNotFoundError:
            if time.monotonic() > end:
                raise
            time.sleep(0.001)


class Target:
    """The server under test: its socket, the program file it was started from and a build to put there."""

    def __init__(self, sock: Path, program: Path, build: Path) -> None:
        self.sock, self.program, self.build = sock, program, build
        self.pid = self.hello()

    def hello(self) -> int:
        with RpcConn.connect_owner(self.sock, 5) as conn:
            return int(conn.call(3, "hello")["server_pid"])

    def answers(self) -> bool:
        try:
            return self.hello() == self.pid
        except (OSError, ValueError, Fail):
            return False

    def ask(self, kind: str) -> None:
        """One update of `kind`, and the server as it must be afterwards."""
        before = image(self.pid)
        script = {"refused": REFUSED, "called off": VANISHES.format(real=self.build)}.get(kind, self.build)
        install(self.program, script)
        with RpcConn.connect_owner(self.sock, 15) as conn:
            reply = conn.raw_call(3, "update_server")
        if kind == "refused":
            error = reply.get("error") or {}
            if error.get("code") != "update_refused" or not str(error.get("message")).endswith("Nothing changed."):
                raise Fail(f"{kind}: the server answered {reply}")
        elif (reply.get("result") or {}).get("updating") is not True:
            raise Fail(f"{kind}: the server answered {reply}")
        if kind == "update":
            until(lambda: image(self.pid) != before, "the new build does not run", 5)
        elif kind == "called off":
            until(lambda: not self.program.exists(), "the planted program is still there", 5)
        until(self.answers, f"{kind}: the server does not answer", 5)
        if kind != "update":
            if image(self.pid) != before:
                raise Fail(f"{kind}: the server runs another program")
            if self.program.exists():
                self.program.unlink()
            shutil.copy2(self.build, self.program)


def through_updates(target: Target, type_word: Callable[[bytes], None], recorded: Callable[[], bytes]) -> None:
    """Types words until every update was asked for, then compares what the program read with what was typed."""
    typed: list[bytes] = []
    marks: dict[str, tuple[int, int]] = {}
    troubles: list[str] = []
    done = threading.Event()

    def type_on() -> None:
        while not done.is_set() and len(troubles) < 5:
            word = f"{len(typed):04d};".encode()
            typed.append(word)
            try:
                type_word(word)
            except Fail as trouble:
                troubles.append(f"word {word.decode()} {trouble}")

    typist = threading.Thread(target=type_on, daemon=True)
    typist.start()
    try:
        time.sleep(0.3)
        for kind, times in TIMES.items():
            first = len(typed)
            for turn in range(times):
                # Not in step with anything the server does on a clock.
                time.sleep(0.11 + 0.017 * (turn % 9))
                target.ask(kind)
            marks[kind] = (first, len(typed))
        time.sleep(0.3)
    finally:
        done.set()
        typist.join(30)
    want = b"".join(typed)
    end = time.monotonic() + 10
    while len(recorded()) < len(want) and time.monotonic() < end:
        time.sleep(0.05)
    time.sleep(0.5)
    judge(recorded(), typed, marks, troubles)
    if short := [kind for kind, (first, last) in marks.items() if last - first < TIMES[kind]]:
        raise Fail(f"too few words were typed meanwhile to mean anything: {short} {marks}")


def judge(got: bytes, typed: list[bytes], marks: dict[str, tuple[int, int]], troubles: list[str]) -> None:
    if got == b"".join(typed) and not troubles:
        return
    # Whole words wherever they are: a lost key moves all that follow.
    words = Counter(re.findall(rb"\d{4};", got))
    said = [f"{len(got)} bytes were read, {len(typed) * WORD} typed"]
    for kind, (first, last) in marks.items():
        lost = sum(words[word] == 0 for word in typed[first:last])
        twice = sum(words[word] > 1 for word in typed[first:last])
        said.append(f"{kind}: {lost} not whole and {twice} twice of {last - first} words")
    at = next((i for i, (a, b) in enumerate(zip(got, b"".join(typed), strict=False)) if a != b), None)
    if at is not None:
        said.append(f"first difference at {at}: {got[max(0, at - 10) : at + 15]!r}")
    raise Fail("; ".join([*said, *troubles[:3]]))


def with_rig(work: Path, bins: Bins, ns: argparse.Namespace, check: Callable[[Rig, Target], None]) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        program = kit.private_dir(sb.work / "installed") / "boltty-server"
        shutil.copy2(bins.server, program)
        rig = Rig(sb, binary=program)
        try:
            check(rig, Target(sb.socket_path("agents"), program, bins.server))
        finally:
            rig.close()


def check_t1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    def check(rig: Rig, target: Target) -> None:
        def send(word: bytes) -> None:
            got = rig.cli("send", "alpha", "--text", word.decode())
            if (got.returncode, got.stderr) != (0, ""):
                raise Fail(f"exit {got.returncode}: {got.stderr.strip()[:160]}")

        through_updates(target, send, rig.recorded)

    with_rig(work, bins, ns, check)


def check_t2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    def check(rig: Rig, target: Target) -> None:
        client = rig.attach()

        def type_word(word: bytes) -> None:
            os.write(client.master, word)
            time.sleep(0.004)

        through_updates(target, type_word, rig.recorded)
        stays(client, "after the updates")

    with_rig(work, bins, ns, check)


def check_t3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    # The window starts the server beside it, so it gets programs of its own that can be replaced.
    own = kit.private_dir(work / "own")
    for program in (bins.boltty, bins.cli, bins.server):
        shutil.copy2(program, own / program.name)
    suite = pane_gate_kit.Suite(own / "boltty", ns.fault, ns.keep, "uk")
    try:
        with suite.window({"restore_layout": False}) as win:
            log, script = win.home / "read.bytes", win.home / "recorder.py"
            script.write_text(RECORDER, encoding="utf-8")
            win.input_to(win.pane_of(0), f"python3 {script} {log} ready\r")
            until(log.exists, "the recorder did not start", 10)
            time.sleep(1)
            win.x("windowfocus", "--sync", win.wid)
            target = Target(win.work / "window.sock", suite.app.with_name("boltty-server"), bins.server)
            through_updates(target, lambda word: win.x("type", "--delay", "4", word.decode()), log.read_bytes)
    finally:
        shutil.rmtree(suite.work, ignore_errors=True)


CHECKS = [("T1", "send", check_t1), ("T2", "attached", check_t2), ("T3", "window", check_t3)]

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "input-refused-in-update": ("T1", "T2", "T3"),
    "input-answer-cut": ("T1", "T2", "T3"),
    "input-door-stays-shut": ("T1", "T2", "T3"),
}


def main() -> int:
    ns = kit.make_arg_parser("Gate for keys typed while the session server is replaced").parse_args()
    return kit.run_suite(GATE, "BOLTTY_UPDATE_KEYS_WORK", "updkeys", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
