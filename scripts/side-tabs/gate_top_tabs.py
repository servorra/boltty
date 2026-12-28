#!/usr/bin/env python3
"""Top tabs gate: tabs on top that did not change are kept from one frame to the next, and nobody can see it.

Usage: gate_top_tabs.py [--app PATH] [--fault NAME] [--only TT1,TT3] [--shots FOLDER] [--keep]

  TT1  pictures     five tabs on top: the pointer on one and off it; another in front; a tab renamed, its name taken back;
                    a program's title; output and a bell in a tab behind; an agent at work; the state of a command that
                    fails; a tab opened, one closed; a tab dragged to another place, twice running; the last tab closed by
                    its button and a new one opened under the pointer; ten tabs in a narrow window; another theme, corner
                    roundness and interface font; the keyboard lost and back. The steps are taken in
                    two windows of the same program, one as it is and one that keeps nothing (the planted fault
                    top-tabs-uncached): after each step the two pictures of the title bar are the same, pixel for pixel.
                    The pane below is left out: it shows the time of day and how long a command has run
  TT2  nodes        one line of a pane changes 10 times a second: layout nodes a frame, median over 5 s, with 30 tabs on
                    top at most 20 more than with one (a kept strip of tabs is about 5 nodes by
                    the design, however many there are)
  TT3  stale-lines  TT1's steps with BOLTTY_CACHE_CHECK=1: no `stale-cache` line in the record
  TT4  scale        TT1's first steps at scale 1.5
  TT5  still-works  each after 1.5 s in which nothing changes: a click brings a tab to the front; a double click on a tab
                    opens its name's field; a drag moves the first tab to the third place, and a second drag the next one;
                    the close button of a tab in the middle closes that tab and no other
  TT6  no-old-hover the last tab closed by its button, a new one opened, the pointer moved off the tabs: no tab and no
                    close button is in the state hover

Planted faults (BOLTTY_CONTROL_FAULT), and the checks each must fail:
  top-tabs-uncached     every tab is laid out anew                TT2
  tab-key-misses-state  a tab's name and state are not compared   TT1 TT3 TT4
Without --only, --fault runs those checks.

--shots keeps the pictures of steps that differ. Prints "PASS TTn name" or "FAIL TTn name: why" per check, then
"gate-top-tabs: PASS" (exit 0) or "gate-top-tabs: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import itertools
import json
import os
import statistics
import sys
import time
from collections.abc import Callable
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from pane_gate_kit import Expect, PaneWindow, Suite, need, take_lock, wait

CONFIG = {"command_input": "classic", "tools_panel": "off", "tab_style": "horizontal", "theme": "dark"}
REFERENCE = "top-tabs-uncached"
SETTLE = 0.6
WATCH = 5.0
NODES_MORE = 20
QUIET = 1.5
Step = tuple[str, Callable[[PaneWindow], object]]


# ---------------------------------------------------------------- what the steps do


def look(win: PaneWindow, **changed: object) -> None:
    """The settings file written anew with `changed`: a running window applies it."""
    first = win.first_settings = getattr(win, "first_settings", None) or win.config_values()
    Path(win.config_path).write_text(json.dumps({**first, **changed}), encoding="utf-8")
    time.sleep(1.5)


def size(win: PaneWindow, width: int) -> None:
    win.x("windowsize", "--sync", win.wid, str(width), str(win.ph))
    time.sleep(0.8)


def focus(win: PaneWindow) -> None:
    win.focus_window()
    time.sleep(0.4)


def tab(win: PaneWindow, index: int) -> list[int]:
    boxes = [c["box"] for c in win.buttons() if c.get("kind") == "tab"]
    need(len(boxes) > index, f"{len(boxes)} tabs drawn, no number {index}")
    return sorted(boxes)[index]


def on_tab(win: PaneWindow, index: int) -> None:
    x, y, w, h = tab(win, index)
    win.move(int(x + w / 3), int(y + h / 2))


def name(win: PaneWindow, index: int, text: str) -> None:
    win.owner.call(3, "tab_rename", tab_id=win.pane_of(index), name=text)


def tabs_open(win: PaneWindow, count: int) -> None:
    while len(win.workspace()["groups"]) < count:
        before = len(win.workspace()["groups"])
        win.key("ctrl+shift+t")
        need(wait(lambda before=before: len(win.workspace()["groups"]) > before, 20), "no new tab")
    time.sleep(1)
    win.show_tab(0)


def tab_closed(win: PaneWindow) -> None:
    count = len(win.workspace()["groups"])
    win.send(count - 1, "exit\r")
    need(wait(lambda: len(win.workspace()["groups"]) < count, 10), "the last tab did not close")


def middle(box: list[int]) -> tuple[int, int]:
    return int(box[0] + box[2] / 2), int(box[1] + box[3] / 2)


def close_button(win: PaneWindow, index: int) -> dict:
    """The close button of a tab, with the pointer on the tab, where every tab shows it."""
    on_tab(win, index)
    time.sleep(0.4)
    x, y, w, h = tab(win, index)

    def found() -> dict | None:
        for control in win.buttons():
            cx, cy = middle(control["box"])
            if str(control.get("label")).startswith("Close") and x <= cx < x + w and y <= cy < y + h:
                return control
        return None

    return need(wait(found, 2), f"no close button on tab {index}")


def close_by_button(win: PaneWindow, index: int) -> None:
    """The pointer stays where the button was."""
    count = len(win.workspace()["groups"])
    win.move(*middle(close_button(win, index)["box"]))
    time.sleep(QUIET)
    win.x("click", "1")
    need(wait(lambda: len(win.workspace()["groups"]) < count, 5), f"the close button of tab {index} closes nothing")


def new_tab(win: PaneWindow) -> None:
    count = len(win.workspace()["groups"])
    win.key("ctrl+shift+t")
    need(wait(lambda: len(win.workspace()["groups"]) > count, 20), "no new tab")
    time.sleep(1)


def drag_first(win: PaneWindow) -> None:
    """The first tab dragged to the third place, in small moves as a hand makes them."""
    (x, y), (_, _, w, _) = middle(tab(win, 0)), tab(win, 2)
    end = tab(win, 2)[0] + w * 3 // 4
    win.move(x, y)
    win.x("mousedown", "1")
    for part in range(1, 9):
        win.move(x + (end - x) * part // 8, y)
        time.sleep(0.05)
    win.x("mouseup", "1")
    time.sleep(0.3)


def agent_at_work(win: PaneWindow) -> None:
    win.owner.call(3, "agent_tool_set", tab_id=win.pane_of(1), name="Gate agent")
    win.send(1, "sleep 900\r")


def titled(win: PaneWindow) -> None:
    win.send(2, "printf '\\033]2;title-7\\007'; sleep 900\r")
    need(wait(lambda: any("title-7" in str(c.get("label")) for c in win.buttons()), 10), "the tab has no title-7")


def ended_behind(win: PaneWindow, index: int, command: str) -> None:
    """`command` in a tab out of sight, after a second in which the window can see that something runs there: whether a
    command that is over at once marks its tab depends on the moment, in every build."""
    win.send(index, f"sleep 1; {command}\r")
    time.sleep(1.5)


def order(win: PaneWindow) -> list[str]:
    return [win.pane_of(index) for index in range(len(win.workspace()["groups"]))]


TAB_STEPS: list[Step] = [
    ("five tabs", lambda w: tabs_open(w, 5)),
    ("the pointer on a tab", lambda w: on_tab(w, 2)),
    ("the pointer away", lambda w: w.away()),
    ("another in front", lambda w: w.show_tab(3)),
    ("the first in front", lambda w: w.show_tab(0)),
    ("a tab renamed", lambda w: name(w, 1, "renamed here")),
    ("the name taken back", lambda w: name(w, 1, "")),
    ("a program's title", titled),
    ("output behind", lambda w: ended_behind(w, 3, "echo behind")),
    ("a bell behind", lambda w: ended_behind(w, 1, "printf '\\a'")),
    ("a command that fails", lambda w: ended_behind(w, 4, "false")),
    ("an agent at work", agent_at_work),
    ("a tab opened", lambda w: tabs_open(w, 6)),
    ("a tab closed", tab_closed),
    ("a tab dragged", drag_first),
    ("dragged again", drag_first),
    ("the pointer off the tabs", lambda w: w.away()),
    ("the last closed by its button", lambda w: close_by_button(w, len(w.workspace()["groups"]) - 1)),
    ("a new one under the pointer", new_tab),
    ("the pointer off it", lambda w: w.away()),
    ("ten tabs", lambda w: tabs_open(w, 10)),
    ("in a narrow window", lambda w: size(w, 760)),
    ("the width back", lambda w: size(w, w.pw)),
    ("a light theme", lambda w: look(w, theme="light")),
    ("square corners", lambda w: look(w, corner_roundness="square")),
    ("round corners", lambda w: look(w, corner_roundness="round")),
    ("another interface font", lambda w: look(w, ui_font_family="Geist")),
    ("the first settings", look),
    ("the keyboard lost", lambda w: w.unfocus()),
    ("the keyboard back", focus),
]
SCALE_STEPS = TAB_STEPS[:11]


# ---------------------------------------------------------------- the checks


def pictures(suite: Suite, fault: str | None, steps: list[Step], scale: str) -> list[np.ndarray]:
    own, suite.fault = suite.fault, fault
    try:
        env = {"GPUI_X11_SCALE_FACTOR": scale}
        with suite.window(CONFIG, prompt=False, files={"bashrc-extra": "PS1='$ '\n"}, extra_env=env) as win:
            time.sleep(1)
            win.away()
            taken = []
            for number, (_, act) in enumerate(steps):
                act(win)
                time.sleep(SETTLE)
                # The title bar alone: the pane below shows the time of day and how long a command has run.
                _, top, _, height = need(win.landmark_box("title-bar"), "no title bar in the record")
                bar = np.asarray(win.shot(f"step-{number}"))[int(top) : int(top + height), :, :3]
                taken.append(bar.astype(np.uint8).copy())
            return taken
    finally:
        suite.fault = own


def same(suite: Suite, expect: Expect, steps: list[Step], scale: str) -> None:
    kept = pictures(suite, suite.fault, steps, scale)
    anew = pictures(suite, REFERENCE, steps, scale)
    changed = sum(not np.array_equal(a, b) for a, b in itertools.pairwise(anew))
    # Steps that change nothing on the screen would prove nothing.
    expect.that(changed >= len(steps) * 2 // 3, f"only {changed} of {len(steps) - 1} steps change the picture")
    for number, ((step, _), one, other) in enumerate(zip(steps, kept, anew, strict=True)):
        if one.shape != other.shape:
            expect.that(False, f"{step}: pictures of {one.shape} and {other.shape}")
            continue
        differs = np.any(one != other, axis=2)
        if not differs.any():
            continue
        rows, columns = np.where(differs)
        expect.that(False, f"{step}: {len(rows)} pixels differ, from {columns.min()},{rows.min()} to "
                           f"{columns.max()},{rows.max()}")
        if suite.shots:
            suite.shots.mkdir(parents=True, exist_ok=True)
            for word, picture in (("kept", one), ("anew", other)):
                Image.fromarray(picture).save(suite.shots / f"{scale}-{number:02}-{word}.png")


def tt1(suite: Suite, expect: Expect) -> None:
    same(suite, expect, TAB_STEPS, "1")


def drawn_frames(win: PaneWindow) -> list[list[str]]:
    """The frame trace's `draw` lines: when the frame ended, how long it took and its layout nodes."""
    lines = Path(win.env["BOLTTY_FRAME_TRACE"]).read_text(encoding="utf-8", errors="replace").splitlines()
    return [line.split(",") for line in lines if line.startswith("draw,")]


