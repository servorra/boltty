#!/usr/bin/env python3
"""Gate for moving a project to another window: by its header, its menu and the palette, with its open files.

Usage: gate_project_move.py [--x11] [--part 1|2|3|4|5|6|7] [--app PATH] [--old-server PATH] [--fault NAME] [--only PM1,...]
                            [--keep] [--manual-ok]

Two windows of one server stand side by side in a private headless sway, or with --x11 on a private Xvfb (:300 up)
with mini_wm.py. Each part takes about a minute, and the parts can run beside each other. A holds project alpha (tabs a1 and a2) and beta (b1); B holds
gamma (g1) and Other (o1). By drag means: alpha's header taken to B's side tabs, above gamma, unless a check says
otherwise. "All there" means: every window's id, state and tab list as before, alpha before beta in A, alpha's files
open in A as they were, the unsaved text included.

Checks (expected values fixed before the implementation):

Parts 1 (PM1 to PM6) and 2 (PM7 to PM12), where it goes
  PM1  drag          B shows its drop line, from "window"; after: B's headers are alpha, gamma, Other and its rows a1
                     a2 g1 o1, A's beta; a1's split and ratio as before, the counter running in it with no number
                     missing, the same shells; A's record has a drag of project alpha that ended "dropped".
  PM2  drop-on-pane  Released over B's terminal: gamma, alpha, Other.
  PM3  join          B has an alpha tab x1: no drop line but side-project-join "alpha" over its header and its row;
                     after: one alpha header, its rows x1 a1 a2.
  PM4  folded        alpha folded in A is folded in B, with both its tabs.
  PM5  last-project  A with alpha alone: A ends with status 0 within 5 s, asks nothing though a file is unsaved, and is
                     not kept as closed; the file is unsaved in B.
  PM6  follow        a2 was the tab of alpha used last: B has the desktop's keyboard and shows a2, and a command typed
                     then runs in a2's shell.
  PM7  other         Other's header has neither menu item and starts no drag. With tab_groups none, and with
                     window_tabs all, neither the palette nor a header's menu has the move.
  PM8  menu-new      "Move project to new window": a third window, in front, holds alpha with its file, unsaved; A has
                     beta. (Not "in front" on X11: a window manager gives a new window the keyboard, and the gate's
                     small one does not.)
  PM9  menu-window   "Move project to window" lists B; chosen: gamma, alpha, Other, the file unsaved in B, B in front.
  PM10 palette       "Move project to new window" and "Move project to window: TITLE" for the project in use, neither
                     when that is Other; the second chosen moves alpha to B.
  PM11 top-tabs      With tabs on top, a tab's menu has both items; chosen on a1, a1 and a2 move and b1 stays.
  PM12 one-tab       A tab moved alone leaves its open file in A, as before 2.9.0.

Part 7, on GNOME (a private headless GNOME Shell; not with --x11)
  PM14 gnome-nothing B is a window of another server. Alpha dragged over the bare desktop and Esc, then released over B:
                     A keeps alpha and beta, and each drag ends "cancelled". Released over the desktop, having crossed
                     B: a third window holds alpha and has the keyboard, A has beta, the drag ends "nowhere". Beta, A's
                     last project, released there stays.
  PM13 gnome         By drag, back by menu, then to a new window: alpha goes where it should, and each time the window
                     that has it now has the keyboard.

Parts 3 (PM20 to PM23) and 4 (PM24 to PM27), what goes along
  PM20 files         Beside a1 three files, the second active, the third a preview: the same in B, in order, with the
                     active file's cursor, selection and first line; beside a2 its own file.
  PM21 unsaved       A file with tabs, quotes, 4 byte characters and no newline at its end, edited: the move leaves the
                     disk alone; Ctrl+S in B writes exactly the edited text (with the two settings that tidy a file when it is
                     saved turned off).
  PM22 undo          Three edits in three places: one Ctrl+Z in B gives the disk's text and a saved tab, and
                     Ctrl+Shift+Z all three edits again.
  PM23 hidden        A hidden editor is hidden in B with its 2 files, 1 unsaved; Show editor shows them.
  PM24 drafts        The text in a1's input and the draft in a2's compose box are in B; no shell got any of it.
  PM25 disk-changed  The file changes on disk after the edits began: B says "The file changed on disk." with Reload and
                     Keep mine, over the unsaved text.
  PM26 large         A file of 3 MiB with one edit, in a project of 40 tabs: all in B within 10 s, the text saved there
                     exact.
  PM27 private       A text in an unsaved file, an input and a compose box is in no file under the gate's folders after
                     a drag and a move by menu (the gate's own control records apart).

Parts 5 (PM40 to PM43) and 6 (PM44 to PM47), what does not go
  PM40 bad-file-drag A file of alpha cannot be read any more: no drag leaves A, A's window-banner says "alpha was not
                     moved: REASON. Everything is still here."; all there.
  PM41 bad-file-menu The same by menu: at no time is a tab of alpha in B.
  PM42 no-taker      By menu to B while B is stopped (SIGSTOP): the tabs go to B and are back within 13 s, all there,
                     with that banner; B running again does not get them.
  PM43 killed        The same, B killed once the tabs are there.
  PM44 stays         A with alpha alone, released over no window, and on X11 also Esc over B: all there, no banner, the
                     drag "nowhere" and "cancelled".
  PM45 other-server  A window on another instance shows neither line nor join and takes nothing; all there.
  PM46 old-server    On a server from before 2.9.0 (--old-server) neither menu, palette nor drag offers the move.
  PM47 late-file     The file can no longer be read once the drag is over B: B's notice says "alpha was not moved:
                     REASON.", the drag ends "cancelled", at no time is a tab of alpha in B; all there.

  PM48 on-nothing    Released over no window: a third window holds alpha with its file, unsaved; A has beta, B is as
                     before, the drag "nowhere".

Planted faults (BOLTTY_CONTROL_FAULT, a control-faults build), each failing exactly the checks named:
  project-files-stay, project-unsaved-lost PM5 PM8 PM9 PM21 PM22 PM23 PM25 PM26, the first also PM20 PM40
  PM41 PM47, both also PM48
  drop-on-nothing-ignored PM14 PM48         drag-cancel-tears-off PM14 PM45
  project-undo-many PM22                    project-join-apart PM3                 project-unfolds PM4
  project-not-followed PM6 PM9 PM13         project-other-moves PM7                project-timeout-ignored PM42 PM43
  project-moves-before-files PM40 PM41 PM47 project-drafts-lost PM24               parcel-in-log PM27
  project-cancel-loses-files PM44 PM45 PM47 PM48
  project-on-old-server PM46                drag-accepts-other-instance PM45

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last; a fault run always the second, saying whether the
fault was caught by exactly its checks.
"""

from __future__ import annotations

