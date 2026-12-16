#!/usr/bin/env python3
"""Gate for smooth scrolling: the Smooth scrolling setting, lists that glide a wheel step or a Page key to the place
2.3.0 jumps to, the terminal's scrollback scrolling by pixels and settling on the line 2.3.0 lands on, a touchpad
that stays direct, output at the bottom that never glides, and the switches that turn it off.

Usage: gate_smooth_scroll.py --old PATH [--app PATH] [--fault NAME] [--keep] [--only S1,S2,...]

--app is the boltty under test (else $BOLTTY_BIN, else target/release/boltty); --old is a 2.3.0 boltty, whose jump
for one wheel notch and one Page Down is where every glide must end (S7, S8). The window runs in the pane gates'
harness (scripts/window-chrome/pane_gate_kit.py) on the test clock (BOLTTY_TEST_CLOCK) where a check steps time by
hand. The contract is scripts/window-chrome/RECORD.md, section "Motion" (motion lines named "scroll").

A glide takes 160 ms on the rulebook's curve, cubic-bezier(0.16, 1, 0.3, 1): sampled at 40, 80 and 160 ms after the
wheel step, the drawn offset is start + (target - start) x ease(t / 160) within 1 device px, and at 160 ms it is done
and exactly the target. One wheel notch over the terminal is 3 lines, as in 2.3.0 (and VTE).

Checks (each prints "PASS Sn name" or "FAIL Sn name: why"):

  S1  row        a fresh config: Settings > General has the row smooth_scrolling with a switch labelled "Smooth
                 scrolling", on; the row's landmark has default true, changed false, value "on"; opening Settings
                 writes no key.
  S2  reset      a click turns it off: within 2 s the file holds smooth_scrolling false, the row is changed and has
                 "Reset to default"; a click on that takes the key out of the file and the switch is on again.
  S3  terminal   400 lines of output; one notch up over the pane: the terminal's scroll line glides 0 -> 3 lines
                 (3 x line_px) on the curve; then two notches: on to 9 lines. At each end the server's
                 display_offset is 3 and 9 (as 2.3.0 lands), offset = display_offset x line_px exactly, and the
                 pane's first text row is drawn where it was before scrolling (a whole line, no pixels left over).
  S4  copy       at display_offset 9, a drag over the first three rows and Ctrl+Shift+C: the clipboard holds the
                 numbers the server's view shows in those rows, in order.
  S5  output     at the bottom, OUTPUT_ARRIVING (200) lines arriving over about 2 s with the clock still, more than
                 the pane's rows so the history grows: the server has them all, and the terminal wrote no unfinished
                 scroll line.
  S6  touchpad   with BOLTTY_TEST_WHEEL_PIXELS=25 (each wheel click arrives as 25 px, as a touchpad's), the clock
                 still: Settings' body moves 25 px in the event's own frame with no unfinished line; the terminal
                 is offset 25 px in the event's frame, and after the wheel stops it rests on a whole line
                 (offset = display_offset x line_px).
  S7  lists      one notch down over Settings (Terminal page), the editor and the side tabs: each list's scroll
                 line glides on the curve, travels at least 10 px, and comes to rest where --old jumps for the
                 same notch (the same scroll top, row position or first line); in Settings the drawn scroll top
                 at 80 ms is where the line's offset says, within 1 px. (2.3.0 does not scroll the Files tree or
                 the palette with the wheel, so there is no step of 2.3.0 for them to end on: not gated here.)
  S8  page       Page Down in the editor glides on the curve and ends on the first line --old shows after it.
  S9  off        smooth_scrolling false: a notch over Settings and over the terminal is final in its own frame (done,
                 animated false, no unfinished line), the terminal's display_offset 3 with the clock still.
  S10 no-motion  animations false with smooth_scrolling true: the same as S9.
  S11 idle       the real clock: after scrolling the terminal and Settings, 0 frames in 2 s.

Planted faults (a boltty built with the control-faults feature; the run ends with "fault run: failed checks [...]";
the check named must be among them):

  smooth-row-default-off         S1   the row's default is off
  smooth-reset-writes-default    S2   Reset to default writes smooth_scrolling true instead of removing the key
  terminal-scroll-jumps          S3   the terminal jumps 3 lines a notch
  scroll-settles-between-lines   S3   the terminal comes to rest half a line off a whole line
  selection-shifted-after-glide  S4   a selection after a glide takes the rows one line lower
  output-glides                  S5   output arriving at the bottom glides into place
  touchpad-glides                S6   pixel scrolling glides as a wheel does
  list-scroll-jumps              S7   lists jump
  list-step-differs              S7   a list's glide goes twice as far as 2.3.0's step
  page-key-jumps                 S8   Page keys jump in the editor
  smooth-off-glides              S9   lists and the terminal glide with smooth_scrolling false
  smooth-ignores-animations      S10  smooth scrolling stays on with animations false
  scroll-never-settles           S11  a finished glide keeps asking for frames
"""

