#!/usr/bin/env python3
"""A package upgrade under running windows: the server and the windows that were open go on.

Usage: gate_upgrade.py [--app WINDOW] [--old-bin DIR] [--only UG1,UG6] [--keep] [--manual-ok]

--app is this build's window with boltty-server and boltty-cli beside it. --old-bin is the folder of 2.8.1's three
programs; without it UG1 to UG5 are skipped. The programs run from a private folder, and the new ones take their places
by a rename, as a package upgrade does. Private server, HOME, config and Xvfb display (300 to 399).

Checks, expected results fixed before the build; the steps of each part build on one another.

From the earlier release, with window A (tabs a1; a2, split in two, one half counting every 100 ms), window B (b1, b2)
and a closed window D (d1) of that release:
  UG1  update          this build's boltty-cli update-server exits 0 and says "6 shells kept running."; the server
                       keeps its pid and runs the new file; every shell keeps its pid; windows_list has the same ids,
                       states and tabs; the tabs' layouts, focus and names are the same; the hello lists tabs_move,
                       which it did not before; the counter misses no number
  UG2  old-windows     A and B are still the same processes and hold their windows within 5 s; text typed in A reaches
                       its shell (it did before the update too)
  UG3  old-moves       in A, a2's menu > "Move tab to window" > B: A shows a1, B shows b1 b2 a2, all shells alive
  UG4  beside          a window of this build opens beside them; tab_move of b2 to it, then tabs_move of a2 and b2 to
                       B before b1: B draws a2 b2 b1
  UG5  known-old       (known, no build can change it: the open window is the earlier release's own code) in B, b2's
                       menu > "Move tab to new window" fails with the notice "starting a new window: No such file or
                       directory (os error 2)" and b2 is in an open window nobody holds, its shell alive. That window
                       has to be opened again after an upgrade.

With windows of this build, whose programs are replaced by copies of themselves: window A (tabs one two three four,
then p1 p2 in the project alpha and q1 q2 in beta) and window E (solo alone); the server is updated as well:
  UG6  after-upgrade   in A, whose program reads "(deleted)" in /proc: New window (Ctrl+Shift+N), two's menu > "Move
                       tab to new window" and alpha's menu > "Move project to new window" each open a window that
                       holds its group within 10 s, with a tab of its own, with two alone, and with p1 p2; A keeps the
                       rest
  UG7  tab-stays       the window's program taken away: three's menu > "Move tab to new window" says "... is not
                       installed" in the notice and New window opens none; A holds the same tabs in the same order as
                       before, no other window has come, all shells alive
  UG8  project-stays   beta's menu > "Move project to new window" says "beta was not moved: ... is not installed.
                       Everything is still here."; A's tabs, the windows and the shells as in UG7
  UG9  last-tab        the same as UG7 for solo, the only tab of E: E stays, holds it and draws it, and says why

There is no planted fault. A build whose windows start the program /proc names (2.8.1 and before) fails UG6.

Prints "PASS UGn name", "FAIL UGn name: why" or "SKIP UGn name: why", then "gate-upgrade: PASS" (exit 0) or
"gate-upgrade: FAIL ..." (exit 1). A SKIP fails unless --manual-ok.
"""

from __future__ import annotations

import base64
import os
import re
import shutil
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from windows_kit import (
    Fail,
    RawConn,
    SkipCheck,
    Suite,
    WindowHandle,
    WindowRig,
    make_parser,
    need,
    proc_alive,
    send_wm_delete,
    until,
    wait,
)

EARLIER = ("UG1", "UG2", "UG3", "UG4", "UG5")
SAME = ("UG6", "UG7", "UG8", "UG9")
ORDER = EARLIER + SAME
NAMES = {
    "UG1": "update",
    "UG2": "old-windows",
    "UG3": "old-moves",
    "UG4": "beside",
    "UG5": "known-old",
    "UG6": "after-upgrade",
    "UG7": "tab-stays",
    "UG8": "project-stays",
    "UG9": "last-tab",
}
PROGRAMS = ("boltty", "boltty-cli", "boltty-server")
TAB_NEW = "Move tab to new window"
TAB_TO = "Move tab to window"
PROJECT_NEW = "Move project to new window"


