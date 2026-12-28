#!/usr/bin/env python3
"""Gate: what a window says and does in the moment its session server is replaced, and after it (G1 to G6).

Usage:
  gate_update_gap.py --bin DIR [--app WINDOW] [--only G1,G3] [--fault NAME] [--keep]

`update_server` replaces the server's program under the same process id; every connection closes and the window makes
new ones a few milliseconds later. BOLTTY_GATE_HOLD_RECONNECT_MS=1000 in the window's environment (a build with
control-faults) makes it wait a second first, so that a key or a resize lands in the gap for certain. Each check has a
private server and one window of this build.

Checks, expected results fixed before the run:
  G1  asked-in-gap   Ctrl+Shift+D (split) pressed in the gap: the notice is exactly CUT_OFF, and there is no new pane then
                     or 3 s later. The same key pressed again splits the pane, and the notice goes.
  G2  sized-in-gap   the window made smaller in the gap: 3.5 s later the server has the size the pane is drawn in, the
                     shell reads the same with `stty size`, and it is the size the server gets when the same window size
                     is reached with nothing in the way. No notice speaks of a closed connection or of resizing.
  G3  away           the server is held (SIGSTOP) for 16 s right after its program was replaced: the window says LOST.
                     2 s after it goes on (SIGCONT) the notice is gone, the window still runs with its pane, and a tab
                     renamed on the server has its new name in the side tabs.
  G4  gone           the server is killed: within 20 s the window says LOST, and still does 5 s later.
  G5  same-build     the server runs a file that has since been replaced beside the window's program, so the window, opened
                     then, says "Session server is another ... build". `boltty-cli update-server` makes the server run the
                     new file: the line goes within 2 s, without a key or a click.
  G6  other-build    the same with a server from a folder of its own, whose new file is not the one beside the window's
                     program: the line is there before the update and still 4 s after it.

Planted faults (BOLTTY_CONTROL_FAULT, in the window), each failing the check named:
  gap-notice-stays   G2 ("reading the workspace: Connection closed" stays after a reconnect)
  lost-stays-lost    G3 (LOST stays although the same server answers again)
  build-line-stays   G5 (the line about another build is worked out only when the window opens)

Prints "PASS Gn name" or "FAIL Gn name: why", then "gate-update-gap: PASS" (exit 0) or "gate-update-gap: FAIL ..."
(exit 1).
"""

from __future__ import annotations

import argparse
import os
import shutil
import signal
import sys
import threading
import time
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_open_windows import CONFIG, Scene
from gate_runs_handover import install
from gate_update_runs import same
from instance_kit import Bins, Fail, RpcConn, Sandbox, server_pid_of, until

CUT_OFF = "The connection to the session server closed just then, so what you asked for may not have been done"
LOST = (
    "The session server stopped, and its shells and agents have ended. Restart session server in the command palette "
    "starts a new one."
)
SMALL, OTHER = ("900", "600"), ("901", "640")


class Alone(Scene):
    """A server of this build and one window, which with `hold` waits a second before it connects again."""

    def __init__(self, sb: Sandbox, hold: bool) -> None:
        self.sb = sb
        self.old = sb.bins.folder
        sb.write_config(CONFIG)
        self.sock = sb.socket_path("main")
        self.program = kit.private_dir(sb.work / "installed") / "boltty-server"
        self.program.write_bytes(sb.bins.server.read_bytes())
        self.program.chmod(0o755)
        sb.start_server(binary=self.program)
        self.windows = []
        env = sb.env
        if hold:
            sb.env = lambda *a, **k: {**env(*a, **k), "BOLTTY_GATE_HOLD_RECONNECT_MS": "1000"}
        try:
            self.a = self.open(sb.bins.boltty)
        finally:
            sb.env = env
        until(lambda: len(self.panes()) == 1, "the window opened no pane", 10)
        [self.pane] = self.panes()
        time.sleep(1.5)

    def notices(self) -> list[object]:
        return [line.get("text") for name in ("notice", "pane-notice") for line in self.a.lines_of(name)]

    def replace(self) -> None:
        """Has the server replaced and returns once the new one answers, while a held window still waits."""
        image = self.ask(3, "hello")["image"]
        install(self.program, self.sb.bins.server)
        with RpcConn.connect_owner(self.sock) as conn:
            conn.call(3, "update_server")
        until(lambda: self.image() not in (None, image), "the server was not replaced", 10)

    def image(self) -> object:
        try:
            return self.ask(3, "hello")["image"]
        except (Fail, OSError):
            return None

    def size(self) -> tuple[int, int]:
        info = self.ask(3, "terminal_info", tab_id=self.pane)
        return info["rows"], info["cols"]

    def resize(self, size: tuple[str, str]) -> None:
        self.a.x("windowsize", str(self.a.wid), *size)