from __future__ import annotations

import contextlib
import os
import re
import shutil
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "motion"))
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "window-chrome"))

import chrome_harness
from motion_kit import (
    PX,
    WHEEL_PIXELS_VARIABLE,
    ClockedWindow,
    Fail,
    Suite,
    check_curve,
    clocked_window,
    close,
    ease,
    keys_of,
    latest_motion,
    motion_lines,
    need,
    number,
    records_since,
    run_curve,
    shown,
    wait,
)
from pane_gate_kit import Expect

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


REPO = Path(__file__).resolve().parents[2]
APP = Path(arg("--app") or os.environ.get("BOLTTY_BIN") or REPO / "target/release/boltty").resolve()
OLD = arg("--old")
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = set((arg("--only") or "").split(",")) - {""}

KEY = "smooth_scrolling"
LABEL = "Smooth scrolling"
GLIDE = 160
SAMPLES = (40, 80, 160)
WHEEL_LINES = 3
TOUCHPAD_PX = 25
OUTPUT_LINES = 400
# S5's output: more lines than a pane has rows, so some of them go into the history while the view is at the bottom.
OUTPUT_ARRIVING = 200


# ---------------------------------------------------------------- helpers


def settle_real(cw: ClockedWindow) -> None:
    if cw.clock is None:
        time.sleep(1.0)
    else:
        cw.settle()


def snapshot(cw: ClockedWindow, pane: str) -> dict[str, Any]:
    return cw.owner.call(3, "snapshot", tab_id=pane)["snapshot"]


def view_rows(snap: dict[str, Any], rows: range) -> list[str]:
    cols, cells = int(snap.get("cols", 0)), snap.get("cells", [])
    return ["".join(str(c.get("ch", " ")) for c in cells[r * cols:(r + 1) * cols]).rstrip() for r in rows]


def fill_terminal(cw: ClockedWindow) -> str:
    pane = cw.pane_of(0)
    cw.input_to(pane, f"seq 1 {OUTPUT_LINES}\r")
    need(wait(lambda: int(snapshot(cw, pane).get("history", 0)) >= OUTPUT_LINES - 100, 10),
         f"{OUTPUT_LINES} lines of output in the history")
    settle_real(cw)
    return pane


def pane_point(cw: ClockedWindow) -> tuple[int, int]:
    x, y, w, h = cw.pane_box(0)
    return x + w // 2, y + h // 3


def notch(cw: ClockedWindow, point: tuple[int, int], down: bool, count: int = 1) -> None:
    cw.wheel(point[0], point[1], count, down=down)


def first_row_top(cw: ClockedWindow) -> int | None:
    line = cw.landmark_lines("pane-text").get(0)
    return line["box"][1] if shown(line) else None


def glide(
    cw: ClockedWindow, key: str, action: Callable[[], None], reference: Callable[[], float | None] | None = None,
) -> tuple[dict[int, dict[str, Any] | None], list[str], float | None]:
    """The scroll line of `key` at 0, 40, 80 and 160 ms after `action`, the problems on the way, and `reference()`
    read in the frame at 80 ms."""
    lines, _, problems = run_curve(cw, "scroll", key, action, GLIDE, (40, 80))
    at_80 = reference() if reference and lines else None
    if lines:
        assert cw.clock is not None
        begin = int(lines[0].get("clock_ms") or cw.clock.now)  # type: ignore[union-attr]
        try:
            cw.step(begin + GLIDE - cw.clock.now)
            lines[GLIDE] = cw.line_at("scroll", key, begin + GLIDE)
        except Fail as error:
            problems.append(str(error))
        check_curve(problems, f"scroll {key}", lines, GLIDE, ease, {"offset": PX})
        end = lines.get(GLIDE) or {}
        if not close(end.get("offset"), number(end, "target") or -1e9, 0.01):
            problems.append(f"scroll {key}: ends at {end.get('offset')}, its target is {end.get('target')}")
    return lines, problems, at_80


