#!/usr/bin/env python3
"""Gate for cards and dialogs: no click, middle click, scroll or drag on one reaches what lies behind it.

Usage:
    gate_card_mouse.py [--app PATH] [--only ID1,ID2] [--fault NAME] [--keep]

Behind a card over a pane runs a program that asks for mouse reports and logs every byte it reads; behind the
editor's popups lies the editor's text. Each check points just inside the card's top edge, where the card has no
control, and then:

  click, middle click, wheel up and down, drag 40 px to the right
      the program reads 0 bytes (the editor's cursor and first line stay as they were), and the card is still there
  the card closed with Escape, one more click on the same point
      the program reads something (the editor's cursor moves): the point is over what lies behind, so the four
      results above mean something

Checks:
    CM-open-file      Open file
    CM-palette        the command palette
    CM-find           the find bar
    CM-switcher       the project switcher
    CM-about          About Boltty
    CM-settings       the Settings panel
    CM-close-pane     the question before a pane with a running program closes, over its pane
    CM-close-window   the same question over the whole window, on a close request
    CM-server-stop    the question before the session server stops
    CM-hover          the editor's hover popup
    CM-completion     the editor's completion list
    CM-history        the history panel
    CM-worktree       the new worktree dialog
    CM-agent-picker   the agent picker
    CM-host-picker    the host picker
    CM-agent-card     the corner card of an agent in a tab out of sight (closed by its Dismiss)
    CM-closed-windows the list of closed windows
    CM-first-start    the first-start card; a click on the dimmed window beside it reaches nothing either
    CM-detached       the cover of a session detached from elsewhere (closed by Show here)
    CM-size-note      the note on a pane drawn at another window's size (in the second of two windows)
    CM-goto           the editor's Go to line
    CM-outline        the editor's symbol outline
    CM-editor-find    the editor's find bar

The planted fault `card-lets-mouse-through` fails CM-open-file, CM-palette, CM-find, CM-switcher, CM-hover,
CM-completion, CM-history, CM-worktree, CM-agent-picker, CM-host-picker, CM-app-menu, CM-context-menu, CM-tab-menu,
CM-grant-chip, CM-remote-dialog, CM-goto, CM-outline and CM-editor-find. It does not fail CM-about, CM-settings, CM-close-pane,
CM-close-window, CM-server-stop, CM-agent-card, CM-closed-windows, CM-first-start or CM-size-note: for those the
proof is the last click, which must reach what lies behind once the card is gone. The size note lies under the
terminal, over no program's text.
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time
from collections.abc import Callable
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(HERE))

for _part in ("agent-view", "sessions"):
    sys.path.insert(0, str(HERE.parent / _part))

import field_kit as kit  # it puts the other sibling gates' folders on the path
from pane_gate_kit import Expect, PaneWindow, Program, Suite, need, take_lock, wait

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "card-lets-mouse-through": (
        "CM-open-file",
        "CM-palette",
        "CM-find",
        "CM-switcher",
        "CM-hover",
        "CM-completion",
        "CM-history",
        "CM-worktree",
        "CM-agent-picker",
        "CM-host-picker",
        "CM-app-menu",
        "CM-context-menu",
        "CM-tab-menu",
        "CM-grant-chip",
        "CM-remote-dialog",
        "CM-goto",
        "CM-outline",
        "CM-editor-find",
    ),
}

MOUSE_PROGRAM = """#!/usr/bin/python3
import os, sys, termios, tty

log = open(sys.argv[1], "a", buffering=1, encoding="utf-8")
old = termios.tcgetattr(0)
tty.setraw(0)
try:
    os.write(1, b"\\x1b[?1049h\\x1b[?1000h\\x1b[?1002h\\x1b[?1006hmouse log ready\\r\\n")
    log.write(f"ready {os.getpid()}\\n")
    while data := os.read(0, 65536):
        log.write("rx " + data.hex() + "\\n")
