#!/usr/bin/env python3
"""Gate: windows of an earlier release (--old-bin DIR) stay in use while their server is updated to this build (O1 to O4).

Usage:
  gate_open_windows.py --old-bin DIR [--app WINDOW] [--bin DIR] [--only O1,O3] [--fault NAME] [--keep]

A program that runs is not replaced by an upgrade: the windows that are open keep the earlier release's code, and
talk to the new server once `update-server` of this build has run. Every check has a private server `main` of the
earlier release and two of its windows, with side tabs:
  A  the tabs `beta` and `alpha`; alpha is split, and a program that logs its keys runs in the new pane, which has the
     keyboard
  B  the tab `gamma`, where such a program runs, with a side shell open on it, and an editor with edit.txt open and
     unsaved words typed at its start
No command started by `run` goes. Then the server's program is replaced by this build's and `boltty-cli update-server`
of this build runs: exit 0, nothing on standard error, the same server process, another image. Up to three windows are
open at once.

Checks, expected results fixed before the run:
  O1  as-before     numbers are typed in A, one key every 20 ms, from before the update until after it: the program in A
                    has them all, once each and in order. A release before 2.7 refuses what is typed in the 12 ms between
                    giving its terminals away and being replaced: with one as --old-bin a single key may be missing, at
                    the update and nowhere else; the check prints how many were, and A may then say that its input was
                    not sent. Both windows hold the groups they held, with the same tabs, names and splits, on the server
                    and in their side tabs. In B edit.txt is still unsaved, the file is unchanged, and Ctrl+S then writes
                    the typed words. Neither window shows another notice.
  O2  still-work    in A, then in B, after the update: Ctrl+Shift+T opens a tab in that window, Ctrl+Shift+R names it
                    (the side tabs and the server have the name), Ctrl+Shift+D splits it, a line typed at its prompt runs
                    once, and Ctrl+Shift+W closes the new pane and then the new tab, so that the tabs are as before. No
                    notice.
  O3  beside-new    a window of this build is opened beside them: it has one tab of its own, and A and B keep theirs. A
                    tab moved from A to it, and one moved from it to A (each from the palette of the window it is in),
                    arrives: gone from the side tabs of the one and in those of the other. A window goes on showing the
                    tab it showed when another one comes to it. No notice, but that a window of a release before 2.7 may say
                    "reading the workspace: Connection closed" or "resizing the pane: Connection closed"; it is printed
                    then.
  O4  side-shell    a command goes in B's side shell during the update. Afterwards the program in B's pane still gets
                    each key once, Ctrl+Shift+S puts the keyboard in a side shell's bar, and a command typed there runs.
                    What B shows of the side shell right after the update is printed.

Planted faults (BOLTTY_CONTROL_FAULT, in this build's server, the last in its window), each failing at least the checks
named:
  update-forgets-windows     O1 (after an update no window holds its tabs)
  old-window-refused         O2 (a change of the tabs from a client of an earlier release is refused)
  update-refuses-tab-move    O3 (no tab moves between windows after an update)
  update-refuses-side-shell  O4 (after an update no side shell opens)
  gap-notice-stays           O3 with this build as --old-bin too (a window keeps saying that its connection closed)

Prints "PASS On name" or "FAIL On name: why", then "gate-open-windows: PASS" (exit 0) or "gate-open-windows: FAIL ..."
(exit 1).
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import threading
import time
from collections.abc import Callable
from pathlib import Path
from types import SimpleNamespace
from typing import Any

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_attach_update import RECORDER
from gate_runs_handover import install
from gate_update_runs import same
from instance_kit import Bins, Fail, RpcConn, Sandbox, server_pid_of, until
from instances_part_b_kit import InstanceWindow

CONFIG = {
    "tab_style": "vertical",
    "command_input": "classic",
    "animations": False,
    "new_window_panes": 1,
    "restore_layout": False,
}
# What a window before 2.7 says when a key it sent was refused.
REFUSED_KEY = "sending input: no active process"
# What such a window may keep saying after an update: it read the workspace, or sent a pane's size, just then.
CUT_OFF = {"reading the workspace: Connection closed", "resizing the pane: Connection closed"}
ON_DISK = "first line\nsecond line\n"
WORDS = "kept-words "
NUMBERS = "".join(f"{number:03}" for number in range(100))


class Scene:
    """The earlier release's server and its windows A and B."""

    def __init__(self, sb: Sandbox, old: Path) -> None:
        self.sb = sb
        self.old = old
        sb.write_config(CONFIG)
        self.sock = sb.socket_path("main")
        self.program = kit.private_dir(sb.work / "installed") / "boltty-server"
        self.program.write_bytes((old / "boltty-server").read_bytes())
        self.program.chmod(0o755)
        sb.start_server(binary=self.program)
        self.windows: list[InstanceWindow] = []
        said = subprocess.run([str(self.program), "--version"], capture_output=True, text=True, check=True).stdout
        major, minor = re.findall(r"\d+", said)[:2]
        self.earlier = (int(major), int(minor)) < (2, 7)
        self.keys_lost = 1 if self.earlier else 0
        self.recorder = sb.work / "recorder.py"
        self.recorder.write_text(RECORDER, encoding="utf-8")
        self.file = sb.home / "edit.txt"
        self.file.write_text(ON_DISK, encoding="utf-8")

        self.a = self.open(old / "boltty")
        self.name(self.new_pane(lambda: None, before=set()), "beta")
        self.name(self.new_pane(lambda: self.a.key("ctrl+shift+t")), "alpha")
        self.new_pane(lambda: self.a.key("ctrl+shift+d"))
        self.keys_a = self.record(self.a, "a")

        self.b = None
        before = self.panes()
        self.b = self.open(old / "boltty")
        self.name(self.new_pane(lambda: None, before=before), "gamma")
        self.edit(self.b)
        self.focus_pane(self.b)
        self.keys_b = self.record(self.b, "b")
        self.b.key("ctrl+shift+s")
        until(lambda: self.bar(self.b).get("focused") is True, "B's side shell did not open", 5)
        same("tabs", [self.tabs(self.a), self.tabs(self.b)], [["beta", "alpha"], ["gamma"]])

    # ---------------------------------------------------------------- the server

    def ask(self, version: int, op: str, **arguments: object) -> dict[str, Any]:
        """One request of the owner, on a connection of its own: an update ends those that are open."""
        with RpcConn.connect_owner(self.sock) as conn:
            return conn.call(version, op, **arguments)

    def panes(self) -> set[str]:
        return {
            str(entry["tab_id"] if isinstance(entry, dict) else entry) for entry in self.ask(1, "list_tabs")["tabs"]
        }

    def new_pane(self, act: Callable[[], None], before: set[str] | None = None) -> str:
        """The one pane that `act` adds."""
        before = self.panes() if before is None else before
        act()
        until(lambda: len(self.panes() - before) == 1, "no new pane", 10)
        # Its shell comes up, and the window draws it.
        time.sleep(1)
        return (self.panes() - before).pop()

    def name(self, pane: str, name: str) -> None:
        self.ask(3, "tab_rename", tab_id=pane, name=name)

    def groups(self) -> dict[str, dict[str, Any]]:
        """The tabs by the first pane of each."""
        groups = self.ask(3, "workspace_get")["groups"]
        held = {pane for window in self.windows_list() for pane in window["tabs"]}
        return {pane: group for group in groups for pane in held if f'"{pane}"' in json.dumps(group["layout"])}

    def windows_list(self) -> list[dict[str, Any]]:
        return self.ask(3, "windows_list")["windows"]

    def state(self) -> list[object]:
        """Which window holds which tabs, with their names and splits."""
        groups = self.groups()
        return [
            (
                window["id"],
                window["state"],
                [(groups[tab].get("name"), groups[tab]["layout"]) for tab in window["tabs"]],
            )
            for window in self.windows_list()
        ]

    def update(self) -> None:
        pid = server_pid_of(self.sock)
        image = self.ask(3, "hello")["image"]
        got = self.sb.cli("update-server")
        same("update-server", (got.returncode, got.stderr), (0, ""))
        same("the server's pid", server_pid_of(self.sock), pid)
        same("another image", self.ask(3, "hello")["image"] != image, True)

    # ---------------------------------------------------------------- the windows

    def open(self, program: Path) -> InstanceWindow:
        """A window of `program`, which runs from its own folder."""
        place = SimpleNamespace(
            work=self.sb.work,
            env=self.sb.env(),
            home=self.sb.home,
            app=program,
            config_path=self.sb.config_path(),
            windows=self.windows,
        )
        window = InstanceWindow(place)
        self.windows.append(window)
        return window

    def id(self, window: InstanceWindow) -> str:
        return str((window.landmark_lines("session-client").get(0) or {}).get("window") or "")

    def held(self, window: InstanceWindow) -> dict[str, Any]:
        """The server's entry for `window`."""
        found = [entry for entry in self.windows_list() if entry["id"] == self.id(window)]
        if not found:
            raise Fail(f"the server has no window {self.id(window)!r}")
        return found[0]

    def tabs(self, window: InstanceWindow) -> list[object]:
        """The names of the window's tabs, on the server."""
        groups = self.groups()
        return [groups[tab].get("name") for tab in self.held(window)["tabs"]]

    def rows(self, window: InstanceWindow) -> list[object]:
        """The names in the window's side tabs, from the top."""
        lines = window.lines_of("side-tab-row")
        return [line.get("text") for line in sorted(lines, key=lambda line: line["box"][1])]

    def shows(self, window: InstanceWindow, want: list[object], label: str) -> None:
        """The window holds and draws the tabs `want`."""
        end = time.monotonic() + 5
        while (self.tabs(window), self.rows(window)) != (want, want) and time.monotonic() < end:
            time.sleep(0.1)
        same(f"{label}: tabs and side tabs", (self.tabs(window), self.rows(window)), (want, want))

    def quiet(self, told: str | None = None) -> None:
        """No window shows a notice, but for A, which may show `told`, and the windows of a release before 2.7, which may
        show CUT_OFF."""
        for number, window in enumerate(self.windows, 1):
            lines = [line.get("text") for name in ("notice", "pane-notice") for line in window.lines_of(name)]
            if told and window is self.a and lines == [told]:
                print(f"note: A says {told!r}", flush=True)
                continue
            if self.earlier and window in (self.a, self.b) and lines and set(lines) <= CUT_OFF:
                print(f"note: window {number}, of the earlier release, says {lines}", flush=True)
                continue
            same(f"notices in window {number}", lines, [])

    def bar(self, window: InstanceWindow) -> dict[str, Any]:
        return window.line_of("side-shell-bar") or {}

    def focus_pane(self, window: InstanceWindow) -> None:
        """A click into the window's only pane, above a side shell's bar."""
        x, y, width, _ = (window.line_of("pane") or {}).get("box") or [0, 0, 0, 0]
        window.click_box([x, y + 40, width, 20])
        time.sleep(0.3)

    def record(self, window: InstanceWindow, name: str) -> Path:
        """Starts the program that logs its keys in the pane with the keyboard; gives its log."""
        log = self.sb.work / f"keys-{name}"
        window.type(f"{sys.executable} {self.recorder} {log} here-{name}")
        window.key("Return")
        until(log.exists, f"the program in window {name} did not start", 10)
        time.sleep(0.5)
        return log

    def edit(self, window: InstanceWindow) -> None:
        window.key("ctrl+shift+o")
        window.type(str(self.file))
        window.key("Return")
        until(lambda: window.line_of("editor-text"), "the editor did not open edit.txt", 10)
        window.click_box((window.line_of("editor-text") or {})["box"])
        window.key("ctrl+Home")
        window.type(WORDS)
        until(lambda: self.unsaved(window), "edit.txt is not unsaved after typing", 5)

    def unsaved(self, window: InstanceWindow) -> bool:
        return any(line.get("unsaved") for line in window.lines_of("editor-tab") if line.get("text") == "edit.txt")

    def palette(self, window: InstanceWindow, label: str) -> None:
        row = next((row for row in window.open_palette(label) if row.get("label") == label), None)
        if row is None:
            raise Fail(f"the palette has no {label!r}")
        window.click_control(row)

    def move(self, source: InstanceWindow, target: InstanceWindow) -> None:
        self.palette(source, f"Move tab to window: {self.held(target)['title']}")

    def close(self) -> None:
        for window in self.windows:
            window.close()