def nodes_drawn(win: PaneWindow) -> float:
    """The median of the layout nodes of the frames drawn while one line of the first pane changes 10 times a second."""
    ticks = "n=0; while [ $n -lt 80 ]; do n=$((n+1)); printf '\\033[7;1Htick %s \\033[24;40H' $n; sleep 0.1; done"
    (win.home / "ticks.sh").write_text(ticks + "\n")
    before = len(drawn_frames(win))
    win.send(0, "sh ~/ticks.sh\r")
    time.sleep(1 + WATCH)
    lines = drawn_frames(win)[before + 10 :]
    need(len(lines) >= 25, f"{len(lines)} frames in {WATCH:g} s of a line that changes 10 times a second")
    return statistics.median(float(line[3]) for line in lines)


def tt2(suite: Suite, expect: Expect) -> None:
    nodes = []
    for count in (1, 30):
        with suite.window(CONFIG, prompt=False) as win:
            tabs_open(win, count)
            time.sleep(2)
            nodes.append(nodes_drawn(win))
    expect.that(nodes[1] <= nodes[0] + NODES_MORE, f"{nodes[1]:g} layout nodes a frame with 30 tabs, {nodes[0]:g} with one")


def tt3(suite: Suite, expect: Expect) -> None:
    with suite.window(CONFIG, prompt=False, extra_env={"BOLTTY_CACHE_CHECK": "1"}) as win:
        for _, act in TAB_STEPS:
            act(win)
            time.sleep(SETTLE)
        stale = [line for line in win.records() if line.get("record") == "stale-cache"]
        expect.that(not stale, f"{len(stale)} stale-cache lines, the first: {str(stale[:1])[:300]}")