finally:
    termios.tcsetattr(0, termios.TCSADRAIN, old)
"""


def card_box(win: PaneWindow, surface: str) -> list[int] | None:
    """The box of the drawn surface called `surface`: a card records the rounded surface it paints."""
    latest = {line.get("index", 0): line.get("box") for line in win.records()
              if line.get("record") == "surface" and line.get("name") == surface}
    return next((box for _, box in sorted(latest.items()) if box and any(box)), None)


def point_in(box: list[int]) -> tuple[int, int]:
    return box[0] + box[2] // 2, box[1] + 3


def right_edge(box: list[int]) -> tuple[int, int]:
    """Just inside a card's right edge: for a card whose top lies over the side tabs, where no program reads."""
    return box[0] + box[2] - 3, box[1] + box[3] // 2


def pointer(win: PaneWindow, at: tuple[int, int], action: str) -> None:
    win.move(*at)
    time.sleep(0.15)
    if action == "click":
        win.x("click", "1")
    elif action == "middle click":
        win.x("click", "2")
    elif action == "wheel":
        win.x("click", "4")
        win.x("click", "5")
    else:
        win.x("mousedown", "1")
        time.sleep(0.1)
        win.move(at[0] + 40, at[1])
        time.sleep(0.1)
        win.x("mouseup", "1")
    time.sleep(0.4)


ACTIONS = ("click", "middle click", "wheel", "drag")


def escape(win: PaneWindow) -> None:
    win.key("Escape")


def over_pane(
    surface: str,
    opening: Callable[[PaneWindow], None],
    config: dict | None = None,
    closing: Callable[[PaneWindow], None] = escape,
    spot: Callable[[list[int]], tuple[int, int]] = point_in,
):
    """A check of one card that lies over a pane. `spot` picks the point of the card that lies over the pane's text."""

    def check(suite: Suite, expect: Expect) -> None:
        with suite.window(config or {}) as win:
            (win.home / "mouselog.py").write_text(MOUSE_PROGRAM, encoding="utf-8")
            program: Program = win.start("python3 ~/mouselog.py ~/mouselog.log", log="mouselog.log")
            opening(win)
            box = need(wait(lambda: card_box(win, surface), 6), f"the card {surface!r} shows")
            at = spot(box)
            for action in ACTIONS:
                mark = program.mark()
                pointer(win, at, action)
                expect.equal(f"{action}: the program read", program.got_since(mark, settle=1.0), b"")
                if not expect.that(card_box(win, surface), f"{action}: the card went away"):
                    return
            closing(win)
            need(wait(lambda: not card_box(win, surface), 6), "the card closes")
            time.sleep(0.4)
            mark = program.mark()
            pointer(win, at, "click")
            expect.that(program.got_since(mark, settle=1.0), "control: with no card the click reached no program")

    return check


def key(*keys: str) -> Callable[[PaneWindow], None]:
    return lambda win: win.key(*keys)


def palette(label: str) -> Callable[[PaneWindow], None]:
    return lambda win: win.palette_run(label)


def draft(win: PaneWindow) -> None:
    """A compose draft. Closing a window keeps its programs running and asks only about text it would lose."""
    win.key("ctrl+shift+Return")
    need(wait(lambda: kit.landmark(win, "compose-box"), 6), "the compose box opens")
    time.sleep(0.4)
    win.type("draft")
    time.sleep(0.4)
    win.key("Escape")
    need(wait(lambda: not kit.landmark(win, "compose-box"), 6), "Escape closes the compose box")


def close_request(win: PaneWindow) -> None:
    import gate_remote_window as remote

    draft(win)
    remote.send_protocol(win.env["DISPLAY"], int(win.wid), b"WM_DELETE_WINDOW")


def control_box(win: PaneWindow, label: str, screen: str = "main-window") -> list[int]:
    def find() -> list[int] | None:
        controls = (win.screen(screen) or {}).get("controls", [])
        return next((c["box"] for c in controls if c.get("label") == label and any(c.get("box") or [])), None)

    return need(wait(find, 6), f"the control {label!r} shows")