def replace(new: Path, programs: Path) -> None:
    """Puts copies of `new`'s programs in the place of those in `programs`, each by a rename."""
    for name in PROGRAMS:
        shutil.copy2(new / name, programs / f"{name}.new")
        os.rename(programs / f"{name}.new", programs / name)


class Case:
    """One server with its windows, and what the checks of both parts read of them."""

    def __init__(self, rig: WindowRig, programs: Path, new: Path) -> None:
        self.rig, self.programs, self.new = rig, programs, new
        self.a = rig.primary
        self.panes: dict[str, str] = {}
        self.shells: dict[str, int] = {}

    def call(self, op: str, version: int = 3, **arguments: Any) -> Any:
        return self.rig.owner.call(version, op, **arguments)

    def type_in(self, pane: str, text: str) -> None:
        self.call("input", tab_id=pane, data=base64.b64encode(text.encode()).decode())

    def shell_pid(self, pane: str) -> int:
        marker = self.rig.win.home / f"pid-{pane}-{time.monotonic_ns()}"
        self.type_in(pane, f"echo $$ > {marker}\n")
        until(lambda: marker.exists() and marker.read_text().strip().isdigit(), f"the shell of {pane}", 10)
        return int(marker.read_text())

    def groups(self) -> list[dict[str, Any]]:
        """Every tab with its layout, focus and name, as an owner without a window sees them."""
        return self.call("workspace_get")["groups"]

    def windows(self) -> dict[str, tuple[str, list[str]]]:
        return {w["id"]: (w["state"], w["tabs"]) for w in self.call("windows_list")["windows"]}

    def rows(self, handle: WindowHandle) -> list[str]:
        return [str(row.get("text", "")) for row in handle.side_rows()]

    def expect(self, what: str, got: Any, want: Any) -> None:
        need(got == want, f"{what}: got {got!r}, want {want!r}")

    def settle(self, what: str, read: Any, want: Any, seconds: float = 5) -> None:
        wait(lambda: read() == want, seconds)
        self.expect(what, read(), want)

    def held(self, window: str) -> bool:
        return any(w["held"] for w in self.call("windows_list")["windows"] if w["id"] == window)

    def notices(self, handle: WindowHandle, name: str = "notice") -> list[dict[str, Any]]:
        lines = [line for line in handle.records() if line.get("record") == "landmark" and line.get("name") == name]
        return [line for line in lines if line.get("text")]

    def said(self, handle: WindowHandle, name: str) -> str:
        """The last text of the landmark `name`."""
        return next((str(line["text"]) for line in reversed(self.notices(handle, name))), "")

    def settle_notice(self, handle: WindowHandle, text: str, name: str = "notice") -> None:
        wait(lambda: text in self.said(handle, name), 5)
        need(text in self.said(handle, name), f"the {name} says {self.said(handle, name)!r}, want {text!r}")

    def new_tab(self, handle: WindowHandle, name: str) -> str:
        before = {pane for tab in self.call("windows_list")["windows"] for pane in tab["tabs"]}
        handle.key("ctrl+shift+t")

        def added() -> set[str]:
            return {pane for tab in self.call("windows_list")["windows"] for pane in tab["tabs"]} - before

        pane = need(wait(added, 10), f"tab {name} did not open").pop()
        self.call("tab_rename", tab_id=pane, name=name)
        self.panes[name] = pane
        return pane

    def window_id(self, handle: WindowHandle) -> str:
        return str(need(wait(handle.session_window, 5), "no session-window record")["window"])

    def pick(self, handle: WindowHandle, tab: str, item: str) -> None:
        """Opens the menu of the side tab named `tab` and picks `item`."""
        row = next((r for r in handle.side_rows() if r.get("text") == tab), None)
        handle.click_box(need(row, f"no row {tab}: {self.rows(handle)}")["box"], button=3)
        need(wait(lambda: self.control(handle, "tab-menu", item), 3), f"no menu item {item}")
        handle.click_box(self.control(handle, "tab-menu", item)["box"])

    def control(self, handle: WindowHandle, screen: str, label: str) -> dict[str, Any] | None:
        return next((c for c in handle.controls(screen) if c.get("label") == label), None)

    def update(self) -> str:
        """Replaces the programs and updates the server; what update-server says."""
        rig = self.rig
        replace(self.new, self.programs)
        reply = subprocess.run(
            [str(self.programs / "boltty-cli"), "--socket", str(rig.sock), "update-server"],
            env=rig.win.env, cwd=rig.win.home, capture_output=True, text=True, timeout=30, check=False,
        )
        need(reply.returncode == 0, f"update-server exits {reply.returncode}: {reply.stdout}{reply.stderr}")
        rig.owner.close()
        rig.owner = RawConn(rig.sock)
        rig.owner.auth(Path(f"{rig.sock}.owner").read_text(encoding="utf-8").strip())
        pid = int(self.call("hello")["server_pid"])
        image, file = os.stat(f"/proc/{pid}/exe"), os.stat(self.programs / "boltty-server")
        self.expect("the server's file", (image.st_dev, image.st_ino), (file.st_dev, file.st_ino))
        return reply.stdout

    def set_up(self) -> None:
        raise NotImplementedError

    def shells_kept(self) -> None:
        gone = [name for name, pid in self.shells.items() if not proc_alive(pid)]
        self.expect("shells that ended", gone, [])