def final_at_once(cw: ClockedWindow, expect: Expect, label: str, key: str, action: Callable[[], None]) -> None:
    mark = cw.act(action)
    if not wait(lambda: motion_lines(records_since(cw.win, mark), "scroll", key), 3):
        expect.problems.append(f"{label}: no scroll line after the notch")
        return
    time.sleep(0.5)
    lines = motion_lines(records_since(cw.win, mark), "scroll", key)
    unfinished = [line for line in lines if not line.get("done") or line.get("animated") is not False]
    expect.that(not unfinished, f"{label}: lines not final at once: {unfinished[:2]}")


def settings_body_point(cw: ClockedWindow) -> tuple[int, int]:
    panel = need(cw.landmark_box("settings-panel"), "Settings is open")
    return panel[0] + panel[2] * 2 // 3, panel[1] + panel[3] // 2


def settings_top(cw: ClockedWindow) -> float | None:
    top = ((cw.screen("settings") or {}).get("scroll") or {}).get("top")
    return float(top) if isinstance(top, (int, float)) else None


# ---------------------------------------------------------------- the lists of S7: set up, point, reference


class ListScene:
    """One list of S7: a window config, a set-up, where the wheel goes, the motion key and a reference reading
    (device px of a row or the scroll top, or the editor's first line) that a notch moves."""

    def __init__(self, name: str, config: dict[str, Any], files: dict[str, str] | None, height: int,
                 setup: Callable[[ClockedWindow], tuple[tuple[int, int], Callable[[], float | None]]],
                 key: Callable[[ClockedWindow], str | None], pixels: int) -> None:
        self.name, self.config, self.files, self.height = name, config, files, height
        self.setup, self.key, self.pixels = setup, key, pixels


def setup_settings(cw: ClockedWindow) -> tuple[tuple[int, int], Callable[[], float | None]]:
    cw.open_settings("Terminal")
    settle_real(cw)
    return settings_body_point(cw), lambda: settings_top(cw)