import base64
import contextlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from types import SimpleNamespace
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for _folder in (HERE, SCRIPTS, SCRIPTS / "side-tabs", SCRIPTS / "window-chrome"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import gate_window_drag as rigs
import gate_window_frame as frame
from side_window import make_repo
from windows_kit import MAIN_SCREEN, MINI_WM, RawConn, SkipCheck, Suite, WindowHandle, drawn, make_parser, need, wait

# Wide enough that side tabs, a terminal of 60 columns and an editor all fit, with bare desktop below the windows.
WIDTH, HEIGHT = 1500, 800
SCREEN_W, SCREEN_H = 3200, 950
A_AT, B_AT = (0, 0), (1600, 0)
NOWHERE = (800, 880)
BTN_RIGHT = 0x111
# The keysym of Esc, for GNOME's virtual keyboard.
ESCAPE = 0xFF1B
BACK_S = 13
TO_NEW, TO_WINDOW = "Move project to new window", "Move project to window"
KEPT = "kept-7391 "
QUIET = ["sleep", "600"]
NOTES = "alpha\nbeta\ngamma\ndelta\n"

FILES_LOST = ("PM5", "PM8", "PM9", "PM21", "PM22", "PM23", "PM25", "PM26", "PM48")
FAULTS: dict[str, tuple[str, ...]] = {
    # With no file in the parcel there is none that cannot be opened, so nothing stops those three moves.
    "project-files-stay": (*FILES_LOST, "PM20", "PM40", "PM41", "PM47"),
    "project-unsaved-lost": FILES_LOST,
    "project-undo-many": ("PM22",),
    "project-moves-before-files": ("PM40", "PM41", "PM47"),
    "project-join-apart": ("PM3",),
    "project-not-followed": ("PM6", "PM9", "PM13"),
    "project-other-moves": ("PM7",),
    "project-timeout-ignored": ("PM42", "PM43"),
    "project-unfolds": ("PM4",),
    "project-drafts-lost": ("PM24",),
    "project-cancel-loses-files": ("PM44", "PM45", "PM47", "PM48"),
    "project-on-old-server": ("PM46",),
    "drop-on-nothing-ignored": ("PM14", "PM48"),
    # Alpha stays either way in PM44, as A's only project, and in PM47, as one of its files cannot be opened.
    "drag-cancel-tears-off": ("PM14", "PM45"),
    "parcel-in-log": ("PM27",),
    "drag-accepts-other-instance": ("PM45",),
}


def use_size() -> None:
    """Gives the rigs of gate_window_drag.py this gate's window and screen sizes."""
    rigs.SWAY_CONFIG = rigs.SWAY_CONFIG.replace(f"{rigs.OUTPUT_W}x{rigs.OUTPUT_H}", f"{SCREEN_W}x{SCREEN_H}")
    # A window that asks for the keyboard gets it, as on a desktop that allows it, so a gate sees whether it asked.
    rigs.SWAY_CONFIG += "focus_on_window_activation focus\n"
    rigs.OUTPUT_W, rigs.OUTPUT_H = SCREEN_W, SCREEN_H
    rigs.X11_SCREEN_W, rigs.X11_SCREEN_H = SCREEN_W, SCREEN_H
    rigs.WIN_W, rigs.WIN_H = WIDTH, HEIGHT


class Desk:
    """The two windows, their tabs by name, and the hand that drives them on either platform."""

    def __init__(self, suite: Suite, check: str, **config: Any) -> None:
        self.x11 = rigs.PLATFORM == "x11"
        self.suite = suite
        settings = {"restore_layout": False, **config}
        self.rig = rigs.drag_rig(suite.check_folder(check), suite.app, config=settings, fault=suite.args.fault)
        if self.x11:
            log = self.rig.work / "wm.log"
            self.rig.procs.append(subprocess.Popen([sys.executable, "-I", str(MINI_WM), str(log)], env=self.rig.env))
            need(wait(lambda: log.exists() and "ready" in log.read_text(encoding="utf-8"), 5), "mini_wm starts")
        self.home: Path = self.rig.home
        for name in ("alpha", "beta", "gamma"):
            make_repo(self.home / name, "main")
        with (self.home / ".bashrc").open("a", encoding="utf-8") as rc:
            rc.write('[[ -f ~/start-dir ]] && cd "$(<~/start-dir)"\n')
        self.tabs: dict[str, str] = {}
        self.at: dict[str, tuple[int, int]] = {}
        self.windows: dict[str, str] = {}

    # ------------------------------------------------------------ setting up

    def open(self, a: tuple[str, ...], b: tuple[str, ...], by_key: bool = False) -> None:
        """Starts A and B with these tabs; a tab's first letter names its project (x is another tab of alpha)."""
        self.a = self.launch("a", A_AT)
        self.fill(self.a, a, by_key)
        self.b = self.launch("b", B_AT)
        self.fill(self.b, b)

    def launch(self, name: str, at: tuple[int, int], instance: str | None = None) -> WindowHandle:
        handle = self.rig.launch(name, *at, instance=instance)
        self.at[str(handle.record_path)] = at
        if self.rig_config("window_tabs") != "all":
            self.windows[name] = rigs.window_of(handle)
        return handle

    @property
    def owner(self) -> RawConn:
        return need(self.rig.owner, "an owner connection")

    def fill(self, handle: WindowHandle, names: tuple[str, ...], by_key: bool = False) -> None:
        """Gives `handle` the tabs `names` in this order in place of its first one, their projects drawn and open.
        With `by_key` the window opens them itself, so their shells mark their prompts and have an input."""
        # A window that shows every tab has no list of its own, and every tab there is.
        window = None if self.rig_config("window_tabs") == "all" else rigs.window_of(handle)
        first = rigs.first_tab(self.owner, window) if window else self.owner.call(3, "workspace_get")["groups"][0]["focus"]
        folders = {"a": "alpha", "x": "alpha", "b": "beta", "g": "gamma", "o": ""}
        for name in names:
            folder = str(self.home / folders[name[0]])
            if by_key:
                tab = self.tab_by_key(handle, folder)
            else:
                tab = self.owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
                self.owner.call(1, "run", tab_id=tab, argv=["bash", "-i"], cwd=folder)
                if window:
                    self.owner.call(3, "tab_move", tab_id=tab, window=window)
            self.owner.call(3, "tab_rename", tab_id=tab, name=name)
            self.tabs[name] = tab
        self.owner.call(1, "close_tab", tab_id=first)
        if self.rig_config("tab_style") == "vertical" and self.rig_config("tab_groups") == "project":
            want = list(dict.fromkeys(folders[name[0]] or "Other" for name in names))
            need(wait(lambda: self.headers(handle) == want, 15), f"setup: headers {self.headers(handle)}, want {want}")
            for project in want:
                self.fold(handle, project, False)

    def tab_by_key(self, handle: WindowHandle, folder: str) -> str:
        """The tab Ctrl+Shift+T opens in `handle`, its shell in `folder`."""
        (self.home / "start-dir").write_text(folder, encoding="utf-8")
        window = rigs.window_of(handle)

        def held() -> list[str]:
            return next(tabs for found, _, tabs in rigs.placement(self.owner) if found == window)

        before = held()
        self.focus(handle)
        self.key("ctrl+shift+t")
        tab = need(wait(lambda: next(iter(set(held()) - set(before)), None), 8), "setup: Ctrl+Shift+T opens a tab")
        need(wait(lambda: (rigs_drawn(handle, "command-input") or {}).get("takes_keys"), 10), "setup: its input")
        (self.home / "start-dir").unlink()
        return tab

    def rig_config(self, key: str) -> Any:
        return json.loads(self.rig.config_path.read_text(encoding="utf-8")).get(key)

    # ------------------------------------------------------------ the hand

    def focus(self, handle: WindowHandle) -> None:
        self.rig.focus(handle)

    def key(self, *chords: str) -> None:
        for chord in chords:
            if self.x11:
                # Not with --clearmodifiers: that lets go of a mouse button held for a drag as well.
                self.rig.xdotool("key", chord)
            else:
                *mods, name = chord.split("+")
                command = ["wtype", "-s", "200"]
                for mod in mods:
                    command += ["-M", mod]
                command += ["-k", name]
                for mod in reversed(mods):
                    command += ["-m", mod]
                subprocess.run(command, env=self.rig.env, check=True)
            time.sleep(0.15)

    def type(self, text: str) -> None:
        if self.x11:
            self.rig.xdotool("type", "--delay", "15", "--", text)
        else:
            subprocess.run(["wtype", "-s", "200", "-d", "15", "--", text], env=self.rig.env, check=True)
        time.sleep(0.2)

    def point(self, x: int, y: int) -> None:
        if self.x11:
            self.rig.xdotool("mousemove", str(x), str(y))
        else:
            self.rig.pointer.move(x, y)

    def button(self, down: bool, right: bool = False) -> None:
        if self.x11:
            self.rig.xdotool("mousedown" if down else "mouseup", "3" if right else "1")
            return
        pointer = self.rig.pointer
        state = self.rig.pressed if down else self.rig.released
        pointer.pointer.button(int(time.monotonic() * 1000) & 0xFFFFFFFF, BTN_RIGHT if right else self.rig.btn_left, state)
        pointer.pointer.frame()
        pointer.display.roundtrip()

    def middle(self, handle: WindowHandle, box: list[int], down: float = 0.5) -> tuple[int, int]:
        """The point of the screen in the middle of `box`, `down` of its height down."""
        left, top = self.at[str(handle.record_path)]
        return left + int(box[0] + box[2] / 2), top + int(box[1] + box[3] * down)

    def click(self, handle: WindowHandle, box: list[int], right: bool = False) -> None:
        self.point(*self.middle(handle, box))
        time.sleep(0.1)
        self.button(True, right)
        self.button(False, right)
        time.sleep(0.25)

    def drag(self, start: tuple[int, int], end: tuple[int, int], over: Callable[[], None] | None = None,
             escape: bool = False) -> None:
        """Presses at `start`, goes to `end`, calls `over` there, then releases, after Esc when asked."""
        self.point(*start)
        time.sleep(0.1)
        self.button(True)
        far = max(abs(end[0] - start[0]), abs(end[1] - start[1]), 1)
        # Small steps where the drag begins and ends, large ones between.
        ways = [*range(4, min(40, far), 4), *range(40, far - 40, 40), *range(max(far - 40, 0), far, 8), far]
        for way in ways:
            self.point(start[0] + (end[0] - start[0]) * way // far, start[1] + (end[1] - start[1]) * way // far)
            time.sleep(0.012)
        time.sleep(0.4)
        if over is not None:
            over()
        if escape:
            self.key("Escape")
        self.button(False)
        time.sleep(0.3)

    # ------------------------------------------------------------ the side tabs

    def headers(self, handle: WindowHandle) -> list[str]:
        return [str(group["project"]) for group in handle.side_groups()]

    def header(self, handle: WindowHandle, project: str) -> dict[str, Any]:
        found = wait(lambda: next((g for g in handle.side_groups() if g["project"] == project), None), 5)
        return need(found, f"no header {project} among {self.headers(handle)}")

    def rows(self, handle: WindowHandle, project: str | None = None) -> list[str]:
        return [str(row["text"]) for row in handle.side_rows() if project in (None, row.get("group"))]

    def fold(self, handle: WindowHandle, project: str, folded: bool) -> None:
        if bool(self.header(handle, project).get("folded")) != folded:
            self.click(handle, self.header(handle, project)["box"])
        need(wait(lambda: bool(self.header(handle, project).get("folded")) == folded, 3),
             f"setup: {project} folded is not {folded}")

    def show(self, handle: WindowHandle, name: str) -> None:
        """Shows tab `name` with a click on its row, the keyboard then in its terminal."""
        row = need(wait(lambda: next((r for r in handle.side_rows() if r["text"] == name), None), 5), f"setup: no row {name}")
        self.focus(handle)
        self.click(handle, row["box"])
        need(wait(lambda: self.shown(handle) == self.tabs[name], 3), f"setup: {name} is not shown")
        pane = need(wait(lambda: rigs_drawn(handle, "pane"), 3), "setup: no pane")
        self.click(handle, [pane["box"][0], pane["box"][1], pane["box"][2], pane["box"][3] // 2])

    def shown(self, handle: WindowHandle) -> str | None:
        """The tab id of the row `handle` marks as the shown one."""
        checked = [c["box"] for c in handle.controls() if c.get("group") == "side-tabs" and c.get("checked") is True]
        for row in handle.side_rows():
            x, y = row["box"][0] + row["box"][2] / 2, row["box"][1] + row["box"][3] / 2
            if any(b[0] <= x < b[0] + b[2] and b[1] <= y < b[1] + b[3] for b in checked):
                return next((tab for name, tab in self.tabs.items() if name == row["text"]), None)
        return None

    def lands(self, handle: WindowHandle, headers: list[str], why: str = "") -> None:
        need(wait(lambda: self.headers(handle) == headers, 5), f"{why}headers {self.headers(handle)}, want {headers}")

    def take(self, to: tuple[int, int] | None = None, over: Callable[[], None] | None = None, **more: Any) -> None:
        """Drags alpha's header from A to `to`, or to the place above gamma in B."""
        self.focus(self.a)
        goal = to or self.middle(self.b, self.header(self.b, "gamma")["box"], 0.2)
        self.drag(self.middle(self.a, self.header(self.a, "alpha")["box"]), goal, over, **more)

    # ------------------------------------------------------------ menus and the palette

    def menu(self, handle: WindowHandle, project: str) -> list[dict[str, Any]]:
        """Right-clicks a header; the items of the menu that opens, none when none does within 1.5 s."""
        self.focus(handle)
        self.click(handle, self.header(handle, project)["box"], right=True)
        return wait(lambda: handle.controls("project-menu"), 1.5) or []

    def pick(self, handle: WindowHandle, screen: str, label: str) -> None:
        item = wait(lambda: item_of(handle.controls(screen), label), 3)
        found = [control["label"] for control in handle.controls(screen)]
        self.click(handle, need(item, f"no {label!r} on {screen}: {found}")["box"])

    def to_window(self) -> None:
        """Moves alpha from A to B by its header's menu."""
        need(item_of(self.menu(self.a, "alpha"), TO_WINDOW), f"alpha's menu has no {TO_WINDOW!r}")
        self.pick(self.a, "project-menu", TO_WINDOW)
        self.pick(self.a, "move-to-window", self.title("b"))

    def title(self, name: str) -> str:
        windows = self.owner.call(3, "windows_list")["windows"]
        return str(next(w["title"] for w in windows if w["id"] == self.windows[name]))

    def palette(self, handle: WindowHandle, words: str) -> list[str]:
        self.focus(handle)
        self.key("ctrl+shift+p")
        need(wait(lambda: handle.controls("palette"), 3), "the palette opens")
        self.type(words)
        time.sleep(0.5)
        return [str(control["label"]) for control in handle.controls("palette") if control["kind"] == "palette-row"]

    # ------------------------------------------------------------ the editor and the inputs

    def edit(self, name: str, text: str | None = None, preview: bool = False) -> Path:
        """Opens alpha's file `name` in A beside the shown tab, written first when `text` is given."""
        path = self.home / "alpha" / name
        if text is not None:
            path.write_bytes(text.encode())
        self.key("ctrl+shift+o")
        self.type(f"alpha/{name}")
        self.key("Return")
        need(wait(lambda: any(tab[0] == name and tab[3] for tab in files(self.a)), 8), f"setup: {name} opens: {files(self.a)}")
        time.sleep(0.3)
        return path

    def write(self, text: str = KEPT) -> None:
        """Types `text` at the start of the open file."""
        body = need(rigs_drawn(self.a, "editor-text"), "setup: the editor's text")
        self.click(self.a, [body["box"][0] + 60, body["box"][1], 40, 40])
        self.key("ctrl+Home")
        self.type(text)
        need(wait(lambda: lines(self.a)[:1] and lines(self.a)[0].startswith(text), 3), f"setup: typed text: {lines(self.a)[:1]}")

    def unsaved_in(self, handle: WindowHandle, name: str = "notes.txt", start: str = KEPT) -> None:
        """`handle` shows the file `name`, unsaved, with the text typed at its start."""
        need(wait(lambda: any(t[0] == name and t[1] for t in files(handle)), 6), f"{name} is not unsaved: {files(handle)}")
        need(wait(lambda: lines(handle)[:1] and lines(handle)[0].startswith(start), 3), f"its text: {lines(handle)[:1]}")

    # ------------------------------------------------------------ the server and the whole

    def send(self, name: str, text: str) -> None:
        self.owner.call(3, "input", tab_id=self.tabs[name], data=base64.b64encode(text.encode()).decode())

    def text(self, tab: str) -> str:
        """Everything the terminal `tab` holds, scrolled off or not."""
        held: list[str] = []
        while True:
            page = self.owner.call(3, "history", tab_id=tab, offset=len(held), limit=500).get("lines") or []
            held += [line if isinstance(line, str) else str(line.get("text", "")) for line in page]
            if len(page) < 500:
                break
        return "\n".join(held + [str(line) for line in self.owner.call(4, "screen", tab_id=tab)["lines"]])

    def pid(self, name: str) -> str:
        mark = self.home / f"pid-{name}-{time.monotonic_ns()}"
        self.send(name, f"echo $$ > {mark}\n")
        need(wait(lambda: mark.exists() and mark.read_text(encoding="utf-8").strip(), 8), f"the shell of {name} answers")
        return mark.read_text(encoding="utf-8").strip()

    def holds(self, name: str) -> list[str]:
        """The names of the tabs window `name` holds, by the server."""
        by_id = {tab: known for known, tab in self.tabs.items()}
        return next(([by_id.get(t, t) for t in tabs] for w, _, tabs in rigs.placement(self.owner) if w == self.windows[name]), [])

    def holder(self) -> str:
        """Which window has the desktop's keyboard: "A", "B", "another" or "none"."""
        if self.x11:
            found = self.rig.xdotool("getwindowfocus", "getwindowpid").split()
            pid = int(found[-1]) if found else None
        else:
            pid = focused_pid(json.loads(self.rig.swaymsg("-t", "get_tree") or "{}"))
        names = {None: "none", self.a.process.pid: "A", self.b.process.pid: "B"}
        return names.get(pid, "another")

    def in_front(self, name: str) -> None:
        need(wait(lambda: self.holder() == name, 5), f"window {name} should have the keyboard, it is with {self.holder()}")

    def banner(self, handle: WindowHandle) -> str:
        return str((rigs_drawn(handle, "window-banner") or {}).get("text") or "")

    def said_why(self, handle: WindowHandle) -> None:
        says = re.compile(r"alpha was not moved: \S.*\. Everything is still here\.")
        need(wait(lambda: says.search(self.banner(handle)), 3), f"A's banner says {self.banner(handle)!r}")

    def ended(self, outcome: str) -> None:
        line = need(wait(lambda: rigs.ended(self.a), 4), f"A recorded no end of the drag: {rigs.drag_lines(self.a)}")
        need((line.get("project"), line.get("outcome")) == ("alpha", outcome), f"the drag's end is {line}, want {outcome}")

    @contextmanager
    def nothing_moves(self, seconds: float = 5.0) -> Iterator[None]:
        """What runs inside may move nothing for good: within `seconds` after it, all is there."""
        before, headers, opened = rigs.placement(self.owner), self.headers(self.a), files(self.a)
        yield
        need(wait(lambda: rigs.placement(self.owner) == before, seconds, 0.2),
             f"the windows are {rigs.placement(self.owner)}, were {before}")
        need(wait(lambda: self.headers(self.a) == headers, 3), f"A's headers {self.headers(self.a)}, were {headers}")
        need(wait(lambda: files(self.a) == opened, 3), f"A's files {files(self.a)}, were {opened}")
        if any(tab[1] for tab in opened):
            self.unsaved_in(self.a)

    @contextmanager
    def never_in_b(self) -> Iterator[None]:
        """Reads the server's list without a pause meanwhile: B never holds a tab of alpha."""
        mine, stop, seen = {self.tabs["a1"], self.tabs["a2"]}, threading.Event(), []
        conn = RawConn(self.rig.sock)
        conn.auth(Path(f"{self.rig.sock}.owner").read_text(encoding="utf-8").strip())

        def read() -> None:
            while not stop.is_set():
                seen.extend(tabs for window, _, tabs in rigs.placement(conn)
                            if window != self.windows["a"] and mine & set(tabs))
                time.sleep(0.002)

        reader = threading.Thread(target=read)
        reader.start()
        try:
            yield
            time.sleep(1)
        finally:
            stop.set()
            reader.join(10)
            conn.close()
        need(not seen, f"tabs of alpha were in another window for {len(seen)} readings")

    def close(self) -> None:
        self.rig.close()


def item_of(controls: list[dict[str, Any]], label: str) -> dict[str, Any] | None:
    return next((control for control in controls if control["label"] == label and control.get("enabled", True)), None)


def rigs_drawn(handle: WindowHandle, name: str) -> dict[str, Any] | None:
    """The first landmark `name` that is drawn now."""
    return next((line for _, line in sorted(handle.landmark_lines(name).items()) if drawn(line)), None)


def files(handle: WindowHandle) -> list[tuple[str, bool, bool, bool]]:
    """The drawn editor tabs in order: name, unsaved, preview, active."""
    return [(str(t["text"]), bool(t.get("unsaved")), bool(t.get("preview")), bool(t.get("active")))
            for _, t in sorted(handle.landmark_lines("editor-tab").items()) if drawn(t)]


def lines(handle: WindowHandle) -> list[str]:
    return list((rigs_drawn(handle, "editor-text") or {}).get("lines") or [])


def focused_pid(node: dict[str, Any]) -> int | None:
    if node.get("focused") and node.get("pid"):
        return int(node["pid"])
    inner = (focused_pid(child) for child in node.get("nodes", []) + node.get("floating_nodes", []))
    return next((pid for pid in inner if pid), None)


@contextmanager
def desk(suite: Suite, check: str, a: tuple[str, ...] | None = None, b: tuple[str, ...] | None = None,
         by_key: bool = False, **config: Any) -> Iterator[Desk]:
    made = Desk(suite, check, **config)
    try:
        made.open(a or ("a1", "a2", "b1"), b or ("g1", "o1"), by_key)
        yield made
    finally:
        made.close()


@contextmanager
def with_notes(suite: Suite, check: str, **more: Any) -> Iterator[Desk]:
    """The two windows with notes.txt open beside a1, unsaved."""
    with desk(suite, check, **more) as d:
        d.show(d.a, "a1")
        d.edit("notes.txt", NOTES)
        d.write()
        d.unsaved_in(d.a)
        yield d


# ---------------------------------------------------------------- part 1, where it goes


def pm1(suite: Suite) -> None:
    with desk(suite, "PM1") as d:
        pids = [d.pid("a1"), d.pid("a2")]
        # a1 gets a second pane below it, where a counter runs; side by side the two would leave the side tabs no room.
        pane = d.owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
        count = "i=0; while :; do i=$((i+1)); echo CNT-$i; sleep 0.05; done"
        d.owner.call(1, "run", tab_id=pane, argv=["bash", "-c", count], cwd=str(d.home / "alpha"))
        view = d.owner.call(3, "workspace_get")
        layout = {"Split": {"axis": "Rows", "ratio": 0.3, "first": {"Leaf": d.tabs["a1"]}, "second": {"Leaf": pane}}}
        groups = [{**g, "layout": layout} if g["focus"] == d.tabs["a1"] else g for g in view["groups"] if g["focus"] != pane]
        d.owner.call(3, "workspace_set", revision=view["revision"], groups=groups, active=0)
        need(wait(lambda: d.holds("a") == ["a1", "a2", "b1"], 5), f"setup: A holds {d.holds('a')}")
        line: list[Any] = []
        d.take(over=lambda: line.append(rigs_drawn(d.b, "side-drop-line")))
        need(line[0] and line[0].get("from") == "window", f"B's drop line over the gap above gamma: {line[0]}")
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        d.lands(d.a, ["beta"], "A's ")
        need(wait(lambda: d.rows(d.b) == ["a1", "a2", "g1", "o1"], 3), f"B's rows {d.rows(d.b)}")
        after = {g["focus"]: g for g in d.owner.call(3, "workspace_get")["groups"]}
        need(after[d.tabs["a1"]]["layout"] == layout, f"a1's split is {after[d.tabs['a1']]['layout']}, was {layout}")
        need([d.pid("a1"), d.pid("a2")] == pids, "a moved tab has another shell")
        time.sleep(0.5)
        numbers = [int(n) for n in re.findall(r"^CNT-(\d+)$", d.text(pane), re.MULTILINE)]
        need(numbers == list(range(1, len(numbers) + 1)) and len(numbers) > 40, f"the counter: {numbers[:3]}..{numbers[-3:]}")
        d.ended("dropped")


def pm2(suite: Suite) -> None:
    with desk(suite, "PM2") as d:
        d.take(d.middle(d.b, need(rigs_drawn(d.b, "pane"), "B's pane")["box"]))
        d.lands(d.b, ["gamma", "alpha", "Other"], "B's ")


def pm3(suite: Suite) -> None:
    with desk(suite, "PM3", b=("g1", "x1", "o1")) as d:
        over: list[Any] = []
        d.take(over=lambda: over.extend([rigs_drawn(d.b, "side-drop-line"), rigs_drawn(d.b, "side-project-join")]))
        need(over[0] is None, f"a drop line although alpha is there: {over[0]}")
        need(over[1] and over[1].get("project") == "alpha", f"side-project-join is {over[1]}")
        head = d.header(d.b, "alpha")["box"]
        row = next(r["box"] for r in d.b.side_rows() if r["text"] == "x1")
        # The boxes of before the drop may have moved by now, so the edge's height is what is compared.
        need(over[1]["box"][3] >= head[3] + row[3] - 4, f"the edge {over[1]['box']} is around header {head} and row {row}")
        need(wait(lambda: d.rows(d.b, "alpha") == ["x1", "a1", "a2"], 5), f"alpha in B: {d.rows(d.b, 'alpha')}")
        d.lands(d.b, ["gamma", "alpha", "Other"], "B's ")


def pm4(suite: Suite) -> None:
    with desk(suite, "PM4") as d:
        d.show(d.a, "b1")
        d.fold(d.a, "alpha", True)
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        need(d.holds("b") == ["a1", "a2", "g1", "o1"], f"B holds {d.holds('b')}")
        time.sleep(1)
        need(d.header(d.b, "alpha").get("folded") is True, "alpha is open in B")


def pm5(suite: Suite) -> None:
    with with_notes(suite, "PM5", a=("a1", "a2")) as d:
        d.take()
        need(wait(lambda: d.a.process.poll() is not None, 5), f"A still runs; close-notice: {rigs_drawn(d.a, 'close-notice')}")
        need(d.a.process.returncode == 0, f"A ended with status {d.a.process.returncode}")
        need(d.windows["a"] not in [w for w, _, _ in rigs.placement(d.owner)], "A is kept in the server's list")
        d.unsaved_in(d.b)


def pm6(suite: Suite) -> None:
    with desk(suite, "PM6") as d:
        for name in ("a1", "a2", "b1"):
            d.show(d.a, name)
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        d.in_front("B")
        need(wait(lambda: d.shown(d.b) == d.tabs["a2"], 3), f"B shows {d.shown(d.b)}, want a2 ({d.tabs['a2']})")
        time.sleep(0.5)
        d.type("echo typed-$((40+2))")
        d.key("Return")
        need(wait(lambda: "typed-42" in d.text(d.tabs["a2"]), 4), "what was typed did not reach a2's shell")


def offers(labels: list[str]) -> list[str]:
    return [label for label in labels if label.startswith((TO_NEW, TO_WINDOW))]


def pm7(suite: Suite) -> None:
    with desk(suite, "PM7") as d:
        need(len(offers([c["label"] for c in d.menu(d.b, "gamma")])) == 2, "gamma's menu has no move, so Other's proves nothing")
        d.key("Escape")
        need(not offers([c["label"] for c in d.menu(d.b, "Other")]), "Other's menu offers the move")
        d.key("Escape")
        with d.nothing_moves():
            d.focus(d.b)
            d.drag(d.middle(d.b, d.header(d.b, "Other")["box"]), d.middle(d.a, d.header(d.a, "alpha")["box"], 0.2))
        need(not rigs.started_out(d.b), "Other's header can be dragged")
    with desk(suite, "PM7-flat", tab_groups="none") as d:
        need(not offers(d.palette(d.a, "Move project")), "with tab_groups none the palette offers the move")
    made = Desk(suite, "PM7-all", window_tabs="all")
    try:
        made.a = made.launch("a", A_AT)
        made.fill(made.a, ("a1", "g1"))
        need(not offers([c["label"] for c in made.menu(made.a, "alpha")]), "with window_tabs all the menu offers the move")
        made.key("Escape")
        need(not offers(made.palette(made.a, "Move project")), "with window_tabs all the palette offers the move")
    finally:
        made.close()


def in_third_window(d: Desk) -> None:
    """A third window, in front, holds alpha with its file, unsaved, and A has beta."""
    folder, name = d.a.record_path.parent, d.a.record_path.name
    # A window started by another writes its record beside that one's, with a number at the end.
    record = need(wait(lambda: next((p for p in folder.glob(f"{name}.*") if p.suffix[1:].isdigit()), None), 10),
                  "no third window")
    third = WindowHandle(d.a.env, record, None, "", d.owner)
    d.at[str(record)] = (0, 0)
    need(wait(lambda: third.screen(MAIN_SCREEN), 15), "the third window draws")
    d.lands(third, ["alpha"], "the new window's ")
    d.lands(d.a, ["beta"], "A's ")
    d.unsaved_in(third)
    if not d.x11:
        d.in_front("another")


def pm8(suite: Suite) -> None:
    with with_notes(suite, "PM8") as d:
        need(item_of(d.menu(d.a, "alpha"), TO_NEW), f"alpha's menu has no {TO_NEW!r}")
        d.pick(d.a, "project-menu", TO_NEW)
        in_third_window(d)


def pm9(suite: Suite) -> None:
    with with_notes(suite, "PM9") as d:
        d.to_window()
        d.lands(d.b, ["gamma", "alpha", "Other"], "B's ")
        d.lands(d.a, ["beta"], "A's ")
        d.unsaved_in(d.b)
        d.in_front("B")


def pm10(suite: Suite) -> None:
    with desk(suite, "PM10") as d:
        d.show(d.b, "o1")
        need(not offers(d.palette(d.b, "Move project")), "with Other in use the palette offers the move")
        d.key("Escape")
        d.show(d.a, "a1")
        label = f"{TO_WINDOW}: {d.title('b')}"
        found = offers(d.palette(d.a, "Move project"))
        need(sorted(found) == sorted([TO_NEW, label]), f"the palette's rows {found}, want {[TO_NEW, label]}")
        d.pick(d.a, "palette", label)
        d.lands(d.b, ["gamma", "alpha", "Other"], "B's ")


def pm11(suite: Suite) -> None:
    with desk(suite, "PM11", tab_style="horizontal") as d:
        tab = need(wait(lambda: next((c for c in d.a.controls() if c["kind"] == "tab" and c["label"].startswith("a1")), None), 5),
                   "setup: tab a1")
        d.focus(d.a)
        d.click(d.a, tab["box"], right=True)
        need(wait(lambda: d.a.controls("tab-menu"), 3), "setup: a1's menu opens")
        found = offers([c["label"] for c in d.a.controls("tab-menu")])
        need(sorted(found) == sorted([TO_NEW, TO_WINDOW]), f"a1's menu has {found}")
        d.pick(d.a, "tab-menu", TO_WINDOW)
        d.pick(d.a, "move-to-window", d.title("b"))
        need(wait(lambda: sorted(d.holds("b")) == ["a1", "a2", "g1", "o1"], 5), f"B holds {d.holds('b')}")
        need(d.holds("a") == ["b1"], f"A holds {d.holds('a')}")


def pm12(suite: Suite) -> None:
    with with_notes(suite, "PM12") as d:
        d.owner.call(3, "tab_move", tab_id=d.tabs["a1"], window=d.windows["b"])
        need(wait(lambda: d.holds("b") == ["g1", "o1", "a1"], 5), f"B holds {d.holds('b')}")
        d.unsaved_in(d.a)
        time.sleep(1)
        need(not files(d.b), f"the tab's file went along: {files(d.b)}")


@contextmanager
def gnome_desk(suite: Suite, check: str, apart: bool = False) -> Iterator[SimpleNamespace]:
    """A private GNOME with window A (alpha, beta) in front and window B (gamma) beside it; `apart` gives B a server of
    its own, and only its first tab."""
    missing = [tool for tool in frame.NEEDS[frame.Gnome] if not shutil.which(tool)]
    if missing:
        raise SkipCheck(f"{', '.join(missing)} not installed")
    # Two windows side by side, each wide enough for its side tabs.
    frame.MONITOR, size, places = (2040, 900), (980, 700), {"a": (20, 60), "b": (1030, 60)}
    work = suite.check_folder(check)
    # The harness makes its folders itself, and closes what an unfinished start has begun.
    desktop = frame.Gnome.__new__(frame.Gnome)
    try:
        desktop.__init__(work, suite.app, suite.args.fault)
        for name in ("alpha", "beta", "gamma"):
            make_repo(work / "home" / name, "main")
        config = work / "config/boltty/project.json"
        config.write_text(json.dumps({
            "post_ai": False, "tab_style": "vertical", "tab_groups": "project", "tools_panel": "off",
            "restore_layout": False, "animations": False, "cursor_blink": "off", "ask_before_closing": False,
        }), encoding="utf-8")
        sock = work / "project.sock"

        def window(name: str, sock: Path = sock) -> frame.Window:
            record = work / f"controls-{name}.jsonl"
            fault = {"BOLTTY_CONTROL_FAULT": suite.args.fault} if suite.args.fault else {}
            process = desktop.start(str(suite.app), "--socket", str(sock), "--config", str(config), "--size",
                                    f"{size[0]}x{size[1]}", BOLTTY_CONTROL_RECORD=str(record), **fault)
            made = frame.Window(desktop, process, WindowHandle(desktop.env, record, process, "", None), config)
            need(wait(lambda: made.control("Settings"), 20), f"window {name} draws")
            made.settle(places[name])
            return made

        def project(at: frame.Window, name: str) -> dict[str, Any] | None:
            return next((g for g in at.handle.side_groups() if g["project"] == name), None)

        def holds(at: frame.Window, *names: str) -> None:
            def shown() -> list[str]:
                return [str(group["project"]) for group in at.handle.side_groups()]

            need(wait(lambda: shown() == list(names), 6), f"projects {shown()}, want {list(names)}")

        def fill(at: frame.Window, *names: str) -> None:
            group = rigs.window_of(at.handle)
            first = rigs.first_tab(owner, group)
            for name in names:
                tab = owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
                owner.call(1, "run", tab_id=tab, argv=["bash", "-i"], cwd=str(work / "home" / name))
                owner.call(3, "tab_move", tab_id=tab, window=group)
            owner.call(1, "close_tab", tab_id=first)
            holds(at, *names)

        def front(pid: int, how: str) -> None:
            def focused() -> int:
                return int(desktop.ask("global.display.focus_window?.get_pid() ?? 0") or 0)

            need(wait(lambda: focused() == pid, 4), f"{how}: process {pid} should have the keyboard, {focused()} has it")

        def by_menu(at: frame.Window, item: str) -> None:
            at.click_box(need(project(at, "alpha"), "alpha's header")["box"], frame.RIGHT)
            found = need(wait(lambda: item_of(at.handle.controls("project-menu"), item), 3), f"alpha's menu has {item!r}")
            at.click_box(found["box"])

        a = window("a")
        owner = RawConn(sock)
        owner.auth(Path(f"{sock}.owner").read_text(encoding="utf-8").strip())
        fill(a, "alpha", "beta")
        if apart:
            b = window("b", work / "apart.sock")
        else:
            b = window("b")
            fill(b, "gamma")
        a.settle(places["a"])
        a.click_box(need(rigs_drawn(a.handle, "pane"), "A's pane")["box"])
        front(a.process.pid, "setup")

        def carry(name: str, *way: tuple[int, int], escape: bool = False) -> None:
            """Takes A's project `name` through the points of `way` and releases it at the last, after Esc when asked."""
            head = need(project(a, name), f"{name}'s header")["box"]
            at = (places["a"][0] + head[0] + 60, places["a"][1] + head[1] + head[3] // 2)
            desktop.point(*at)
            desktop.press(True)
            for end in way:
                for step in range(1, 25):
                    desktop.point(*(at[n] + (end[n] - at[n]) * step // 24 for n in (0, 1)))
                at = end
            time.sleep(0.4)
            if escape:
                desktop.ask(f"gate.chord([{ESCAPE}])")
                time.sleep(0.3)
            desktop.press(False)

        def third_in_front(how: str) -> None:
            known = {a.process.pid, b.process.pid}
            third = wait(lambda: next((int(pid) for pid in desktop.ask(
                "global.get_window_actors().map(actor => actor.meta_window.get_pid())") or [] if pid not in known), None), 10)
            front(need(third, f"{how}: a third window opens"), how)

        yield SimpleNamespace(a=a, b=b, places=places, project=project, holds=holds, front=front, by_menu=by_menu,
                              carry=carry, third_in_front=third_in_front, owner=owner)
    finally:
        if hasattr(desktop, "procs"):
            desktop.close()


def pm13(suite: Suite) -> None:
    with gnome_desk(suite, "PM13") as d:
        over = need(d.project(d.b, "gamma"), "gamma's header")["box"]
        d.carry("alpha", (d.places["b"][0] + over[0] + 60, d.places["b"][1] + over[1] + 4))
        d.holds(d.b, "alpha", "gamma")
        d.front(d.b.process.pid, "by drag")

        d.by_menu(d.b, TO_WINDOW)
        listed = need(wait(lambda: d.b.handle.controls("move-to-window"), 3), "the list of windows opens")
        d.b.click_box(listed[0]["box"])
        d.holds(d.a, "beta", "alpha")
        d.front(d.a.process.pid, "by menu")

        d.by_menu(d.a, TO_NEW)
        d.holds(d.a, "beta")
        d.third_in_front("to a new window")


def pm14(suite: Suite) -> None:
    with gnome_desk(suite, "PM14", apart=True) as d:
        # Bare desktop below the two windows, and the middle of B.
        desktop, over_b = (600, 850), (d.places["b"][0] + 490, d.places["b"][1] + 350)

        def ends(name: str, want: str, *way: tuple[int, int], escape: bool = False) -> None:
            before = len(rigs.drag_lines(d.a.handle))
            d.carry(name, *way, escape=escape)
            lines = wait(lambda: rigs.drag_lines(d.a.handle)[before + 1:], 5)
            outcomes = [line.get("outcome") for line in need(lines, f"{name}'s drag {way} has no end in A's record")]
            need(outcomes == [want], f"{name}'s drag through {way} ended {outcomes}, want {want}")

        for way in ({"way": (desktop,), "escape": True}, {"way": (over_b,), "escape": False}):
            tabs = rigs.placement(d.owner)
            ends("alpha", "cancelled", *way["way"], escape=way["escape"])
            # A wrong new window gets 3 s to show.
            time.sleep(3)
            need(rigs.placement(d.owner) == tabs, f"{way} moved something: {rigs.placement(d.owner)}, was {tabs}")
        ends("alpha", "nowhere", over_b, desktop)
        d.holds(d.a, "beta")
        d.third_in_front("dropped on the desktop")
        tabs = rigs.placement(d.owner)
        ends("beta", "nowhere", desktop)
        time.sleep(3)
        need(rigs.placement(d.owner) == tabs, f"A's last project moved: {rigs.placement(d.owner)}, was {tabs}")


# ---------------------------------------------------------------- part 2, what goes along


def pm20(suite: Suite) -> None:
    with desk(suite, "PM20") as d:
        long = "".join(f"line {n}\n" for n in range(1, 301))
        d.show(d.a, "a2")
        d.edit("four.txt", "four\n")
        d.show(d.a, "a1")
        for name in ("one.txt", "two.txt"):
            d.edit(name, long)
        (d.home / "alpha/three.txt").write_text(long, encoding="utf-8")
        d.send("a1", "printf 'three.txt:1\\n'\n")
        d.key("ctrl+g")
        d.type("250")
        d.key("Return", "Home", "shift+Right", "shift+Right", "shift+Right")
        time.sleep(0.5)

        def place(handle: WindowHandle) -> tuple[Any, ...]:
            text = rigs_drawn(handle, "editor-text") or {}
            return text.get("first"), text.get("cursors"), text.get("selections")

        opened, at = files(d.a), place(d.a)
        need(at[1] and at[1][-1] == [249, 3] and at[2], f"setup: three characters of line 250 selected: {at}")
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        need(wait(lambda: files(d.b) == opened, 5), f"B's files {files(d.b)}, were {opened}")
        need(wait(lambda: place(d.b) == at, 3), f"first line, cursors and selections {place(d.b)}, were {at}")
        d.show(d.b, "a2")
        need(wait(lambda: [f[0] for f in files(d.b)] == ["four.txt"], 5), f"beside a2 in B: {files(d.b)}")


ODD = "\tone \"two\" 'three' \\n\nfour \U0001f600 \u20ac \u00e9\n\n  five without a newline"


def pm21(suite: Suite) -> None:
    with desk(suite, "PM21", editor_final_newline=False, editor_trim_trailing_spaces=False) as d:
        d.show(d.a, "a1")
        path = d.edit("odd.txt", ODD)
        d.write()
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        d.unsaved_in(d.b, "odd.txt")
        need(path.read_bytes() == ODD.encode(), "the move wrote the file")
        save(d, d.b, "odd.txt")
        need(path.read_bytes() == (KEPT + ODD).encode(), f"saved in B: {path.read_bytes()!r}")


def save(d: Desk, handle: WindowHandle, name: str) -> None:
    d.focus(handle)
    d.click(handle, need(rigs_drawn(handle, "editor-text"), "the editor's text")["box"])
    d.key("ctrl+s")
    need(wait(lambda: any(t[0] == name and not t[1] for t in files(handle)), 8), f"Ctrl+S saves {name}: {files(handle)}")


def pm22(suite: Suite) -> None:
    with with_notes(suite, "PM22") as d:
        for line, words in (("2", "second "), ("4", "third ")):
            d.key("ctrl+g")
            d.type(line)
            d.key("Return", "Home")
            d.type(words)
        edited = [f"{KEPT}alpha", "second beta", "gamma", "third delta"]
        need(wait(lambda: lines(d.a)[:4] == edited, 3), f"setup: the three edits: {lines(d.a)[:4]}")
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        need(wait(lambda: lines(d.b)[:4] == edited, 5), f"the text in B: {lines(d.b)[:4]}")
        d.focus(d.b)
        d.click(d.b, need(rigs_drawn(d.b, "editor-text"), "B's editor")["box"])
        d.key("ctrl+z")
        need(wait(lambda: lines(d.b)[:4] == NOTES.split("\n")[:4], 3), f"after one undo: {lines(d.b)[:4]}")
        need(wait(lambda: not any(t[1] for t in files(d.b)), 3), f"after one undo a tab is unsaved: {files(d.b)}")
        d.key("ctrl+shift+z")
        need(wait(lambda: lines(d.b)[:4] == edited, 3), f"after redo: {lines(d.b)[:4]}")


def pm23(suite: Suite) -> None:
    with with_notes(suite, "PM23") as d:
        d.edit("two.txt", "two\n")

        def hidden(handle: WindowHandle) -> tuple[Any, ...] | None:
            line = rigs_drawn(handle, "editor-hidden")
            return (line.get("files"), line.get("unsaved")) if line else None

        d.click(d.a, need(rigs_drawn(d.a, "editor-text"), "setup: the editor")["box"])
        d.key("ctrl+shift+w")
        need(wait(lambda: hidden(d.a) == (2, 1), 3), f"setup: hidden in A: {hidden(d.a)}")
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        need(wait(lambda: hidden(d.b) == (2, 1), 5), f"hidden in B, files and unsaved: {hidden(d.b)}")
        need(rigs_drawn(d.b, "editor-pane") is None, "the editor shows in B")
        d.pick(d.b, MAIN_SCREEN, "Show editor")
        need(wait(lambda: [t[:2] for t in files(d.b)] == [("notes.txt", True), ("two.txt", False)], 5), f"shown: {files(d.b)}")


def drafts(d: Desk, first: str, second: str) -> None:
    """`first` in the input under a1, `second` in a2's compose box, neither sent."""
    d.show(d.a, "a1")
    d.type(first)
    need(wait(lambda: input_text(d.a) == first, 3), f"setup: a1's input holds {input_text(d.a)!r}")
    d.show(d.a, "a2")
    d.key("ctrl+shift+Return")
    need(wait(lambda: rigs_drawn(d.a, "compose-box"), 5), "setup: the compose box opens")
    d.type(second)
    need(wait(lambda: compose_text(d.a) == second, 3), f"setup: the compose box holds {compose_text(d.a)!r}")
    # Both are still there after going to and fro in A: what B has to show is what A shows.
    d.show(d.a, "a1")
    need(redrawn_input(d, d.a) == first, f"setup: back in a1 its input holds {input_text(d.a)!r}")
    d.show(d.a, "a2")
    need(wait(lambda: compose_text(d.a) == second, 3), f"setup: back in a2 the compose box holds {compose_text(d.a)!r}")


def input_text(handle: WindowHandle) -> str:
    return str((rigs_drawn(handle, "command-input") or {}).get("text") or "")


def redrawn_input(d: Desk, handle: WindowHandle) -> str:
    """The shown input's text after a letter typed and taken back: right after a change of tab the record can still
    have the line of the tab before, until the input is drawn again."""
    before = input_text(handle)
    d.type("q")
    wait(lambda: input_text(handle) != before and input_text(handle).endswith("q"), 3)
    d.key("BackSpace")
    wait(lambda: not input_text(handle).endswith("q"), 3)
    return input_text(handle)


def compose_text(handle: WindowHandle) -> str:
    return str((rigs_drawn(handle, "compose-box") or {}).get("text") or "")


def pm24(suite: Suite) -> None:
    with desk(suite, "PM24", by_key=True) as d:
        first, second = "echo not-sent-yet", "a draft of two words"
        drafts(d, first, second)
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        # A click gives a2 the keyboard: whether B has it by itself is PM6's question.
        d.show(d.b, "a2")
        if not wait(lambda: rigs_drawn(d.b, "compose-box"), 2):
            d.focus(d.b)
            d.key("ctrl+shift+Return")
        need(wait(lambda: compose_text(d.b) == second, 3), f"the compose box in B holds {compose_text(d.b)!r}")
        d.show(d.b, "a1")
        need(redrawn_input(d, d.b) == first, f"a1's input in B holds {input_text(d.b)!r}")
        for name, words in (("a1", "not-sent-yet"), ("a2", "draft of two")):
            need(words not in d.text(d.tabs[name]), f"the shell of {name} got the text")


def pm25(suite: Suite) -> None:
    with with_notes(suite, "PM25") as d:
        path = d.home / "alpha/notes.txt"
        path.write_text("written by another\n", encoding="utf-8")
        notice = "The file changed on disk."

        def says(handle: WindowHandle) -> str:
            return str((rigs_drawn(handle, "editor-notice") or {}).get("text") or "")

        need(wait(lambda: says(d.a) == notice, 4), f"setup: A's notice {says(d.a)!r}")
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        d.unsaved_in(d.b)
        need(wait(lambda: says(d.b) == notice, 4), f"B's notice {says(d.b)!r}")
        need(all(item_of(d.b.controls(), label) for label in ("Reload", "Keep mine")), "B has Reload and Keep mine")
        need(path.read_text(encoding="utf-8") == "written by another\n", "the move wrote the file")


def pm26(suite: Suite) -> None:
    with desk(suite, "PM26", a=("a1", "b1")) as d:
        for n in range(39):
            tab = d.owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
            d.owner.call(1, "run", tab_id=tab, argv=QUIET, cwd=str(d.home / "alpha"))
            d.owner.call(3, "tab_move", tab_id=tab, window=d.windows["a"])
            d.tabs[f"a{n + 2}"] = tab
        need(wait(lambda: d.header(d.a, "alpha").get("terminals") == 40, 15), "setup: 40 tabs in alpha")
        d.show(d.a, "a1")
        big = "".join(f'line {n} "\U0001f600" \\ \u20ac\t{"x" * 60}\n' for n in range(40_000))
        need(len(big.encode()) > 3 << 20, f"setup: {len(big.encode())} bytes")
        path = d.edit("big.txt", big)
        d.write()
        d.take()
        need(wait(lambda: len(d.holds("b")) == 42, 10), f"B holds {len(d.holds('b'))} tabs, want 42")
        d.unsaved_in(d.b, "big.txt")
        need(path.read_bytes() == big.encode(), "the move wrote the file")
        save(d, d.b, "big.txt")
        need(path.read_bytes() == (KEPT + big).encode(), "the text saved in B is not the edited one")


def pm27(suite: Suite) -> None:
    with desk(suite, "PM27", by_key=True, restore_layout=True, restore_save_seconds=5) as d:
        mark = "private-7391-words"
        d.show(d.a, "a1")
        d.edit("notes.txt", NOTES)
        d.write(f"{mark} ")
        drafts(d, f"echo {mark}", f"draft {mark}")
        kinds = (mark.encode(), mark.encode("utf-16-le"),
                 *(base64.b64encode(b"\0" * n + mark.encode())[4:-4] for n in range(3)))

        def holding() -> list[str]:
            found = []
            for path in d.rig.work.rglob("*"):
                own = path.name.startswith(("controls-", "frames-"))
                if not own and path.is_file() and not path.is_symlink():
                    data = path.read_bytes()
                    found += [str(path.relative_to(d.rig.work))] if any(kind in data for kind in kinds) else []
            return found

        need(not holding(), f"setup: before the move the text is in {holding()}")
        d.take()
        d.lands(d.b, ["alpha", "gamma", "Other"], "B's ")
        # Back to A by menu, then longer than the server's save of the layout.
        need(item_of(d.menu(d.b, "alpha"), TO_WINDOW), "alpha's menu in B")
        d.pick(d.b, "project-menu", TO_WINDOW)
        d.pick(d.b, "move-to-window", d.title("a"))
        d.lands(d.a, ["beta", "alpha"], "A's ")
        time.sleep(7)
        need(not holding(), f"the text is in {holding()}")


# ---------------------------------------------------------------- part 3, what does not go


@contextmanager
def unreadable(path: Path) -> Iterator[None]:
    path.chmod(0)
    try:
        yield
    finally:
        path.chmod(0o644)


def pm40(suite: Suite) -> None:
    with with_notes(suite, "PM40") as d, d.nothing_moves(), d.never_in_b(), unreadable(d.home / "alpha/notes.txt"):
        d.take()
        d.said_why(d.a)
        need(not rigs.started_out(d.a), f"the drag left A: {rigs.drag_lines(d.a)}")


def pm41(suite: Suite) -> None:
    with with_notes(suite, "PM41") as d, d.nothing_moves(), d.never_in_b(), unreadable(d.home / "alpha/notes.txt"):
        d.to_window()
        d.said_why(d.a)


def comes_back(suite: Suite, check: str, kill: bool) -> None:
    with with_notes(suite, check) as d:
        taker = d.b.process.pid
        d.title("b")
        os.kill(taker, signal.SIGSTOP)
        try:
            before, headers, opened = d.holds("a"), d.headers(d.a), files(d.a)
            d.to_window()
            need(wait(lambda: "a1" in d.holds("b"), 3), f"the tabs did not go to B: {rigs.placement(d.owner)}")
            if kill:
                os.kill(taker, signal.SIGKILL)
            need(wait(lambda: d.holds("a") == before, BACK_S, 0.2), f"after {BACK_S} s A holds {d.holds('a')}, was {before}")
            d.lands(d.a, headers, "A's ")
            # A may show another tab since alpha left; the files are drawn beside the shown one.
            d.show(d.a, "a1")
            need(wait(lambda: files(d.a) == opened, 3), f"A's files {files(d.a)}, were {opened}")
            d.unsaved_in(d.a)
            d.said_why(d.a)
        finally:
            with contextlib.suppress(ProcessLookupError):
                os.kill(taker, signal.SIGCONT)
        if not kill:
            time.sleep(3)
            need(d.holds("a") == before and "alpha" not in d.headers(d.b), f"B took alpha late: {rigs.placement(d.owner)}")
            need(not files(d.b), f"B opened alpha's files late: {files(d.b)}")


def pm42(suite: Suite) -> None:
    comes_back(suite, "PM42", kill=False)


def pm43(suite: Suite) -> None:
    comes_back(suite, "PM43", kill=True)


def pm44(suite: Suite) -> None:
    with with_notes(suite, "PM44", a=("a1", "a2")) as d:
        ways: list[tuple[dict[str, Any], str]] = [({"to": NOWHERE}, "nowhere")]
        if d.x11:
            ways.append(({"escape": True}, "cancelled"))
        for way, outcome in ways:
            with d.nothing_moves():
                d.take(**way)
                d.ended(outcome)
            need(not d.banner(d.a), f"a drag that ended {outcome} says {d.banner(d.a)!r}")


def pm48(suite: Suite) -> None:
    with with_notes(suite, "PM48") as d:
        others = d.headers(d.b)
        d.take(to=NOWHERE)
        d.ended("nowhere")
        in_third_window(d)
        need(d.headers(d.b) == others, f"B's projects are {d.headers(d.b)}, were {others}")


def pm45(suite: Suite) -> None:
    made = Desk(suite, "PM45", instances=[{"name": "agents", "profile": "light"}])
    try:
        made.a = made.launch("a", A_AT, instance="main")
        socket = made.rig.runtime / "boltty/server.sock"
        made.rig.owner = RawConn(socket)
        made.owner.auth(Path(f"{socket}.owner").read_text(encoding="utf-8").strip())
        made.fill(made.a, ("a1", "a2", "b1"))
        made.b = made.launch("b", B_AT, instance="agents")
        made.show(made.a, "a1")
        made.edit("notes.txt", NOTES)
        made.write()
        row = need(wait(lambda: made.b.side_rows(), 5), "setup: a row in the other window")[0]
        theirs = made.rows(made.b)
        over: list[Any] = []
        with made.nothing_moves():
            made.take(made.middle(made.b, row["box"], 0.2), lambda: over.extend(
                [rigs_drawn(made.b, "side-drop-line"), rigs_drawn(made.b, "side-project-join")]))
            made.ended("cancelled")
        need(over == [None, None], f"the other server's window shows {over}")
        need(made.rows(made.b) == theirs, f"the other server's window has {made.rows(made.b)}, had {theirs}")
    finally:
        made.close()


def pm46(suite: Suite) -> None:
    old = suite.old_server
    if old is None:
        raise SkipCheck("no --old-server (a boltty-server from before 2.9.0)")
    made = Desk(suite, "PM46")
    try:
        rig = made.rig
        rig.procs.append(subprocess.Popen([str(old), "--config", str(rig.config_path), "--socket", str(rig.sock)],
                                          env=rig.env, cwd=str(rig.home), stdout=subprocess.DEVNULL,
                                          stderr=(rig.work / "server.err").open("wb")))
        need(wait(lambda: Path(f"{rig.sock}.owner").exists(), 10), "setup: the older server starts")
        made.open(("a1", "a2", "b1"), ("g1", "o1"))
        told = made.owner.call(3, "hello")["capabilities"]
        need("tabs_move" not in told, f"setup: --old-server knows tabs_move: {told}")
        need(not offers([c["label"] for c in made.menu(made.a, "alpha")]), "the menu offers the move")
        made.key("Escape")
        need(not offers(made.palette(made.a, "Move project")), "the palette offers the move")
        made.key("Escape")
        with made.nothing_moves():
            made.take()
        need(not rigs.started_out(made.a), f"the drag left A: {rigs.drag_lines(made.a)}")
    finally:
        made.close()


def pm47(suite: Suite) -> None:
    with with_notes(suite, "PM47") as d:
        path = d.home / "alpha/notes.txt"
        try:
            with d.nothing_moves(), d.never_in_b():
                d.take(over=lambda: path.chmod(0))
                d.ended("cancelled")
                says = re.compile(r"alpha was not moved: \S.*\.")

                def notice() -> str:
                    return str((rigs_drawn(d.b, "notice") or {}).get("text") or "")

                need(wait(lambda: says.search(notice()), 3), f"B's notice {notice()!r}")
        finally:
            path.chmod(0o644)


CHECKS: dict[str, tuple[str, Callable[[Suite], None]]] = {
    "PM1": ("drag", pm1),
    "PM2": ("drop-on-pane", pm2),
    "PM3": ("join", pm3),
    "PM4": ("folded", pm4),
    "PM5": ("last-project", pm5),
    "PM6": ("follow", pm6),
    "PM7": ("other", pm7),
    "PM8": ("menu-new", pm8),
    "PM9": ("menu-window", pm9),
    "PM10": ("palette", pm10),
    "PM11": ("top-tabs", pm11),
    "PM12": ("one-tab", pm12),
    "PM13": ("gnome", pm13),
    "PM14": ("gnome-nothing", pm14),
    "PM20": ("files", pm20),
    "PM21": ("unsaved", pm21),
    "PM22": ("undo", pm22),
    "PM23": ("hidden", pm23),
    "PM24": ("drafts", pm24),
    "PM25": ("disk-changed", pm25),
    "PM26": ("large", pm26),
    "PM27": ("private", pm27),
    "PM40": ("bad-file-drag", pm40),
    "PM41": ("bad-file-menu", pm41),
    "PM42": ("no-taker", pm42),
    "PM43": ("killed", pm43),
    "PM44": ("stays", pm44),
    "PM45": ("other-server", pm45),
    "PM46": ("old-server", pm46),
    "PM47": ("late-file", pm47),
    "PM48": ("on-nothing", pm48),
}
PARTS = {"1": range(1, 7), "2": range(7, 13), "3": range(20, 24), "4": range(24, 28), "5": range(40, 44), "6": range(44, 49),
         "7": range(13, 15)}


def main() -> int:
    if "--x11" in sys.argv:
        sys.argv.remove("--x11")
        rigs.PLATFORM = "x11"
    order = tuple(name for name in CHECKS if name not in ("PM13", "PM14") or rigs.PLATFORM != "x11")
    parser = make_parser("Gate for moving a project between windows (Wayland, or X11 with --x11)", order)
    parser.add_argument("--part", choices=tuple(PARTS), help="only this part's checks")
    args = parser.parse_args()
    if args.part:
        args.only = ",".join(name for name in args.only.split(",") if int(name[2:]) in PARTS[args.part])
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; the faults are {', '.join(FAULTS)}", flush=True)
        return 1
    use_size()
    names = {name: title for name, (title, _) in CHECKS.items()}
    suite = Suite("gate-project-move", "BOLTTY_PROJECT_MOVE_WORK", order, names, FAULTS, args)
    suite.exact_faults = True
    for name in suite.selected:
        started = time.monotonic()
        suite.run_check(name, lambda check=CHECKS[name][1]: check(suite))
        print(f"     {name} took {time.monotonic() - started:.1f} s", flush=True)
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