class EarlierRelease(Case):
    """A server and windows of the earlier release, taken through the update to this build."""

    def set_up(self) -> None:
        rig = self.rig
        self.count = rig.win.home / "count"
        self.wa = self.window_id(self.a)
        self.panes["a1"] = self.groups()[0]["focus"]
        self.call("tab_rename", tab_id=self.panes["a1"], name="a1")
        a2 = self.new_tab(self.a, "a2")
        self.a.key("ctrl+shift+d")
        until(lambda: len(self.call("list_tabs", 1)["tabs"]) == 3, "a2 is split", 10)
        self.panes["a2-half"] = next(
            tab["tab_id"] for tab in self.call("list_tabs", 1)["tabs"] if tab["tab_id"] not in (self.panes["a1"], a2)
        )
        self.b = rig.spawn_window("b", size="1200x800")
        self.wb = self.window_id(self.b)
        self.panes["b1"] = need(wait(lambda: self.windows()[self.wb][1], 5), "B has no tab")[0]
        self.call("tab_rename", tab_id=self.panes["b1"], name="b1")
        self.new_tab(self.b, "b2")
        d = rig.spawn_window("d")
        self.wd = self.window_id(d)
        self.panes["d1"] = need(wait(lambda: self.windows()[self.wd][1], 5), "D has no tab")[0]
        self.call("tab_rename", tab_id=self.panes["d1"], name="d1")
        self.shells = {name: self.shell_pid(pane) for name, pane in self.panes.items()}
        d.wm_close()
        self.settle("D is closed", lambda: self.windows()[self.wd][0], "closed")
        # Typing works before the update, so a failure after it is the update's.
        self.typed_in_a("before")
        self.type_in(self.panes["a2-half"], f"n=0; while :; do echo $((n++)) >> {self.count}; sleep 0.1; done\n")
        until(lambda: self.count.exists() and len(self.count.read_text().split()) > 5, "the counter runs", 10)

    def ug1(self) -> None:
        hello = self.call("hello")
        self.expect("tabs_move before the update", "tabs_move" in hello["capabilities"], False)
        pid = int(hello["server_pid"])
        windows, groups = self.windows(), self.groups()
        said = self.update()
        need("6 shells kept running." in said, f"update-server says {said!r}")
        hello = self.call("hello")
        self.expect("the server's pid", int(hello["server_pid"]), pid)
        self.expect("tabs_move after the update", "tabs_move" in hello["capabilities"], True)
        self.shells_kept()
        self.expect("windows_list", self.windows(), windows)
        self.expect("the tabs", self.groups(), groups)
        seen = len(self.count.read_text().split())
        until(lambda: len(self.count.read_text().split()) >= seen + 10, "the counter goes on", 5)
        numbers = [int(n) for n in re.findall(r"\d+(?=\n)", self.count.read_text())]
        self.expect("the counter", numbers, list(range(len(numbers))))

    def ug2(self) -> None:
        for name, handle, window in (("A", self.a, self.wa), ("B", self.b, self.wb)):
            need(handle.alive(), f"the old window {name} ended")
            self.settle(f"{name} holds its window", lambda w=window: self.held(w), True)
        self.typed_in_a("after")

    def typed_in_a(self, name: str) -> None:
        """Types a command into the old window A, in its tab a1, and reads what the shell made of it."""
        row = next((r for r in self.a.side_rows() if r.get("text") == "a1"), None)
        self.a.click_box(need(row, f"no row a1: {self.rows(self.a)}")["box"])
        time.sleep(0.5)
        # The row keeps the keyboard after a click; a press in the pane gives it to the pane's input.
        self.a.click_box(need(self.a.landmark("pane"), "A draws no pane")["box"])
        typed = self.rig.win.home / name
        self.a.x("type", "--delay", "20", f"echo $$ > ~/{name}")
        self.a.key("Return")
        if not wait(lambda: typed.exists() and typed.read_text().strip(), 5):
            screen = [line for line in self.call("screen", 4, tab_id=self.panes["a1"])["lines"] if line][-4:]
            raise Fail(f"typed text ({name}) did not reach a1's shell; its screen ends {screen}")
        self.expect("the shell typed into", int(typed.read_text()), self.shells["a1"])

    def ug3(self) -> None:
        self.pick(self.a, "a2", TAB_TO)
        items = need(wait(lambda: self.a.controls("move-to-window"), 3), "no list of windows")
        self.expect("windows offered", len(items), 1)
        self.a.click_box(items[0]["box"])
        self.settle("A's rows", lambda: self.rows(self.a), ["a1"])
        self.settle("B's rows", lambda: self.rows(self.b), ["b1", "b2", "a2"])
        self.expect("windows", self.windows()[self.wb], ("open", [self.panes[n] for n in ("b1", "b2", "a2")]))
        self.shells_kept()

    def ug4(self) -> None:
        c = self.rig.spawn_window("c")
        wc = self.window_id(c)
        self.call("tab_move", tab_id=self.panes["b2"], window=wc)
        self.settle("B's rows without b2", lambda: self.rows(self.b), ["b1", "a2"])
        self.settle("b2's window", lambda: self.panes["b2"] in self.windows()[wc][1], True)
        moved = self.call(
            "tabs_move", tabs=[self.panes["a2"], self.panes["b2"]], window=self.wb, before=self.panes["b1"]
        )
        self.expect("tabs_move", moved, {"window": self.wb, "from": self.wb})
        self.settle("B's rows", lambda: self.rows(self.b), ["a2", "b2", "b1"])
        self.shells_kept()
        # It lies over B on the screen; UG5 clicks in B.
        c.wm_close()
        need(wait(lambda: not c.alive(), 5), "the new window did not close")

    def ug5(self) -> None:
        before = set(self.windows())
        self.pick(self.b, "b2", TAB_NEW)
        self.settle_notice(self.b, "starting a new window: No such file or directory (os error 2)")
        time.sleep(1)
        listed = [w for w in self.call("windows_list")["windows"] if self.panes["b2"] in w["tabs"]]
        found = [(w["id"] in before, w["state"], w["held"]) for w in listed]
        self.expect("b2's window", found, [(False, "open", False)])
        self.shells_kept()