def with_scene(check: Callable[[Scene], None]) -> Callable[[Path, Bins, argparse.Namespace], None]:
    def run(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            scene = None
            try:
                scene = Scene(sb, ns.old_bin.resolve())
                install(scene.program, bins.server)
                check(scene)
            finally:
                if scene:
                    scene.close()

    return run


def keys_once(got: str, first: int, last: int, allowed: int) -> int:
    """`got` is what was typed, but for at most `allowed` keys in one place between the `first` and the `last` key that
    were read around the update; how many are missing."""
    lost = len(NUMBERS) - len(got)
    if allowed:
        print(f"note: O1: {lost} of {len(NUMBERS)} keys lost in the update of the earlier release", flush=True)
    if 0 < lost <= allowed and any(NUMBERS[:at] + NUMBERS[at + lost :] == got for at in range(first, last + 2)):
        return lost
    same("the keys in A", got, NUMBERS)
    return 0


def check_o1(scene: Scene) -> None:
    before, clients = scene.state(), [scene.id(window) for window in scene.windows]
    scene.a.focus_window()
    typing = threading.Thread(target=scene.a.x, args=("type", "--clearmodifiers", "--delay", "20", NUMBERS))
    typing.start()
    until(lambda: len(scene.keys_a.read_bytes()) > 30, "no keys reached the program before the update", 5)
    first = len(scene.keys_a.read_bytes())
    scene.update()
    last = len(scene.keys_a.read_bytes())
    if not typing.is_alive():
        raise Fail("the typing ended before the update did: nothing is said about keys during it")
    typing.join()
    until(lambda: scene.keys_a.read_bytes().endswith(NUMBERS[-3:].encode()), "the last keys did not arrive", 10)
    time.sleep(1)
    lost = keys_once(scene.keys_a.read_bytes().decode(), first, last, scene.keys_lost)
    same("windows, tabs, names and splits", scene.state(), before)
    same("the windows' ids", [scene.id(window) for window in scene.windows], clients)
    scene.shows(scene.a, ["beta", "alpha"], "A")
    scene.shows(scene.b, ["gamma"], "B")
    same("edit.txt is unsaved", scene.unsaved(scene.b), True)
    same("edit.txt on disk", scene.file.read_text(encoding="utf-8"), ON_DISK)
    scene.quiet(told=REFUSED_KEY if lost else None)
    scene.b.click_box((scene.b.line_of("editor-text") or {})["box"])
    scene.b.key("ctrl+s")
    until(lambda: scene.file.read_text(encoding="utf-8") != ON_DISK, "Ctrl+S wrote nothing", 5)
    same("edit.txt once saved", scene.file.read_text(encoding="utf-8"), WORDS + ON_DISK)


def check_o2(scene: Scene) -> None:
    scene.update()
    for window, name in ((scene.a, "A"), (scene.b, "B")):
        own = scene.tabs(window)
        scene.focus_pane(window)
        tab = scene.new_pane(lambda window=window: window.key("ctrl+shift+t"))
        same(f"{name}: the new tab is its last", scene.held(window)["tabs"][-1], tab)
        # Named before it is split: with two panes beside each other the side tabs of a window this wide fold to icons,
        # and a folded tab has no room for the name's field.
        window.key("ctrl+shift+r")
        window.key("ctrl+a")
        window.type(f"named-{name}")
        window.key("Return")
        scene.shows(window, [*own, f"named-{name}"], name)
        split = scene.new_pane(lambda window=window: window.key("ctrl+shift+d"))
        same(f"{name}: the split is in that tab", f'"{split}"' in json.dumps(scene.groups()[tab]["layout"]), True)
        ran = scene.sb.work / f"ran-{name}"
        window.type(f"echo once >>{ran}")
        window.key("Return")
        until(ran.exists, f"{name}: the line typed at the prompt did not run", 5)
        time.sleep(0.5)
        same(f"{name}: how often it ran", ran.read_text(encoding="utf-8"), "once\n")
        for pane, what in ((split, "the split"), (tab, "the tab")):
            window.key("ctrl+shift+w")
            until(lambda pane=pane: pane not in scene.panes(), f"{name}: Ctrl+Shift+W did not close {what}", 5)
        scene.shows(window, own, f"{name} at the end")
    scene.quiet()


def check_o3(scene: Scene) -> None:
    scene.update()
    before = scene.panes()
    new = scene.open(scene.sb.bins.boltty)
    scene.name(scene.new_pane(lambda: None, before=before), "delta")
    scene.name(scene.new_pane(lambda: new.key("ctrl+shift+t")), "epsilon")
    scene.shows(new, ["delta", "epsilon"], "the new window")
    scene.shows(scene.a, ["beta", "alpha"], "A beside it")
    scene.shows(scene.b, ["gamma"], "B beside it")
    scene.move(scene.a, new)
    scene.shows(new, ["delta", "epsilon", "alpha"], "the new window after A's tab came")
    scene.shows(scene.a, ["beta"], "A after its tab left")
    # The new window still shows epsilon; the tab that came is moved back once it is shown.
    [row] = [line for line in new.lines_of("side-tab-row") if line.get("text") == "alpha"]
    new.click_box(row["box"])
    time.sleep(1)
    scene.move(new, scene.a)
    scene.shows(scene.a, ["beta", "alpha"], "A after a tab came back")
    scene.shows(new, ["delta", "epsilon"], "the new window at the end")
    scene.quiet()


def check_o4(scene: Scene) -> None:
    window = scene.b
    going, after = scene.sb.work / "side-going", scene.sb.work / "side-after"
    window.type(f"touch {going}; sleep 300")
    window.key("Return")
    until(going.exists, "the side shell ran nothing before the update", 10)
    scene.update()
    time.sleep(3)
    for name in ("side-shell-bar", "side-shell-folded", "side-shell-block", "notice", "pane-notice"):
        for line in window.lines_of(name):
            shown = {key: line[key] for key in ("text", "focused", "running", "failed", "exit_code") if key in line}
            print(f"O4: after the update B shows {name}: {shown}", flush=True)
    scene.focus_pane(window)
    window.type("key")
    until(lambda: scene.keys_b.read_bytes(), "no key reached the program in B", 5)
    time.sleep(0.5)
    same("the keys in B", scene.keys_b.read_bytes(), b"key")
    window.key("ctrl+shift+s")
    until(lambda: scene.bar(window).get("focused") is True, "Ctrl+Shift+S did not put the keyboard in a bar", 5)
    window.type(f"touch {after}")
    window.key("Return")
    until(after.exists, "the side shell ran nothing after the update", 10)
    same("the keys in B at the end", scene.keys_b.read_bytes(), b"key")


CHECKS = [
    ("O1", "as-before", with_scene(check_o1)),
    ("O2", "still-work", with_scene(check_o2)),
    ("O3", "beside-new", with_scene(check_o3)),
    ("O4", "side-shell", with_scene(check_o4)),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, required=True, help="the earlier release's programs")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
# gap-notice-stays is not here: it needs this build as --old-bin, and gate_update_gap.py runs it.
FAULTS = {
    "update-forgets-windows": ("O1",),
    "old-window-refused": ("O2",),
    "update-refuses-tab-move": ("O3",),
    "update-refuses-side-shell": ("O4",),
}


def main() -> int:
    ns = kit.make_arg_parser("Gate for windows that stay open during an update", extra=_extra_args).parse_args()
    return kit.run_suite("gate-open-windows", "BOLTTY_OPEN_WINDOWS_WORK", "boltty-openwin-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