def setup_editor(cw: ClockedWindow) -> tuple[tuple[int, int], Callable[[], float | None]]:
    row = need(wait(lambda: next((c for c in cw.buttons(group="files") if c.get("label") == "long.txt"), None), 10),
               "long.txt in the Files tree")
    cw.click_box(row["box"])
    need(wait(lambda: shown(cw.landmark_lines("editor-text").get(0)), 8), "long.txt in the editor")
    settle_real(cw)
    x, y, w, h = cw.landmark_box("editor-text")

    def first() -> float | None:
        value = (cw.landmark_lines("editor-text").get(0) or {}).get("first")
        return float(value) if isinstance(value, (int, float)) else None

    return (x + w // 2, y + h // 3), first


def setup_side_tabs(cw: ClockedWindow) -> tuple[tuple[int, int], Callable[[], float | None]]:
    for _ in range(17):
        cw.open_tab()
    box = need(cw.landmark_box("side-tabs"), "the side tabs")
    # The list follows the newest tab to its end: back to its top first, a notch at a time.
    for _ in range(30):
        notch(cw, (box[0] + box[2] // 2, box[1] + box[3] // 2), down=False)
    settle_real(cw)

    def row_y() -> float | None:
        line = cw.rows_by_tab().get(8)
        return float(line["box"][1]) if shown(line) else None

    return (box[0] + box[2] // 2, box[1] + box[3] // 2), row_y


def editor_key(cw: ClockedWindow) -> str | None:
    return next((k for k in keys_of(cw, "scroll") if k.startswith("editor:")), None)


LONG = "".join(f"long line {n}\n" for n in range(1, 301))
LIST_SCENES = (
    ListScene("Settings", {}, None, 800, setup_settings, lambda cw: "settings", 1),
    ListScene("editor", {"tools_panel": "on", "tab_groups": "none"}, {"HIH/long.txt": LONG}, 800, setup_editor,
              editor_key, 0),
    ListScene("side tabs", {"tab_style": "vertical", "tab_groups": "none"}, None, 500, setup_side_tabs,
              lambda cw: "side-tabs", 1),
)


@contextlib.contextmanager
def logical_height(height: int) -> Iterator[None]:
    before = chrome_harness.LOGICAL_H
    chrome_harness.LOGICAL_H = height
    try:
        yield
    finally:
        chrome_harness.LOGICAL_H = before


def old_step(old: Suite, scene: ListScene, page: bool = False) -> tuple[float | None, float | None]:
    """The reference before and after one notch down (or Page Down) in --old, on the real clock."""
    with logical_height(scene.height), clocked_window(old, scene.config, clock=False, files=scene.files) as cw:
        point, reference = scene.setup(cw)
        before = reference()
        if page:
            cw.key("Next")
        else:
            notch(cw, point, down=True)
        time.sleep(1.0)
        return before, reference()


# ---------------------------------------------------------------- the checks


def s1(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, clock=False) as cw:
        cw.open_settings("General")
        found = cw.settings_row(KEY)
        if not found:
            expect.problems.append(f"no row {KEY} on General")
            return
        line, controls = found
        control = next((c for c in controls if c.get("kind") == "switch"), None)
        expect.that(control is not None and control.get("label") == LABEL,
                    f"row {KEY}'s switch {control and control.get('label')!r}, want {LABEL!r}")
        expect.that(control is not None and control.get("checked") is True, "the switch is not on")
        expect.equal("default", line.get("default"), True)
        expect.equal("changed", line.get("changed"), False)
        expect.equal("value", line.get("value"), "on")
        expect.that(KEY not in cw.config_values(), f"opening Settings wrote {KEY}")


def s2(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, clock=False) as cw:
        cw.open_settings("General")
        found = need(cw.settings_row(KEY), f"no row {KEY} on General")
        control = need(next((c for c in found[1] if c.get("kind") == "switch"), None), "no switch in the row")
        cw.click_box(control["box"])
        expect.that(wait(lambda: cw.config_values().get(KEY) is False, 2), f"the file holds {KEY} "
                    f"{cw.config_values().get(KEY)!r} after the click, want false")
        row = need(cw.settings_row(KEY), "the row after the click")
        expect.equal("changed after the click", row[0].get("changed"), True)
        reset = next((c for c in row[1] if c.get("label") == "Reset to default"), None)
        if reset is None:
            expect.problems.append("no Reset to default on the changed row")
            return
        cw.click_box(reset["box"])
        expect.that(wait(lambda: KEY not in cw.config_values(), 2),
                    f"after the reset the file still holds {KEY} {cw.config_values().get(KEY)!r}")
        row = need(cw.settings_row(KEY), "the row after the reset")
        switch = next((c for c in row[1] if c.get("kind") == "switch"), None)
        expect.that(switch is not None and switch.get("checked") is True, "the switch is not on after the reset")


def terminal_glide(cw: ClockedWindow, expect: Expect, pane: str, count: int, offset_lines: int, rest_top: int) -> None:
    key = f"terminal:{pane}"
    point = pane_point(cw)
    lines, problems, _ = glide(cw, key, lambda: notch(cw, point, down=False, count=count))
    expect.problems += problems
    end = lines.get(GLIDE) or {}
    line_px = number(end, "line_px")
    if line_px is None or line_px <= 0:
        expect.problems.append(f"no line_px on the terminal's scroll line: {end}")
        return
    expect.that(close(end.get("offset"), offset_lines * line_px, 0.01),
                f"the terminal rests at offset {end.get('offset')}, want {offset_lines} x {line_px:g}")
    settled = wait(lambda: snapshot(cw, pane).get("display_offset") == offset_lines, 1.5)
    expect.that(settled, f"display_offset {snapshot(cw, pane).get('display_offset')}, want {offset_lines} as 2.3.0")
    expect.that(first_row_top(cw) == rest_top, f"the first text row is drawn at {first_row_top(cw)}, it rested at "
                f"{rest_top}")


def s3(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        pane = fill_terminal(cw)
        rest_top = need(first_row_top(cw), "no pane-text landmark")
        terminal_glide(cw, expect, pane, 1, WHEEL_LINES, rest_top)
        cw.settle()
        terminal_glide(cw, expect, pane, 2, 3 * WHEEL_LINES, rest_top)


def numbers(text: str) -> list[int]:
    return [int(n) for n in re.findall(r"\d+", text)]


def s4(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        pane = fill_terminal(cw)
        notch(cw, pane_point(cw), down=False, count=3)
        cw.settle()
        cw.settle()
        snap = snapshot(cw, pane)
        expect.equal("display_offset", snap.get("display_offset"), 3 * WHEEL_LINES)
        text = need(cw.landmark_lines("pane-text").get(0), "no pane-text landmark")
        x, y, _, h = text["box"]
        tops = text.get("row_tops") or []
        need(len(tops) >= 3, "pane-text has row_tops for three rows")
        right = cw.pane_box(0)[0] + cw.pane_box(0)[2] - 4
        cw.move(x + 1, y + tops[0] + h // 2)
        cw.x("mousedown", "1")
        cw.move(right, y + tops[2] + h // 2)
        cw.x("mouseup", "1")
        time.sleep(0.3)
        cw.key("ctrl+shift+c")
        time.sleep(0.5)
        copied = subprocess.run(["xclip", "-o", "-selection", "clipboard"], env=cw.env, capture_output=True,
                                text=True, timeout=10, check=False).stdout
        want = numbers("\n".join(view_rows(snapshot(cw, pane), range(3))))
        expect.that(want and numbers(copied) == want, f"copied {numbers(copied)}, the view's rows hold {want}")


def s5(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        pane = cw.pane_of(0)
        key = f"terminal:{pane}"
        mark = cw.mark()
        last = f"out{OUTPUT_ARRIVING}"
        cw.input_to(pane, f"for i in $(seq 1 {OUTPUT_ARRIVING}); do echo out$i; sleep 0.01; done\r")
        arrived = wait(lambda: last in "\n".join(view_rows(snapshot(cw, pane), range(64))), 15)
        expect.that(arrived, f"{last} never reached the pane")
        need(int(snapshot(cw, pane).get("history", 0)) > 0, "S5's output reached the history (the pane has fewer rows)")
        time.sleep(0.5)
        moving = [line for line in motion_lines(records_since(cw.win, mark), "scroll", key) if not line.get("done")]
        expect.that(not moving, f"output at the bottom glides: {moving[:2]}")


def s6(suite: Suite, expect: Expect) -> None:
    env = {WHEEL_PIXELS_VARIABLE: str(TOUCHPAD_PX)}
    with clocked_window(suite, extra_env=env) as cw:
        cw.open_settings("Terminal")
        cw.settle()
        before = latest_motion(cw, "scroll", "settings")
        start = number(before, "offset") or 0.0
        point = settings_body_point(cw)
        mark = cw.act(lambda: notch(cw, point, down=True))
        lines = wait(lambda: motion_lines(records_since(cw.win, mark), "scroll", "settings"), 3)
        time.sleep(0.5)
        lines = motion_lines(records_since(cw.win, mark), "scroll", "settings")
        expect.that(lines and close(lines[-1].get("offset"), start + TOUCHPAD_PX, 0.5),
                    f"Settings after a {TOUCHPAD_PX} px event: {lines[-1:] or 'no line'}, want offset "
                    f"{start + TOUCHPAD_PX:g}")
        expect.that(lines and all(line.get("done") for line in lines), f"Settings glides a touchpad: {lines[:2]}")
        cw.key("Escape")
        cw.settle()
        pane = fill_terminal(cw)
        key = f"terminal:{pane}"
        mark = cw.act(lambda: notch(cw, pane_point(cw), down=False))
        first = wait(lambda: motion_lines(records_since(cw.win, mark), "scroll", key), 3)
        expect.that(first and close(first[0].get("offset"), TOUCHPAD_PX, 0.5),
                    f"the terminal's first line after a {TOUCHPAD_PX} px event: {(first or ['none'])[0]}")
        cw.settle()
        cw.settle()
        end = latest_motion(cw, "scroll", key) or {}
        line_px = number(end, "line_px") or 0.0
        offset = snapshot(cw, pane).get("display_offset")
        expect.that(end.get("done") is True and line_px > 0 and isinstance(offset, int)
                    and close(end.get("offset"), offset * line_px, 0.01),
                    f"after the wheel stops the terminal rests at {end.get('offset')} with display_offset {offset} "
                    f"and line_px {line_px}")


def s7(suite: Suite, expect: Expect) -> None:
    if not OLD:
        expect.problems.append("needs --old (a 2.3.0 boltty) for the step to end on")
        return
    old = Suite(Path(OLD).resolve(), None, KEEP, "boltty-scroll-old")
    try:
        for scene in LIST_SCENES:
            want_before, want_after = old_step(old, scene)
            if want_before is None or want_after is None or want_before == want_after:
                expect.problems.append(f"{scene.name}: --old shows no step ({want_before} -> {want_after})")
                continue
            with logical_height(scene.height), clocked_window(suite, scene.config, files=scene.files) as cw:
                point, reference = scene.setup(cw)
                cw.settle()
                key = scene.key(cw) or ""
                before = reference()
                lines, problems, at_80 = glide(cw, key, lambda point=point: notch(cw, point, down=True), reference)
                expect.problems += [f"{scene.name}: {p}" for p in problems]
                cw.settle()
                after = reference()
                expect.that(after == want_after and before == want_before,
                            f"{scene.name}: {before} -> {after}, 2.3.0 {want_before} -> {want_after}")
                start, end = number(lines.get(0), "offset"), number(lines.get(GLIDE), "offset")
                if start is None or end is None or abs(end - start) < 10:
                    expect.problems.append(f"{scene.name}: the scroll line travels {start} -> {end}")
                    continue
                if scene.pixels:
                    expect.that(close(abs(end - start), abs(want_after - want_before), 0.5),
                                f"{scene.name}: glides {end - start:g} px, 2.3.0 steps "
                                f"{want_after - want_before:g}")
                    middle = number(lines.get(80), "offset")
                    if scene.name == "Settings" and middle is not None and before is not None:
                        want = before + (middle - start)
                        expect.that(close(at_80, want, PX),
                                    f"{scene.name}: drawn at {at_80} at 80 ms, the offset puts it at {want:g}")
    finally:
        shutil.rmtree(old.work, ignore_errors=True)


def s8(suite: Suite, expect: Expect) -> None:
    if not OLD:
        expect.problems.append("needs --old (a 2.3.0 boltty) for Page Down to end on")
        return
    scene = LIST_SCENES[1]
    old = Suite(Path(OLD).resolve(), None, KEEP, "boltty-scroll-old")
    try:
        want_before, want_after = old_step(old, scene, page=True)
    finally:
        shutil.rmtree(old.work, ignore_errors=True)
    with clocked_window(suite, scene.config, files=scene.files) as cw:
        _, reference = scene.setup(cw)
        cw.settle()
        key = need(editor_key(cw), "no scroll line for the editor")
        before = reference()
        _, problems, _ = glide(cw, key, lambda: cw.key("Next"))
        expect.problems += problems
        cw.settle()
        after = reference()
        expect.that(want_before != want_after and (before, after) == (want_before, want_after),
                    f"Page Down: first line {before} -> {after}, 2.3.0 {want_before} -> {want_after}")


def jumps(suite: Suite, expect: Expect, config: dict[str, Any]) -> None:
    with clocked_window(suite, config) as cw:
        cw.open_settings("Terminal")
        cw.settle()
        point = settings_body_point(cw)
        final_at_once(cw, expect, "Settings", "settings", lambda: notch(cw, point, down=True))
        cw.key("Escape")
        cw.settle()
        pane = fill_terminal(cw)
        final_at_once(cw, expect, "terminal", f"terminal:{pane}", lambda: notch(cw, pane_point(cw), down=False))
        expect.that(wait(lambda: snapshot(cw, pane).get("display_offset") == WHEEL_LINES, 1.5),
                    f"display_offset {snapshot(cw, pane).get('display_offset')} with the clock still, want 3")


def s9(suite: Suite, expect: Expect) -> None:
    jumps(suite, expect, {KEY: False})


def s10(suite: Suite, expect: Expect) -> None:
    jumps(suite, expect, {KEY: True, "animations": False})


def s11(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, clock=False) as cw:
        fill_terminal(cw)
        notch(cw, pane_point(cw), down=False, count=2)
        time.sleep(0.5)
        cw.open_settings("Terminal")
        notch(cw, settings_body_point(cw), down=True, count=2)
        cw.away()
        time.sleep(1.0)
        before = cw.frame_count()
        time.sleep(2.0)
        drawn = cw.frame_count() - before
        expect.that(drawn == 0, f"{drawn} frames in 2 s after the scrolling ended")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "S1": ("row", s1), "S2": ("reset", s2), "S3": ("terminal", s3), "S4": ("copy", s4), "S5": ("output", s5),
    "S6": ("touchpad", s6), "S7": ("lists", s7), "S8": ("page", s8), "S9": ("off", s9), "S10": ("no-motion", s10),
    "S11": ("idle", s11),
}


def main() -> int:
    unknown = ONLY - set(CHECKS)
    if unknown:
        print(f"unknown checks: {sorted(unknown)}")
        return 2
    suite = Suite(APP, FAULT, KEEP, "boltty-scroll")
    for number_, (name, check) in CHECKS.items():
        if ONLY and number_ not in ONLY:
            continue
        suite.run(number_, name, check)
    failed = [n for n, passed in suite.results.items() if not passed]
    if FAULT:
        print(f"fault run: failed checks {failed}", flush=True)
    status = suite.finish("gate_smooth_scroll")
    if ONLY and not status:
        print("PARTIAL")
        return 1
    print("FAIL" if status else "PASS")
    return status


if __name__ == "__main__":
    sys.exit(main())