class SameBuild(Case):
    """Windows of this build whose programs are replaced, then taken away."""

    def set_up(self) -> None:
        self.wa = self.window_id(self.a)
        self.panes["one"] = self.groups()[0]["focus"]
        self.call("tab_rename", tab_id=self.panes["one"], name="one")
        for name in ("two", "three", "four"):
            self.new_tab(self.a, name)
        for name, project in (("p1", "alpha"), ("p2", "alpha"), ("q1", "beta"), ("q2", "beta")):
            self.type_in(self.new_tab(self.a, name), f"cd ~/{project}\n")
        self.e = self.rig.spawn_window("e", size="1200x800")
        self.we = self.window_id(self.e)
        self.panes["solo"] = need(wait(lambda: self.windows()[self.we][1], 5), "E has no tab")[0]
        self.call("tab_rename", tab_id=self.panes["solo"], name="solo")
        self.shells = {name: self.shell_pid(pane) for name, pane in self.panes.items()}
        for project in ("alpha", "beta"):
            until(lambda p=project: self.header(p) is not None, f"A groups {project}", 10)
        self.update()
        for window in (self.wa, self.we):
            self.settle(f"{window} is held", lambda w=window: self.held(w), True)

    def tabs_of(self, window: str) -> list[str]:
        """The names of `window`'s tabs, in order."""
        names = {pane: name for name, pane in self.panes.items()}
        return [names.get(pane, pane) for pane in self.windows().get(window, ("", []))[1]]

    def header(self, project: str) -> dict[str, Any] | None:
        return next((group for group in self.a.side_groups() if group.get("project") == project), None)

    def pick_project(self, project: str) -> None:
        self.a.click_box(need(self.header(project), f"A has no header {project}")["box"], button=3)
        item = need(wait(lambda: self.control(self.a, "project-menu", PROJECT_NEW), 3), f"no {PROJECT_NEW!r}")
        self.a.click_box(item["box"])

    def opens(self, what: str, start: Callable[[], None], tabs: list[str] | None) -> None:
        """`start` opens a window that holds its group with `tabs` (None: one tab of its own); it is closed again."""
        before, shown = set(self.windows()), set(self.rig.visible_windows())
        start()

        def came() -> list[str]:
            listed = self.call("windows_list")["windows"]
            return [w["id"] for w in listed if w["id"] not in before and w["held"] and w["tabs"]]

        new = wait(came, 10)
        words = [self.said(self.a, name) for name in ("notice", "window-banner")]
        need(new, f"{what}: no window came; A says {words}")
        if tabs is None:
            self.expect(f"{what}: its tabs", len(self.windows()[new[0]][1]), 1)
        else:
            self.settle(f"{what}: its tabs", lambda: self.tabs_of(new[0]), tabs)
        # It lies over A on the screen.
        drawn = need(wait(lambda: set(self.rig.visible_windows()) - shown, 10), f"{what}: the window does not show")
        for wid in drawn:
            send_wm_delete(self.a.env["DISPLAY"], wid)
        need(wait(lambda: not set(self.rig.visible_windows()) & drawn, 5), f"{what}: the window does not close")

    def ug6(self) -> None:
        for handle in (self.a, self.e):
            image = os.readlink(f"/proc/{need(handle.process, 'no process').pid}/exe")
            need(image.endswith(" (deleted)"), f"the window's program is still {image}")
        self.opens("New window", lambda: self.a.key("ctrl+shift+n"), None)
        self.opens(TAB_NEW, lambda: self.pick(self.a, "two", TAB_NEW), ["two"])
        self.opens(PROJECT_NEW, lambda: self.pick_project("alpha"), ["p1", "p2"])
        self.settle("A's tabs", lambda: self.tabs_of(self.wa), ["one", "three", "four", "q1", "q2"])
        self.shells_kept()

    def ug7(self) -> None:
        (self.programs / "boltty").rename(self.programs / "boltty.away")
        windows, tabs = set(self.windows()), self.tabs_of(self.wa)
        gone = f"{self.programs / 'boltty'} is not installed"
        need(gone not in self.said(self.a, "notice"), "A said so before anything was asked of it")
        self.pick(self.a, "three", TAB_NEW)
        self.settle_notice(self.a, gone)
        self.settle("A's tabs after three", lambda: self.tabs_of(self.wa), tabs)
        # The notice has these words already, and the same words again are not recorded anew.
        self.a.key("ctrl+shift+n")
        time.sleep(1)
        self.settle_notice(self.a, gone)
        self.expect("windows", set(self.windows()), windows)
        self.shells_kept()

    def ug8(self) -> None:
        windows, tabs = set(self.windows()), self.tabs_of(self.wa)
        gone = f"{self.programs / 'boltty'} is not installed"
        self.pick_project("beta")
        self.settle_notice(self.a, gone, "window-banner")
        text = self.said(self.a, "window-banner")
        need(
            text.startswith("beta was not moved: ") and text.endswith(". Everything is still here."),
            f"the banner says {text!r}",
        )
        self.settle("A's tabs after beta", lambda: self.tabs_of(self.wa), tabs)
        self.expect("windows", set(self.windows()), windows)
        self.shells_kept()

    def ug9(self) -> None:
        self.pick(self.e, "solo", TAB_NEW)

        def home() -> list[tuple[str, bool]]:
            listed = self.call("windows_list")["windows"]
            return [(w["state"], w["held"]) for w in listed if self.panes["solo"] in w["tabs"]]

        time.sleep(1.5)
        need(self.e.alive(), f"E closed; solo's window is {home()}")
        self.settle("solo's window is open and held", home, [("open", True)])
        self.settle_notice(self.e, f"{self.programs / 'boltty'} is not installed")
        self.settle("E's rows", lambda: self.rows(self.e), ["solo"])
        self.shells_kept()