def press(label: str) -> Callable[[PaneWindow], None]:
    return lambda win: win.click_box(control_box(win, label))


def right_click(win: PaneWindow, at: tuple[int, int], shift: bool = False) -> None:
    win.move(*at)
    time.sleep(0.15)
    if shift:
        win.x("keydown", "shift")
    win.x("click", "3")
    if shift:
        win.x("keyup", "shift")
    time.sleep(0.5)


def context_menu(win: PaneWindow) -> None:
    right_click(win, (win.pw // 3, win.ph // 2), shift=True)


def tab_menu(win: PaneWindow) -> None:
    row = need(next(iter(win.rows_by_tab().values()), None), "a side tab row")
    left, top, width, height = row["box"]
    right_click(win, (left + width // 2, top + height // 2))


def menu(opening: Callable[[PaneWindow], None], config: dict | None = None):
    """A menu: nothing on it reaches the pane, and a click beside it closes it and does nothing else."""
    inside = over_pane("popover", opening, config)

    def check(suite: Suite, expect: Expect) -> None:
        inside(suite, expect)
        with suite.window(config or {}) as win:
            (win.home / "mouselog.py").write_text(MOUSE_PROGRAM, encoding="utf-8")
            program = win.start("python3 ~/mouselog.py ~/mouselog.log", log="mouselog.log")
            beside = (win.pw * 2 // 3, win.ph * 3 // 4)
            for action in ("click", "middle click"):
                opening(win)
                left, top, width, height = need(wait(lambda: card_box(win, "popover"), 6), "the menu shows")
                need(
                    not (left <= beside[0] <= left + width and top <= beside[1] <= top + height),
                    f"the point {beside} is beside the menu",
                )
                mark = program.mark()
                pointer(win, beside, action)
                expect.equal(f"{action} beside the menu: the program read", program.got_since(mark, settle=1.0), b"")
                if not expect.that(wait(lambda: not card_box(win, "popover"), 3), f"{action} left the menu open"):
                    return
            mark = program.mark()
            pointer(win, beside, "click")
            expect.that(program.got_since(mark, settle=1.0), "control: with no menu the click reached no program")

    return check


def worktree(win: PaneWindow) -> None:
    kit.Worktree("Branch").prepare(win)
    win.palette_run("New worktree tab")


def agent_card(suite: Suite, expect: Expect) -> None:
    from agent_kit import FAKE, PYTHON

    with suite.window({"tab_style": "vertical"}) as win:
        (win.home / "mouselog.py").write_text(MOUSE_PROGRAM, encoding="utf-8")
        win.new_tab()
        time.sleep(1.5)
        program = win.start("python3 ~/mouselog.py ~/mouselog.log", log="mouselog.log")
        first = win.pane_of(0)
        argv = [PYTHON, str(FAKE), "--scenario", "turn", "--log", str(win.work / "agent.log")]
        win.owner.call(3, "agent_tool_set", tab_id=first, name="Probe agent")
        win.owner.call(4, "agent_start", tab_id=first, argv=argv, cwd=str(win.home / "HIH"))
        time.sleep(1.5)
        win.owner.call(4, "agent_prompt", tab_id=first, text="go")
        box = need(wait(lambda: card_box(win, "agent-card"), 15), "the corner card shows")
        at = point_in(box)
        for action in ACTIONS:
            mark = program.mark()
            pointer(win, at, action)
            expect.equal(f"{action}: the program read", program.got_since(mark, settle=1.0), b"")
            if not expect.that(card_box(win, "agent-card"), f"{action}: the card went away"):
                return
        press("Dismiss")(win)
        need(wait(lambda: not card_box(win, "agent-card"), 6), "Dismiss closes the card")
        time.sleep(0.4)
        mark = program.mark()
        pointer(win, at, "click")
        expect.that(program.got_since(mark, settle=1.0), "control: with no card the click reached no program")


def windows_shown(win: PaneWindow) -> set[int]:
    found = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "."],
        env=win.env, capture_output=True, text=True, check=False,
    ).stdout.split()
    return {int(wid) for wid in found}


def closed_windows(win: PaneWindow) -> None:
    import gate_remote_window as remote

    before = windows_shown(win)
    win.key("ctrl+shift+n")
    second = min(need(wait(lambda: windows_shown(win) - before, 15), "a second window opens"))
    time.sleep(2)
    remote.send_protocol(win.env["DISPLAY"], second, b"WM_DELETE_WINDOW")
    need(wait(lambda: second not in windows_shown(win), 10), "the second window closes")
    win.focus_window()
    time.sleep(0.5)
    win.palette_run("Reopen closed window\u2026")


class AskingWindow(PaneWindow):
    """A window whose settings leave the AI features choice open, so it starts with the first-start card."""

    def _start(self) -> None:
        self.ask_ai = True
        super()._start()


def first_start(suite: Suite, expect: Expect) -> None:
    files = {"mouselog.py": MOUSE_PROGRAM, "bashrc-extra": "python3 ~/mouselog.py ~/mouselog.log\n"}
    win = AskingWindow(suite.folder(), suite.app, {}, fault=suite.fault, keep=suite.keep, files=files)
    try:
        program = Program(win.home / "mouselog.log")
        need(wait(lambda: any(line.startswith("ready ") for line in program.lines()), 20), "the program starts")
        box = need(wait(lambda: card_box(win, "first-start"), 10), "the first-start card shows")
        at, beside = point_in(box), (box[0] // 2, box[1] + box[3] + 40)
        for where, point in (("on the card", at), ("beside the card", beside)):
            for action in ACTIONS:
                mark = program.mark()
                pointer(win, point, action)
                expect.equal(f"{action} {where}: the program read", program.got_since(mark, settle=1.0), b"")
                if not expect.that(card_box(win, "first-start"), f"{action} {where}: the card went away"):
                    return
        win.key("Escape")
        need(wait(lambda: not card_box(win, "first-start"), 6), "Escape answers the card")
        time.sleep(0.8)
        mark = program.mark()
        pointer(win, at, "click")
        expect.that(program.got_since(mark, settle=1.0), "control: with no card the click reached no program")
    finally:
        win.close()


def detached(suite: Suite, expect: Expect) -> None:
    from gate_sessions_p1 import click_row, make

    with suite.window({"tab_style": "vertical"}) as win:
        (win.home / "mouselog.py").write_text(MOUSE_PROGRAM, encoding="utf-8")
        make(win.owner, "beta")
        need(wait(lambda: any(r.get("text") == "beta" for r in win.rows_by_tab().values()), 5), "the beta row")
        click_row(win, "beta")
        # A click on a side row leaves the keyboard on the row; the command is typed after a click into the pane.
        pane = kit.landmark(win, "pane")["box"]
        win.click_box(pane)
        program = win.start("python3 ~/mouselog.py ~/mouselog.log", log="mouselog.log")
        command = [str(suite.app.with_name("boltty-cli")), "--socket", str(win.work / "window.sock"), "detach", "beta"]
        done = subprocess.run(command, env=win.env, capture_output=True, text=True, timeout=10, check=False)
        need(done.returncode == 0, f"detach: {done.stderr.strip()}")

        def cover() -> list[int] | None:
            line = kit.landmark(win, "detached-cover")
            return None if line is None else line["box"]

        box = need(wait(cover, 4), "the cover of a detached session shows")
        # The cover fills the pane: a few rows down, so the click that must get through lands on the pane's text.
        at = box[0] + box[2] // 2, box[1] + 40
        for action in ACTIONS:
            mark = program.mark()
            pointer(win, at, action)
            expect.equal(f"{action}: the program read", program.got_since(mark, settle=1.0), b"")
            if not expect.that(cover(), f"{action}: the cover went away"):
                return
        press("Show here")(win)
        need(wait(lambda: not cover(), 6), "Show here removes the cover")
        time.sleep(0.8)
        mark = program.mark()
        pointer(win, at, "click")
        expect.that(program.got_since(mark, settle=1.0), "control: with no cover the click reached no program")


# ---------------------------------------------------------------- over text, where no program can ask for the mouse

# Two hundred lines, each one word as wide as the pane, made of its own number: a double click on any point of any
# line selects, and a pane that scrolls draws something else in every column. Run by bash whatever the login shell is.
WORDS = (
    "bash -c 'C=$(tput cols); for i in $(seq 101 300); do s=$(printf \"x$i%.0s\" $(seq 200)); "
    "echo \"${s:0:C-2}\"; done'"
)


def double_click(win: Any, at: tuple[int, int]) -> None:
    win.move(*at)
    time.sleep(0.15)
    win.x("click", "--repeat", "2", "--delay", "60", "1")
    time.sleep(0.6)


def over_text(win: Any, expect: Expect, at: tuple[int, int], strip: tuple[int, int, int, int], shows) -> None:
    """The four actions on a card over lines of words. `strip` (left, top, right, bottom) lies beside the card and
    `shows` says whether the card is still there."""
    kit.set_clipboard(win, "SENTP", "primary")
    for action in ("double click", "drag", "middle click"):
        if action == "double click":
            double_click(win, at)
        else:
            pointer(win, at, action)
        expect.equal(f"{action}: the primary selection", kit.read_selection(win, "primary"), "SENTP")
        if not expect.that(shows(), f"{action}: the card went away"):
            return
    left, top, right, bottom = strip
    before = win.shot("before")[top:bottom, left:right]
    win.move(*at)
    time.sleep(0.15)
    for _ in range(3):
        win.x("click", "4")
    time.sleep(0.6)
    expect.that((win.shot("after")[top:bottom, left:right] == before).all(), "a wheel turn on the card scrolled the pane")


def grant_chip(suite: Suite, expect: Expect) -> None:
    from types import SimpleNamespace

    from gate_sessions_p2a import granted_window

    with suite.window({"tab_style": "vertical"}) as win:
        win.type(WORDS)
        win.key("Return")
        time.sleep(1.5)
        granted_window(SimpleNamespace(cli_path=suite.app.with_name("boltty-cli")), win)

        def chip() -> list[int] | None:
            line = kit.landmark(win, "pane-grant")
            return None if line is None else line["box"]

        left, top, _, height = need(wait(chip, 6), "the grant chip shows")
        # Low in the chip: its upper half lies over the pane's sticky command line, where a double click selects
        # nothing even with no chip.
        at = (left + 6, top + height - 6)
        over_text(win, expect, at, (left - 200, top, left - 10, top + 120), chip)
        press("Take back")(win)
        need(wait(lambda: not chip(), 6), "Take back removes the chip")
        time.sleep(0.6)
        double_click(win, at)
        expect.that(
            kit.read_selection(win, "primary") != "SENTP", "control: with no chip the double click selected nothing"
        )


def click_in(win: Any, box: list[int]) -> None:
    """A click in the middle of `box`, for a window that is read through the remote gate's own class."""
    pointer(win, (box[0] + box[2] // 2, box[1] + box[3] // 2), "click")


def remote_dialog(suite: Suite, expect: Expect) -> None:
    import gate_remote_window as remote

    arguments = argparse.Namespace(fault=suite.fault, keep=suite.keep, app=suite.app, server=None, cli=None)
    far = remote.Suite(arguments)
    try:
        server, tabs = remote.two_shells(far.host)
        server.type(tabs[0], f"clear; {WORDS}\r")
        win = far.remote(far.local(), "gate-locked")
        need(wait(lambda: win.screen("ssh-dialog"), 20), "ssh asks for the passphrase")
        win.type(remote.PASSPHRASE)
        win.key("Return")
        need(wait(lambda: win.connected("gate-locked"), 20), "the remote window connects")
        click_in(win, need(wait(lambda: remote.control(win, "remote-mark"), 5), "the remote-mark tab")["box"])
        time.sleep(1.5)
        remote.lost(far, expect, win, "gate-locked")
        time.sleep(4)
        far.host.link_up()
        need(
            wait(lambda: "answer" in (remote.shown(win, "link-banner") or {}).get("text", ""), 20),
            "the banner says ssh needs an answer",
        )
        click_in(win, need(remote.control(win, "Reconnect", group="link-banner"), "the Reconnect button")["box"])
        box = need(wait(lambda: card_box(win, "remote-dialog"), 20), "ssh's question shows")
        left, top, _, height = box
        # Near the card's left edge: the far shell's lines are as wide as its pane was, which may end under the card.
        at = (left + 6, top + 3)
        over_text(
            win, expect, at, (max(left - 200, 0), top, left - 10, top + height), lambda: card_box(win, "remote-dialog")
        )
        click_in(win, control_box(win, "Cancel", "ssh-dialog"))
        need(wait(lambda: not card_box(win, "remote-dialog"), 6), "Cancel closes the question")
        time.sleep(0.6)
        double_click(win, at)
        expect.that(
            kit.read_selection(win, "primary") != "SENTP", "control: with no dialog the double click selected nothing"
        )
    finally:
        far.close()


# ---------------------------------------------------------------- the editor's popups


@contextmanager
def story(suite: Suite):
    """A window with a Rust file open and the stand-in language server, from the editor's pane gate."""
    os.environ["BOLTTY_BIN"] = str(suite.app)
    saved, sys.argv = sys.argv, sys.argv[:1]
    try:
        import gate_lsp_pane as lsp
    finally:
        sys.argv = saved
    lsp.APP, lsp.FAULT = suite.app, suite.fault
    opened = lsp.Story()
    try:
        time.sleep(1.5)
        opened.open("main.rs")
        yield opened
    finally:
        opened.close()


def over_editor(landmark_name: str, opening: Callable[[Any], None], surface: str = "editor-popup"):
    def check(suite: Suite, expect: Expect) -> None:
        with story(suite) as editor:
            win = editor.win
            opening(editor)
            box = need(wait(lambda: card_box(win, surface), 6), f"the popup {landmark_name!r} shows")
            at = point_in(box)

            def place() -> tuple[Any, Any]:
                return editor.cursor(), editor.text().get("first")

            for action in ACTIONS:
                before = place()
                pointer(win, at, action)
                expect.equal(f"{action}: the editor's cursor and first line", place(), before)
                if not expect.that(card_box(win, surface), f"{action}: the popup went away"):
                    return
            win.key("Escape")
            need(wait(lambda: not card_box(win, surface), 6), "Escape closes the popup")
            time.sleep(0.4)
            # Away from where the click will land: the completion list sits below the last line, where a click puts
            # the cursor back to the end of the file.
            win.key("ctrl+Home")
            time.sleep(0.4)
            before = place()
            pointer(win, at, "click")
            expect.that(place() != before, "control: with no popup the click did not move the cursor")

    return check


def editor_key(keys: str) -> Callable[[Any], None]:
    return lambda editor: editor.win.key(keys)


def size_note(suite: Suite, expect: Expect) -> None:
    from gate_sessions_p1 import second_window

    with suite.window({"window_tabs": "all"}) as win:
        (win.home / "mouselog.py").write_text(MOUSE_PROGRAM, encoding="utf-8")
        program = win.start("python3 ~/mouselog.py ~/mouselog.log", log="mouselog.log")
        other = second_window(win)
        other.x("windowsize", "--sync", other.wid, "640", "420")
        win.x("windowsize", "--sync", win.wid, "1400", "900")
        time.sleep(2)
        # The window that typed last sets the pane's size, so the other one shows the note.
        win.x("windowfocus", "--sync", win.wid)
        win.type("a")
        time.sleep(1.0)
        other.x("windowraise", other.wid)
        other.x("windowfocus", "--sync", other.wid)

        def note() -> list[int] | None:
            line = kit.landmark(other, "pane-size-note")
            return None if line is None else line["box"]

        box = need(wait(note, 4), "the other window shows the size note")
        at = point_in(box)
        for action in ACTIONS:
            mark = program.mark()
            pointer(other, at, action)
            expect.equal(f"{action}: the program read", program.got_since(mark, settle=1.0), b"")
            if not expect.that(note(), f"{action}: the note went away"):
                return
        # Well above the note and the input bar under the terminal: on the program's own lines.
        mark = program.mark()
        pointer(other, (at[0], box[1] // 2), "click")
        expect.that(program.got_since(mark, settle=1.0), "control: a click above the note reached no program")


def hover(editor: Any) -> None:
    editor.go_to(3, 23)
    editor.win.key("ctrl+k", "ctrl+i")


def completion(editor: Any) -> None:
    editor.win.key("ctrl+End")
    editor.win.type("al")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "CM-open-file": ("open-file", over_pane("open-file", key("ctrl+shift+o"))),
    "CM-palette": ("palette", over_pane("popover", key("ctrl+shift+p"))),
    "CM-find": ("find-bar", over_pane("popover", key("ctrl+shift+f"))),
    "CM-switcher": ("switcher", over_pane("popover", key("ctrl+alt+p"), {"tab_style": "vertical"}, spot=right_edge)),
    "CM-about": ("about", over_pane("about", palette("About Boltty"))),
    "CM-settings": ("settings", over_pane("settings-panel", key("ctrl+comma"))),
    "CM-close-pane": ("close-pane", over_pane("close-question", key("ctrl+shift+w"))),
    "CM-close-window": ("close-window", over_pane("close-question", close_request)),
    "CM-server-stop": ("server-stop", over_pane("close-question", palette("Stop session server"))),
    "CM-hover": ("hover", over_editor("editor-hover", hover)),
    "CM-completion": ("completion", over_editor("editor-completion", completion)),
    "CM-history": ("history", over_pane("popover", palette("Search history"))),
    "CM-worktree": ("worktree", over_pane("popover", worktree)),
    "CM-agent-picker": ("agent-picker", over_pane("popover", key("ctrl+shift+g"))),
    "CM-host-picker": ("host-picker", over_pane("popover", palette("Connect to host\u2026"))),
    "CM-app-menu": ("app-menu", menu(press("Boltty menu"))),
    "CM-context-menu": ("context-menu", menu(context_menu)),
    "CM-tab-menu": ("tab-menu", menu(tab_menu, {"tab_style": "vertical"})),
    "CM-agent-card": ("agent-card", agent_card),
    "CM-closed-windows": ("closed-windows", over_pane("closed-windows", closed_windows)),
    "CM-first-start": ("first-start", first_start),
    "CM-detached": ("detached-cover", detached),
    "CM-grant-chip": ("grant-chip", grant_chip),
    "CM-remote-dialog": ("remote-dialog", remote_dialog),
    "CM-size-note": ("size-note", size_note),
    "CM-goto": ("go-to-line", over_editor("editor-goto", editor_key("ctrl+g"), "editor-goto")),
    "CM-outline": ("outline", over_editor("outline-menu", editor_key("ctrl+shift+period"), "outline-menu")),
    "CM-editor-find": ("editor-find", over_editor("editor-find", editor_key("ctrl+f"), "editor-find")),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check names")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [name for name in wanted if name not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"gate-card-mouse: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, arguments.fault, arguments.keep, "cm")
    for name in wanted:
        title, check = CHECKS[name]
        suite.run(name, title, check)
    return suite.finish("gate-card-mouse")


if __name__ == "__main__":
    sys.exit(main())