def with_window(check: Callable[[Alone], None], hold: bool) -> Callable[[Path, Bins, argparse.Namespace], None]:
    def run(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            scene = None
            try:
                scene = Alone(sb, hold)
                check(scene)
            finally:
                if scene:
                    scene.close()

    return run


def check_g1(scene: Alone) -> None:
    scene.replace()
    scene.a.key("ctrl+shift+d")
    time.sleep(0.2)
    same("the notice in the gap", scene.notices(), [CUT_OFF])
    time.sleep(3)
    same("panes after the gap", len(scene.panes()), 1)
    scene.a.key("ctrl+shift+d")
    until(lambda: len(scene.panes()) == 2, "the same key pressed again did not split the pane", 5)
    same("the notice after it", CUT_OFF in scene.notices(), False)


def check_g2(scene: Alone) -> None:
    before = scene.size()
    scene.replace()
    scene.resize(SMALL)
    time.sleep(3.5)
    after = scene.size()
    wrong = [text for text in scene.notices() if "losed" in str(text) or "resizing" in str(text)]
    said = scene.sb.home / "size"
    scene.a.type("stty size > ~/size")
    scene.a.key("Return")
    until(lambda: said.exists() and said.read_text().strip(), "the shell gave no size", 5)
    shell = tuple(int(number) for number in said.read_text().split())
    drawn = len((scene.a.line_of("pane-text") or {}).get("row_tops") or [])
    scene.resize(OTHER)
    time.sleep(1)
    scene.resize(SMALL)
    time.sleep(1.5)
    same("the size changed", before != after, True)
    same("the server's size, the shell's and the rows drawn", (after, shell, drawn), (scene.size(),) * 2 + (after[0],))
    same("notices about the connection", wrong, [])


def check_g3(scene: Alone) -> None:
    pid = server_pid_of(scene.sock)
    program = f"/proc/{pid}/exe"
    old = os.stat(program).st_ino
    install(scene.program, scene.sb.bins.server)
    held = threading.Event()

    def hold() -> None:
        end = time.monotonic() + 10
        while time.monotonic() < end:
            try:
                if os.stat(program).st_ino != old:
                    os.kill(pid, signal.SIGSTOP)
                    held.set()
                    return
            except OSError:
                pass

    watcher = threading.Thread(target=hold, daemon=True)
    watcher.start()
    try:
        with RpcConn.connect_owner(scene.sock) as conn:
            conn.call(3, "update_server")
        watcher.join(11)
        same("the new program was held", held.is_set(), True)
        time.sleep(16)
        same("the notice while the server does not answer", scene.notices(), [LOST])
    finally:
        os.kill(pid, signal.SIGCONT)
    time.sleep(2)
    same("notices once it answers", scene.notices(), [])
    same("the window runs", scene.a.process.poll(), None)
    same("its panes", scene.panes(), {scene.pane})
    scene.name(scene.pane, "after")
    until(lambda: scene.rows(scene.a) == ["after"], "the side tabs do not follow the server", 5)


def check_g4(scene: Alone) -> None:
    os.kill(server_pid_of(scene.sock), signal.SIGKILL)
    until(lambda: scene.notices() == [LOST], f"the window does not say that its server is gone: {scene.notices()}", 20)
    time.sleep(5)
    same("the notice 5 s later", scene.notices(), [LOST])


class Upgraded(Scene):
    """A server whose file was replaced after it started, and a window opened after that; `beside`: the server's file is
    the one beside the window's program."""

    def __init__(self, sb: Sandbox, beside: bool) -> None:
        self.sb = sb
        sb.write_config(CONFIG)
        self.sock = sb.socket_path("main")
        window = kit.private_dir(sb.work / "window")
        folder = window if beside else kit.private_dir(sb.work / "server")
        for place, program in ((window, sb.bins.boltty), (window, sb.bins.server), (folder, sb.bins.server)):
            shutil.copy2(program, place / program.name)
        self.program = folder / sb.bins.server.name
        sb.start_server(binary=self.program)
        install(self.program, sb.bins.server)
        self.windows = []
        self.a = self.open(window / sb.bins.boltty.name)

    def line(self) -> bool:
        texts = [str(line.get("text")) for line in self.a.lines_of("notice")]
        return any(text.startswith("Session server is another") for text in texts)


def upgraded(beside: bool) -> Callable[[Path, Bins, argparse.Namespace], None]:
    def run(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            scene = None
            try:
                scene = Upgraded(sb, beside)
                until(scene.line, "the window does not say that its server is another build", 10)
                got = sb.cli("update-server")
                same("update-server", (got.returncode, got.stderr), (0, ""))
                if beside:
                    until(lambda: not scene.line(), "the line about another build stays", 2)
                else:
                    time.sleep(4)
                    same("the line about another build is there", scene.line(), True)
            finally:
                if scene:
                    scene.close()

    return run


CHECKS = [
    ("G1", "asked-in-gap", with_window(check_g1, hold=True)),
    ("G2", "sized-in-gap", with_window(check_g2, hold=True)),
    ("G3", "away", with_window(check_g3, hold=False)),
    ("G4", "gone", with_window(check_g4, hold=False)),
    ("G5", "same-build", upgraded(beside=True)),
    ("G6", "other-build", upgraded(beside=False)),
]

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "gap-notice-stays": ("G2",),
    "lost-stays-lost": ("G3",),
    "build-line-stays": ("G5",),
}


def main() -> int:
    ns = kit.make_arg_parser("Gate for the moment a session server is replaced").parse_args()
    return kit.run_suite("gate-update-gap", "BOLTTY_UPDATE_GAP_WORK", "boltty-gap-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