def tt4(suite: Suite, expect: Expect) -> None:
    same(suite, expect, SCALE_STEPS, "1.5")


def tt5(suite: Suite, expect: Expect) -> None:
    with suite.window(CONFIG, prompt=False) as win:
        tabs_open(win, 5)
        win.away()
        time.sleep(QUIET)
        win.move(*middle(tab(win, 2)))
        win.x("click", "1")
        expect.that(wait(lambda: win.workspace().get("active") == 2, 3), "a click does not bring the third tab forward")
        time.sleep(QUIET)
        win.move(*middle(tab(win, 1)))
        win.x("click", "--repeat", "2", "--delay", "60", "1")
        expect.that(wait(lambda: win.buttons(label="Tab name"), 3), "a double click opens no field for the tab's name")
        win.key("Escape")
        win.away()
        time.sleep(QUIET)
        a, b, c, d, e = order(win)
        for want in ([b, c, a, d, e], [c, a, b, d, e]):
            drag_first(win)
            wait(lambda want=want: order(win) == want, 2)
            expect.equal("the tabs' order after a drag", order(win), want)
        win.away()
        time.sleep(QUIET)
        left = order(win)
        close_by_button(win, 1)
        expect.equal("the tabs left", order(win), [left[0], *left[2:]])


def tt6(suite: Suite, expect: Expect) -> None:
    with suite.window(CONFIG, prompt=False) as win:
        tabs_open(win, 4)
        close_by_button(win, 3)
        new_tab(win)
        win.away()
        time.sleep(1)
        hovered = [c.get("label") for c in win.buttons() if c.get("state") == "hover"]
        expect.equal("controls in the state hover", hovered, [])


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "TT1": ("pictures", tt1),
    "TT2": ("nodes", tt2),
    "TT3": ("stale-lines", tt3),
    "TT4": ("scale", tt4),
    "TT5": ("still-works", tt5),
    "TT6": ("no-old-hover", tt6),
}
FAULTS = {"top-tabs-uncached": ("TT2",), "tab-key-misses-state": ("TT1", "TT3", "TT4")}


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", default="", help="comma-separated check numbers")
    parser.add_argument("--shots", type=Path, help="folder for the pictures of steps that differ")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    chosen = [number for number in args.only.split(",") if number] or list(FAULTS.get(args.fault, CHECKS))
    if unknown := [number for number in chosen if number not in CHECKS]:
        parser.error(f"unknown checks: {', '.join(unknown)}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(args.app).resolve()
    if not app.is_file():
        print(f"gate-top-tabs: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, args.fault, args.keep, "tt")
    suite.shots = args.shots
    for number in chosen:
        suite.run(number, *CHECKS[number])
    return suite.finish("gate-top-tabs")


if __name__ == "__main__":
    sys.exit(main())