def run(suite: Suite, checks: tuple[str, ...], case_of: type[Case], programs: Path, new: Path) -> None:
    """The checks of one part, in turn, on one server; a part whose first step fails ends there."""
    if not set(checks) & set(suite.selected):
        return
    with WindowRig(suite.check_folder(case_of.__name__.lower()), programs / "boltty", keep=suite.args.keep) as rig:
        case = case_of(rig, programs, new)
        try:
            case.set_up()
        except Fail as why:
            for check in checks:
                if check in suite.selected:
                    suite.record(check, "FAIL", f"set-up: {why}")
            return
        for check in checks:
            if not suite.run_check(check, getattr(case, check.lower())) and check == checks[0]:
                return


def main() -> int:
    parser = make_parser(__doc__.split("\n", 1)[0], ORDER)
    parser.add_argument("--old-bin", type=Path, help="folder of an earlier release's three programs")
    args = parser.parse_args()
    suite = Suite("gate-upgrade", "BOLTTY_UPGRADE_WORK", ORDER, NAMES, {}, args)
    new = suite.work / "new"
    shutil.copytree(suite.app.parent, new)
    if args.old_bin:
        old = suite.work / "old"
        old.mkdir(mode=0o700)
        for name in PROGRAMS:
            shutil.copy2(args.old_bin / name, old / name)
        run(suite, EARLIER, EarlierRelease, old, new)
    else:
        for check in EARLIER:
            suite.run_check(check, skipped)
    run(suite, SAME, SameBuild, suite.app.parent, new)
    return suite.finish()


def skipped() -> None:
    raise SkipCheck("needs --old-bin, an earlier release's programs")


if __name__ == "__main__":
    sys.exit(main())
