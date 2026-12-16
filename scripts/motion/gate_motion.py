#!/usr/bin/env python3
"""Gate for the window's motion: every row of the motion table, the caret, Animations off, idle and unfocused
windows, and the hover fade on rows and tabs.

Usage: gate_motion.py [--app PATH] [--fault NAME] [--keep] [--only M1,M2,...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb in the pane gates' harness
(scripts/window-chrome/pane_gate_kit.py). Most checks run the window on the test clock (BOLTTY_TEST_CLOCK, a build
with control-faults) and step it by hand, so the drawn values at 0, 40, 80 ... ms are exact. The contract is
scripts/window-chrome/RECORD.md, section "Motion".

The curve is the rulebook's cubic-bezier(0.16, 1, 0.3, 1) (`ease`); closing motions are linear. Every sample must
hold progress = elapsed / duration (within 0.02) and value = from + (to - from) x curve(elapsed / duration), within
1 device px for positions and sizes, 1 degree for the chevron and 0.02 for opacities; the last sample is done, with
progress 1. `from` is the motion's first line, drawn in the press's own frame with progress 0; `to` the last.

  name        what          duration  samples (ms)        fields
  switch      knob, track   160 ease  40 80 160           knob_x, track
  segment     plate         160 ease  40 80 160           plate_x, plate_w
  field-ring  ring          160 ease  40 80 160           ring_opacity
  check-mark  mark          160 ease  40 80 160           opacity
  caret       glide         120 ease  30 60 120           x, y
  caret       blink         time 1000 (on 0-450, fades to 0 by 600, off to 900, back to 1 by 1000)
  popover     opening       160 ease  40 80 160           opacity 0 -> 1, offset 4 -> 0
  popover     closing       100 lin   50 100              opacity 1 -> 0, offset 0 -> 4
  dialog      opening       240 ease  60 120 240          panel_opacity = scrim_opacity 0 -> 1, rise 4 -> 0
  dialog      closing       160 lin   80 160              opacity 1 -> 0, rise 0 -> 4
  fold        shut, open    240 ease  60 120 240          height full <-> 0, chevron 90 <-> 0
  card        in            240 ease  60 120 240          opacity 0 -> 1, offset 8 -> 0
  card        out           160 lin   80 160              opacity 1 -> 0, offset stays 0
  panel       shown, hidden 240 ease  60 120 240          width 0 <-> full; the pane's box changes once, at 240
  hover       rows, tabs    160 ease  40 80 160           fill 0 -> 1

Checks (each prints "PASS Mn name" or "FAIL Mn name: why"):

  M1  switch     Settings > Terminal's osc52_write switch: in the press's frame, with the clock still, the switch is
                 checked the other way and the settings file holds the new value; 0.5 s of real time later, the
                 clock still, the knob has not moved; then the curve; the track's colour at 80 ms is the blend
                 from + (to - from) x ease(0.5) within 3 per channel; the knob travels at least 4 px.
  M2  reverse    a second press 40 ms into M1's motion starts a new motion from the knob's drawn place (within 1 px),
                 which at 80 ms after it is x40 + (from - x40) x ease(0.5) and at 160 ms is exactly where the knob
                 rested before the first press; the switch and the file end as they started.
  M3  segment    Appearance's corner_roundness segments (a click on Round) and the input's Shell, Agent and Ask
                 switcher (a click on Agent): the plate's curve; it travels at least 4 px.
  M4  ring       General's notify_after_seconds field, clicked: the ring's opacity 0 -> 1 on the curve.
  M5  mark       Appearance: a click on another dark theme's card: its check mark 0 -> 1 on the curve; the card it
                 leaves ends at 0.
  M6  glide      the command input, "abcdefgh" typed, then Home: the caret glides 120 ms; the editor, Ctrl+End in a
                 40-line file: the same; each travels at least 20 px.
  M7  blink      cursor_blink on, cursor_blink_time_ms 1000: after a key, the caret's opacity is 1 at 200 ms, 0.5
                 within 0.1 at 525, 0 at 700, 0.5 within 0.1 at 950 and 1 at 1000; at 12 s (past the 10 s timeout)
                 it is 1, and a further clock step draws no frame.
  M8  menus      the app menu opens and closes on its curves, the palette opens on its curve; every popover line has
                 scale 1, and the app menu's item labels have the same width and height at 40 ms as at 160 ms.
  M9  dialogs    Settings opens and closes on its curves, panel and scrim within 0.01 of each other at every sample;
                 the close question opens on its curve.
  M10 folds      a side tabs project header shuts and opens on the curve, the chevron turning; its rows keep their
                 height while they are clipped; a folder of the Files tree opens on the curve.
  M11 cards      the AI features card slides in and fades out on its curves; the window notice after the stop key
                 slides in on the curve.
  M12 panels     the tools panel shows and hides, the help panel shows, on the curve; the pane's box is the old one
                 at 60 and 120 ms and the new one at 240.
  M13 hover      the pointer on a side tabs row and on a top tab: the fill on the curve.
  M14 off        animations false: a switch, the app menu, Settings and the caret's jump are final (done, animated
                 false) in their first line, no line of theirs is ever unfinished, and a clock step draws no frame.
  M15 idle       the real clock: after a switch, a menu and Settings opened and closed, 0 frames in 2 s.
  M16 unfocused  the real clock, the window unfocused: a switch changed through the settings file is drawn final at
                 once (no unfinished line), at most 2 frames in the 2 s after, then 0 in 2 s.
  M17 closed     the test clock: the app menu closed with Esc (100 ms), Settings closed with Esc (160 ms) and the AI
                 features card answered with Keep them on (160 ms) are gone from the record in the frame drawn at the
                 end of their closing motion, or at the latest after one more step of the clock by 16 ms: the menu's
                 and Settings' screen lines hold no controls, the card's landmark is absent and no Keep them on is
                 drawn; each closing motion's last line is done.
  M18 ends       the real clock (no test clock, so nothing but the window decides when frames come): each motion
                 below writes its done line, at its target, no later than its duration plus FRAME_SLACK (50 ms) of
                 motion time after its first line, and 0.6 s after the input the element's latest line is that done
                 line: the input's caret jumping to Home and back to End (glide 120 ms), the caret after ten spaces
                 typed at once (its latest line done 0.7 s later), Settings > Terminal's osc52_write switch (160 ms),
                 Settings closing with Esc (160 ms), the app menu opening (160 ms) and closing (100 ms); the closed
                 ones are gone from the record (as M17).
  M19 cells      animations off, the default 16 px font (a cell 9.6 px wide before the window snaps the text to device
                 px). In the command input, full blocks (U+2588) typed one line: the caret's recorded x equals the
                 blocks' drawn right edge within 0.5 px after 30 blocks at the end, after 60 at the end, and after Home
                 and 30 Rights in the 60-block line (the edge measured after 30). A drawn right edge is the last column
                 whose brightness is past the midpoint between the row's darkest and brightest pixel, plus one, read
                 with the caret at Home. In the editor, a file holding one line of 40 vertical bars (short enough to show
                 whole in the pane): after Home and 20 Rights and at the end, the caret stands 20 and 40 drawn steps
                 right of its place at Home within 1 px, the step being the distance between the first and the last
                 bar's centre over 39.
  M20 rows       the real clock: a file of 80 lines in the editor. The caret's recorded top (its motion line's y, the
                 place it is drawn) lies within 1 px of its row's drawn top (the editor-text landmark's top plus that
                 row's entry in row_tops), with the caret at rest 0.6 s after the key: at line 1 (Ctrl+Home), at line 6
                 (five Downs), and after the text was scrolled down three wheel notches and the scroll ended, on the
                 row clicked fourth from the top of the view.

Planted faults (a boltty built with the control-faults feature; the run ends with "fault run: failed checks [...]";
the check named must be among them):

  motion-clock-ignored     M1   motions run on the real clock, not the test clock
  switch-knob-linear       M1   the knob slides on a linear curve
  state-waits-for-motion   M1   the switch's state and the file change when the motion ends
  reverse-from-end         M2   a second press starts its motion from the first one's end
  segment-plate-snaps      M3   the plate jumps to its place
  field-ring-snaps         M4   the ring shows at once
  check-mark-snaps         M5   the mark shows at once
  caret-glide-snaps        M6   the caret jumps
  caret-blink-cuts         M7   the blink cuts on and off at half the blink time, as 2.3.0 does
  menu-scaled              M8   a menu grows from 0.96 to 1 while it opens
  menu-out-slow            M8   a menu closes on the opening's 160 ms curve
  dialog-scrim-apart       M9   the scrim fades over 160 ms while the panel takes 240
  fold-stretches           M10  folding rows are drawn squashed instead of clipped
  fold-snaps               M10  folds open and shut at once
  card-no-slide            M11  cards fade in without the 8 px slide
  pane-reflows-each-frame  M12  the pane is laid out again in every frame of a panel's slide
  hover-rows-snap          M13  list rows and tabs show their hover fill at once
  motion-while-off         M14  the switch's knob slides with animations off
  motion-never-stops       M15  a finished motion keeps asking for frames
  motion-while-unfocused   M16  an unfocused window animates
  close-fade-keeps-last-frame
                           M17  a closing fade's last frame still draws the element at opacity 0 and records it open,
                                with no frame after it
  caret-glide-stalls       M18  the caret glide's last frame is never drawn: the glide stops short of its target and
                                writes no done line until something else draws
  caret-cell-drift         M19  the caret is placed by the raw cell width (column x advance) while the text cells are
                                snapped to device px, so it drifts along a line
  editor-caret-off-row     M20  the editor's caret is drawn lower than its row by the code's top padding
"""

from __future__ import annotations

import json
import os
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent))

from motion_kit import (
    CLOCK_VARIABLE,
    MOTION_CONFIG,
    OPACITY,
    PX,
    Clock,
    ClockedWindow,
    Fail,
    Suite,
    check_curve,
    clocked_window,
    close,
    ease,
    keys_of,
    latest_motion,
    linear,
    motion_lines,
    need,
    number,
    records_since,
    run_curve,
    shown,
    wait,
)
from pane_gate_kit import Expect
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


REPO = Path(__file__).resolve().parents[2]
APP = Path(arg("--app") or os.environ.get("BOLTTY_BIN") or REPO / "target/release/boltty").resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = set((arg("--only") or "").split(",")) - {""}

DEGREE = 1.0
SWITCH_KEY = "osc52_write"
FIELD_KEY = "notify_after_seconds"


# ---------------------------------------------------------------- finding things in the record


def group_controls(
    cw: ClockedWindow, group: str, enough: Callable[[list[dict[str, Any]]], bool] | None = None,
) -> list[dict[str, Any]]:
    """The open Settings page's controls of `group`, scrolled down a wheel notch at a time until `enough` holds
    (by default: there are some, and all are wholly in view)."""
    panel = cw.landmark_box("settings-panel") or [0, 0, 800, 600]
    x, y = panel[0] + panel[2] * 2 // 3, panel[1] + panel[3] // 2
    for _ in range(40):
        controls = cw.buttons(group=group, screen="settings")
        if (enough or (lambda cs: bool(cs) and all(c.get("visible", True) for c in cs)))(controls):
            return controls
        cw.wheel(x, y, 1, down=True)
        cw.settle()
    return []


def row_controls(cw: ClockedWindow, key: str) -> list[dict[str, Any]]:
    return group_controls(cw, f"row:{key}")


def control_of(cw: ClockedWindow, key: str, kind: str) -> dict[str, Any] | None:
    return next((c for c in row_controls(cw, key) if c.get("kind") == kind), None)


def settings(cw: ClockedWindow, page: str) -> None:
    cw.open_settings(page)
    cw.settle()


def main_control(cw: ClockedWindow, label: str, kind: str | None = None) -> dict[str, Any] | None:
    return next((c for c in cw.buttons(label=label) if kind is None or c.get("kind") == kind), None)


def screen_with_group(cw: ClockedWindow, group: str) -> str | None:
    """The name of the screen whose latest line holds a control of `group`."""
    latest: dict[str, dict[str, Any]] = {}
    for line in cw.records():
        if line.get("record") == "screen":
            latest[str(line.get("screen"))] = line
    for name, line in latest.items():
        if any(c.get("group") == group for c in line.get("controls", [])):
            return name
    return None


def travel(problems: list[str], label: str, lines: dict[int, Any], field: str, least: float, end: int) -> None:
    begin, last = number(lines.get(0), field), number(lines.get(end), field)
    if begin is not None and last is not None and abs(last - begin) < least:
        problems.append(f"{label}: {field} moves {abs(last - begin):.2f}, want at least {least:g}")


def curve_check(
    cw: ClockedWindow,
    expect: Expect,
    label: str,
    name: str,
    key: str,
    action: Callable[[], None],
    duration: int,
    samples: tuple[int, ...],
    fields: dict[str, float],
    curve: Callable[[float], float] = ease,
    least: tuple[str, float] | None = None,
    at_start: Callable[[dict[str, Any]], list[str]] | None = None,
) -> dict[int, dict[str, Any] | None]:
    lines, _, problems = run_curve(cw, name, key, action, duration, samples, at_start)
    if lines:
        check_curve(problems, label, lines, duration, curve, fields)
        if least:
            travel(problems, label, lines, least[0], least[1], duration)
    expect.problems += problems
    return lines


def ends(expect: Expect, label: str, line: dict[str, Any] | None, want: dict[str, float], tolerance: float) -> None:
    for field, value in want.items():
        expect.that(close((line or {}).get(field), value, tolerance),
                    f"{label}: {field} {(line or {}).get(field)} at its end, want {value:g}")


def begins(expect: Expect, label: str, line: dict[str, Any] | None, want: dict[str, float], tolerance: float) -> None:
    for field, value in want.items():
        expect.that(close((line or {}).get(field), value, tolerance),
                    f"{label}: {field} {(line or {}).get(field)} at its start, want {value:g}")


def wait_line(cw: ClockedWindow, test: Callable[[], Any], what: str, seconds: float = 5.0) -> Any:
    return need(wait(test, seconds), what)


# ---------------------------------------------------------------- M1 and M2: the switch


def switch(cw: ClockedWindow) -> dict[str, Any]:
    return need(control_of(cw, SWITCH_KEY, "switch"), f"no switch in row {SWITCH_KEY} on Terminal")


def m1(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        settings(cw, "Terminal")
        control = switch(cw)
        was = bool(control.get("checked"))
        key = f"row:{SWITCH_KEY}"
        rest = need(latest_motion(cw, "switch", key), f"no motion line for switch {key} at rest")
        expect.that(rest.get("done") is True, f"the switch's line at rest is not done: {rest}")

        def at_start(first: dict[str, Any]) -> list[str]:
            wrong = []
            now = wait(lambda: bool((switch_now(cw) or {}).get("checked")) != was, 1.0)
            if not now:
                wrong.append("the switch is not checked the other way while the clock stands at the press")
            if cw.config_values().get(SWITCH_KEY) != (not was):
                wrong.append(f"the file holds {SWITCH_KEY} {cw.config_values().get(SWITCH_KEY)!r} at the press, "
                             f"want {not was!r}")
            if not close(first.get("knob_x"), number(rest, "knob_x") or -1e9, PX):
                wrong.append(f"the knob starts at {first.get('knob_x')}, it rested at {rest.get('knob_x')}")
            time.sleep(0.5)
            still = latest_motion(cw, "switch", key) or {}
            if still.get("done") or not close(still.get("progress"), 0.0, 0.001):
                wrong.append(f"0.5 s of real time with the clock still moved the knob: {still}")
            return wrong

        lines = curve_check(cw, expect, "switch", "switch", key, lambda: cw.click_box(control["box"]), 160,
                            (40, 80, 160), {"knob_x": PX}, least=("knob_x", 4.0), at_start=at_start)
        begin, middle, last = lines.get(0), lines.get(80), lines.get(160)
        colours = [(line or {}).get("track") for line in (begin, middle, last)]
        if all(isinstance(c, list) and len(c) == 4 for c in colours):
            want = [a + (b - a) * ease(0.5) for a, b in zip(colours[0], colours[2], strict=True)]
            expect.that(all(abs(g - w) <= 3 for g, w in zip(colours[1], want, strict=True)),
                        f"track colour {colours[1]} at 80 ms, want {[round(w) for w in want]} within 3")
        else:
            expect.problems.append(f"no track colour [r, g, b, a] in the switch's lines: {colours}")


def switch_now(cw: ClockedWindow) -> dict[str, Any] | None:
    return next((c for c in cw.buttons(group=f"row:{SWITCH_KEY}", screen="settings") if c.get("kind") == "switch"),
                None)


def m2(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        settings(cw, "Terminal")
        control = switch(cw)
        was = bool(control.get("checked"))
        key = f"row:{SWITCH_KEY}"
        rest = need(latest_motion(cw, "switch", key), "no motion line for the switch at rest")
        home = need(number(rest, "knob_x"), "no knob_x at rest")
        assert cw.clock is not None
        mark = cw.act(lambda: cw.click_box(control["box"]))
        begin = cw.clock.now
        need(cw.started("switch", key, mark), "no motion after the first press")
        cw.step(40)
        x40 = need(number(cw.line_at("switch", key, begin + 40), "knob_x"), "no knob_x at 40 ms")
        time.sleep(0.6)  # two clicks closer together would be a double click
        mark = cw.act(lambda: cw.click_box(control["box"]))
        again = cw.started("switch", key, mark)
        if again is None:
            expect.problems.append("no new motion after the second press")
            return
        expect.that(again.get("clock_ms") == begin + 40, f"the second motion starts at {again.get('clock_ms')}")
        expect.that(close(again.get("knob_x"), x40, PX), f"the second motion starts at {again.get('knob_x')}, "
                    f"the knob was drawn at {x40:.2f}")
        cw.step(80)
        middle = cw.line_at("switch", key, begin + 120)
        want = x40 + (home - x40) * ease(0.5)
        expect.that(close((middle or {}).get("knob_x"), want, PX),
                    f"knob {(middle or {}).get('knob_x')} 80 ms into the reverse, want {want:.2f}")
        cw.step(80)
        last = cw.line_at("switch", key, begin + 200)
        expect.that((last or {}).get("done") is True, f"the reverse is not done after 160 ms: {last}")
        expect.that(close((last or {}).get("knob_x"), home, 0.01), f"the knob ends at {(last or {}).get('knob_x')}, "
                    f"it rested at {home}")
        expect.that(bool((switch_now(cw) or {}).get("checked")) == was, "the switch does not end as it started")
        expect.that(bool(cw.config_values().get(SWITCH_KEY, False)) == was, "the file does not end as it started")


# ---------------------------------------------------------------- M3 to M5: segments, the ring, the mark


def m3(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        settings(cw, "Appearance")
        round_segment = next((c for c in row_controls(cw, "corner_roundness") if c.get("label") == "Round"), None)
        need(round_segment, "no Round segment in row corner_roundness")
        curve_check(cw, expect, "Settings segment", "segment", "row:corner_roundness",
                    lambda: cw.click_box(round_segment["box"]), 160, (40, 80, 160),
                    {"plate_x": PX, "plate_w": PX}, least=("plate_x", 4.0))
        cw.key("Escape")
        cw.settle()
        agent = need(main_control(cw, "Agent", "segment"), "no Agent segment under the pane")
        curve_check(cw, expect, "input switcher", "segment", str(agent.get("group")),
                    lambda: cw.click_box(agent["box"]), 160, (40, 80, 160), {"plate_x": PX, "plate_w": PX},
                    least=("plate_x", 4.0))


def m4(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        settings(cw, "General")
        field = need(control_of(cw, FIELD_KEY, "field"), f"no field in row {FIELD_KEY}")
        lines = curve_check(cw, expect, "field ring", "field-ring", f"id:{field.get('id')}",
                            lambda: cw.click_box(field["box"]), 160, (40, 80, 160), {"ring_opacity": OPACITY})
        begins(expect, "field ring", lines.get(0), {"ring_opacity": 0.0}, OPACITY)
        ends(expect, "field ring", lines.get(160), {"ring_opacity": 1.0}, OPACITY)


def m5(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        settings(cw, "Appearance")
        def shown_cards(controls: list[dict[str, Any]]) -> list[dict[str, Any]]:
            return [c for c in controls if c.get("kind") == "theme-card" and c.get("visible", True)]

        cards = shown_cards(group_controls(cw, "theme-dark", lambda cs: len(shown_cards(cs)) >= 2
                                           and any(c.get("checked") for c in shown_cards(cs))))
        chosen = next((c for c in cards if c.get("checked")), None)
        other = next((c for c in cards if not c.get("checked")), None)
        need(chosen and other, f"two dark theme cards, one chosen (cards: {[c.get('label') for c in cards]})")
        lines = curve_check(cw, expect, "check mark", "check-mark", f"theme:{other.get('label')}",
                            lambda: cw.click_box(other["box"]), 160, (40, 80, 160), {"opacity": OPACITY})
        begins(expect, "check mark", lines.get(0), {"opacity": 0.0}, OPACITY)
        ends(expect, "check mark", lines.get(160), {"opacity": 1.0}, OPACITY)
        left = latest_motion(cw, "check-mark", f"theme:{chosen.get('label')}")
        expect.that((left or {}).get("done") is True and close((left or {}).get("opacity"), 0.0, OPACITY),
                    f"the card left behind ends with its mark at {(left or {}).get('opacity')}")


# ---------------------------------------------------------------- M6 and M7: the caret


def caret_key(cw: ClockedWindow, prefix: str) -> str | None:
    return next((k for k in keys_of(cw, "caret") if k.startswith(prefix)), None)


def m6(suite: Suite, expect: Expect) -> None:
    text = "".join(f"line {n}\n" for n in range(1, 41))
    with clocked_window(suite, {"tools_panel": "on", "tab_groups": "none"}, files={"HIH/glide.txt": text}) as cw:
        cw.type("abcdefgh")
        cw.settle()
        key = need(caret_key(cw, "command-input:"), "no caret line for the command input")
        lines = curve_check(cw, expect, "input caret", "caret", key, lambda: cw.key("Home"), 120, (30, 60, 120),
                            {"x": PX, "y": PX}, least=("x", 20.0))
        del lines
        row = wait(lambda: next((c for c in cw.buttons(group="files") if c.get("label") == "glide.txt"), None), 10)
        need(row, "glide.txt in the Files tree")
        cw.click_box(row["box"])
        cw.settle()
        need(wait(lambda: shown(cw.landmark_lines("editor-text").get(0)), 8), "glide.txt in the editor")
        cw.settle()
        key = need(caret_key(cw, "editor:"), "no caret line for the editor")
        curve_check(cw, expect, "editor caret", "caret", key, lambda: cw.key("ctrl+End"), 120, (30, 60, 120),
                    {"x": PX, "y": PX}, least=("y", 20.0))


def m7(suite: Suite, expect: Expect) -> None:
    config = {"cursor_blink": "on", "cursor_blink_time_ms": 1000, "cursor_blink_timeout_s": 10}
    with clocked_window(suite, config) as cw:
        assert cw.clock is not None
        mark = cw.act(lambda: cw.type("a"))
        key = need(wait(lambda: caret_key(cw, "command-input:"), 3), "no caret line for the command input")
        begin = cw.clock.now
        need(wait(lambda: any(m.get("clock_ms") == begin
                              for m in motion_lines(records_since(cw.win, mark), "caret", key)), 3),
             "no caret line in the key's frame")
        for elapsed, want, tolerance, frame in ((200, 1.0, OPACITY, False), (525, 0.5, 0.1, True),
                                                (700, 0.0, OPACITY, True), (950, 0.5, 0.1, True),
                                                (1000, 1.0, OPACITY, True)):
            try:
                cw.step(begin + elapsed - cw.clock.now, expect_frame=frame)
            except Fail as error:
                expect.problems.append(f"blink at {elapsed} ms: {error}")
                continue
            line = latest_motion(cw, "caret", key)
            expect.that(close((line or {}).get("opacity"), want, tolerance),
                        f"caret opacity {(line or {}).get('opacity')} at {elapsed} ms, want {want:g}")
        cw.clock.set(begin + 12_000)
        time.sleep(1.0)
        line = latest_motion(cw, "caret", key)
        expect.that(close((line or {}).get("opacity"), 1.0, OPACITY),
                    f"caret opacity {(line or {}).get('opacity')} after the blink timeout, want 1")
        mark = cw.mark()
        cw.step(500, expect_frame=False)
        expect.that(cw.frames_drawn(mark) == 0, f"{cw.frames_drawn(mark)} frames for a clock step with the blink at "
                    "rest")


# ---------------------------------------------------------------- M8 and M9: menus and dialogs


def label_sizes(cw: ClockedWindow, screen: str) -> list[tuple[int, int]]:
    line = cw.screen(screen) or {}
    return [(c["label_box"][2], c["label_box"][3]) for c in line.get("controls", [])
            if c.get("kind") == "menu-item" and c.get("label_box")]


def m8(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        button = need(main_control(cw, "Boltty menu"), "no Boltty menu button")
        cw.click_box(button["box"])
        cw.settle()
        screen = need(screen_with_group(cw, "app-menu"), "the app menu's items")
        cw.key("Escape")
        cw.settle()
        sizes: dict[int, list[tuple[int, int]]] = {}
        assert cw.clock is not None
        lines, _, problems = run_curve(cw, "popover", screen, lambda: cw.click_box(button["box"]), 160, (40,))
        sizes[40] = label_sizes(cw, screen)
        if lines:
            begin = int(lines[0].get("clock_ms") or cw.clock.now - 40)  # type: ignore[union-attr]
            for elapsed in (80, 160):
                try:
                    cw.step(begin + elapsed - cw.clock.now)
                except Fail as error:
                    problems.append(str(error))
                    break
                lines[elapsed] = cw.line_at("popover", screen, begin + elapsed)
            check_curve(problems, "app menu opening", lines, 160, ease, {"opacity": OPACITY, "offset": PX})
            begins(expect, "app menu opening", lines.get(0), {"opacity": 0.0, "offset": 4.0}, 0.01)
            ends(expect, "app menu opening", lines.get(160), {"opacity": 1.0, "offset": 0.0}, 0.01)
        sizes[160] = label_sizes(cw, screen)
        expect.problems += problems
        expect.that(sizes[40] and sizes[40] == sizes[160],
                    f"menu item labels {sizes[40][:4]} at 40 ms, {sizes[160][:4]} at 160 ms")
        closing = curve_check(cw, expect, "app menu closing", "popover", screen, lambda: cw.key("Escape"), 100,
                              (50, 100), {"opacity": OPACITY, "offset": PX}, curve=linear)
        ends(expect, "app menu closing", closing.get(100), {"opacity": 0.0, "offset": 4.0}, 0.01)
        cw.settle()
        curve_check(cw, expect, "palette opening", "popover", "palette", lambda: cw.key("ctrl+shift+p"), 160,
                    (40, 80, 160), {"opacity": OPACITY, "offset": PX})
        scales = {line.get("scale") for line in motion_lines(cw.records(), "popover")}
        expect.that(scales == {1} or scales == {1.0}, f"popover lines' scale values {sorted(map(str, scales))}, "
                    "want only 1")


def m9(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        fields = {"panel_opacity": OPACITY, "scrim_opacity": OPACITY, "rise": PX}
        opening = curve_check(cw, expect, "Settings opening", "dialog", "settings", lambda: cw.key("ctrl+comma"),
                              240, (60, 120, 240), fields)
        begins(expect, "Settings opening", opening.get(0), {"panel_opacity": 0.0, "rise": 4.0}, 0.01)
        together(expect, "Settings opening", opening)
        closing = curve_check(cw, expect, "Settings closing", "dialog", "settings", lambda: cw.key("Escape"), 160,
                              (80, 160), fields, curve=linear)
        ends(expect, "Settings closing", closing.get(160), {"panel_opacity": 0.0, "rise": 4.0}, 0.01)
        together(expect, "Settings closing", closing)
        scales = {line.get("scale") for line in motion_lines(cw.records(), "dialog")}
        expect.that(scales == {1} or scales == {1.0}, f"dialog lines' scale values {sorted(map(str, scales))}")
        cw.settle()
        cw.start("rawprog")
        question = curve_check(cw, expect, "close question", "dialog", "close-question",
                               lambda: cw.key("ctrl+shift+w"), 240, (60, 120, 240), fields)
        together(expect, "close question", question)


def together(expect: Expect, label: str, lines: dict[int, dict[str, Any] | None]) -> None:
    for elapsed, line in sorted(lines.items()):
        panel, scrim = number(line, "panel_opacity"), number(line, "scrim_opacity")
        if panel is None or scrim is None or abs(panel - scrim) > 0.01:
            expect.problems.append(f"{label}: panel {panel} and scrim {scrim} at {elapsed} ms")


# ---------------------------------------------------------------- M10: folds


def group_header(cw: ClockedWindow, project: str) -> dict[str, Any] | None:
    return next((line for line in cw.landmark_lines("side-tab-group").values()
                 if line.get("project") == project and shown(line)), None)


def m10(suite: Suite, expect: Expect) -> None:
    files = {f"alpha/src/file{n}.txt": f"{n}\n" for n in range(1, 5)}
    with clocked_window(suite, {"tab_style": "vertical", "tools_panel": "on"}, files=files) as cw:
        cw.open_tab("beta")
        cw.open_tab("alpha")
        cw.settle()
        header = need(group_header(cw, "alpha"), "no side tabs header for project alpha")
        key = "side-tab-group:alpha"
        rows_before = {line.get("index"): line["box"][3] for line in cw.landmark_lines("side-tab-row").values()
                       if line.get("group") == "alpha" and shown(line)}
        assert cw.clock is not None
        shut = curve_check(cw, expect, "side tabs shutting", "fold", key, lambda: cw.click_box(header["box"]), 240,
                           (60, 120, 240), {"height": PX, "chevron": DEGREE}, least=("height", 10.0))
        begins(expect, "side tabs shutting", shut.get(0), {"chevron": 90.0}, DEGREE)
        ends(expect, "side tabs shutting", shut.get(240), {"height": 0.0, "chevron": 0.0}, 0.5)
        full = number(shut.get(0), "full")
        expect.that(full is not None and close(number(shut.get(0), "height"), full, PX),
                    f"the fold starts at height {number(shut.get(0), 'height')}, its full height is {full}")
        squashed = stretched_rows(cw, rows_before)
        expect.that(not squashed, f"rows drawn at another height while folding: {squashed}")
        opened = curve_check(cw, expect, "side tabs opening", "fold", key, lambda: cw.click_box(header["box"]), 240,
                             (60, 120, 240), {"height": PX, "chevron": DEGREE})
        ends(expect, "side tabs opening", opened.get(240), {"chevron": 90.0}, DEGREE)
        if full is not None:
            ends(expect, "side tabs opening", opened.get(240), {"height": full}, PX)
        folder = wait(lambda: next((c for c in cw.buttons(group="files") if c.get("label") == "src"), None), 10)
        need(folder, "no src folder in the Files tree")
        tree = curve_check(cw, expect, "Files folder opening", "fold", "files:src",
                           lambda: cw.click_box(folder["box"]), 240, (60, 120, 240),
                           {"height": PX, "chevron": DEGREE}, least=("height", 10.0))
        begins(expect, "Files folder opening", tree.get(0), {"height": 0.0, "chevron": 0.0}, 0.5)


def stretched_rows(cw: ClockedWindow, heights: dict[Any, int]) -> list[str]:
    """Rows of project alpha written during the fold with a height other than their height at rest."""
    wrong = []
    for line in cw.records():
        if (line.get("record") == "landmark" and line.get("name") == "side-tab-row" and line.get("group") == "alpha"
                and shown(line) and line.get("index") in heights and line["box"][3] != heights[line.get("index")]):
            wrong.append(f"row {line.get('index')} {line['box'][3]} high, at rest {heights[line.get('index')]}")
    return wrong[:4]


# ---------------------------------------------------------------- M11: cards and notices


def m11(suite: Suite, expect: Expect) -> None:
    # The AI features card shows only in a window whose settings file holds no choice: a SideWindow with ask_ai.
    folder = suite.folder()
    clock = Clock(folder / "clock")
    config = {k: v for k, v in MOTION_CONFIG.items() if k != "agents"}
    win = SideWindow(folder, suite.app, config, fault=suite.fault, extra_env={CLOCK_VARIABLE: str(clock.path)},
                     keep=suite.keep, ask_ai=True)
    try:
        cw = ClockedWindow(win, clock)  # type: ignore[arg-type]
        first = wait(lambda: next((m for m in motion_lines(cw.records(), "card", "ai-first-start")
                                   if not m.get("done")), None), 15)
        if first is None:
            expect.problems.append("no card motion for the AI features card")
        else:
            begin = int(first.get("clock_ms", clock.now))
            lines: dict[int, dict[str, Any] | None] = {0: first}
            for elapsed in (60, 120, 240):
                try:
                    cw.step(begin + elapsed - clock.now)
                except Fail as error:
                    expect.problems.append(f"AI features card: {error}")
                    break
                lines[elapsed] = cw.line_at("card", "ai-first-start", begin + elapsed)
            problems: list[str] = []
            check_curve(problems, "AI features card in", lines, 240, ease, {"opacity": OPACITY, "offset": PX})
            expect.problems += problems
            begins(expect, "AI features card in", lines.get(0), {"opacity": 0.0, "offset": 8.0}, 0.01)
            keep = wait(lambda: next((c for c in cw.controls() if c.get("label") == "Keep them on"), None), 5)
            need(keep, "no Keep them on button")
            out = curve_check(cw, expect, "AI features card out", "card", "ai-first-start",  # type: ignore[arg-type]
                              lambda: cw.click_box(keep["box"]), 160, (80, 160), {"opacity": OPACITY, "offset": PX},
                              curve=linear)
            ends(expect, "AI features card out", out.get(160), {"opacity": 0.0, "offset": 0.0}, 0.01)
            expect.that(close((out.get(80) or {}).get("offset"), 0.0, PX),
                        f"the card moves while it leaves: offset {(out.get(80) or {}).get('offset')} at 80 ms")
        cw.settle()
        notice = curve_check(cw, expect, "window notice", "card", "window-notice",  # type: ignore[arg-type]
                             lambda: cw.key("ctrl+shift+Escape"), 240, (60, 120, 240),
                             {"opacity": OPACITY, "offset": PX})
        begins(expect, "window notice", notice.get(0), {"opacity": 0.0, "offset": 8.0}, 0.01)
        scales = {line.get("scale") for line in motion_lines(cw.records(), "card")}
        expect.that(scales == {1} or scales == {1.0}, f"card lines' scale values {sorted(map(str, scales))}")
    finally:
        win.close()


# ---------------------------------------------------------------- M12: panels


def pane_box(cw: ClockedWindow) -> list[int] | None:
    line = cw.landmark_lines("pane").get(0)
    return line.get("box") if shown(line) else None


def m12(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, {"tools_panel": "off"}) as cw:
        button = need(main_control(cw, "Tools panel"), "no Tools panel button")
        before = pane_box(cw)
        assert cw.clock is not None
        boxes: dict[int, Any] = {}
        lines, _, problems = run_curve(cw, "panel", "tools-panel", lambda: cw.click_box(button["box"]), 240, ())
        if lines:
            begin = int(lines[0].get("clock_ms", cw.clock.now))
            for elapsed in (60, 120, 240):
                try:
                    cw.step(begin + elapsed - cw.clock.now)
                except Fail as error:
                    problems.append(str(error))
                    break
                lines[elapsed] = cw.line_at("panel", "tools-panel", begin + elapsed)
                boxes[elapsed] = pane_box(cw)
            check_curve(problems, "tools panel showing", lines, 240, ease, {"width": PX})
            begins(expect, "tools panel showing", lines.get(0), {"width": 0.0}, 0.5)
            full = number(lines.get(240), "full")
            expect.that(full is not None and full > 100 and close(number(lines.get(240), "width"), full, PX),
                        f"the panel ends {number(lines.get(240), 'width')} wide, full {full}")
        expect.problems += problems
        expect.that(boxes.get(60) == before and boxes.get(120) == before,
                    f"pane box {boxes.get(60)} at 60 ms, {boxes.get(120)} at 120 ms, before {before}")
        expect.that(boxes.get(240) is not None and boxes.get(240) != before,
                    f"pane box {boxes.get(240)} at 240 ms, before {before}: no reflow at the end")
        cw.settle()
        hidden = curve_check(cw, expect, "tools panel hiding", "panel", "tools-panel",
                             lambda: cw.click_box(button["box"]), 240, (60, 120, 240), {"width": PX})
        ends(expect, "tools panel hiding", hidden.get(240), {"width": 0.0}, 0.5)
        cw.settle()
        curve_check(cw, expect, "help panel showing", "panel", "help-panel", lambda: cw.key("ctrl+shift+h"), 240,
                    (60, 120, 240), {"width": PX}, least=("width", 100.0))


# ---------------------------------------------------------------- M13: hover


def m13(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, {"tab_style": "vertical"}) as cw:
        cw.open_tab()
        cw.settle()
        row = need(next((c for c in cw.buttons(group="side-tabs") if c.get("kind") == "list-row"), None),
                   "no side tabs row")
        x, y, w, h = row["box"]
        curve_check(cw, expect, "side tabs row hover", "hover", f"id:{row.get('id')}",
                    lambda: cw.move(x + w // 2, y + h // 2), 160, (40, 80, 160), {"fill": OPACITY})
    with clocked_window(suite, {"tab_style": "horizontal"}) as cw:
        cw.open_tab()
        cw.settle()
        tab = need(next((c for c in cw.controls() if c.get("kind") == "tab" and not c.get("checked")), None),
                   "no inactive top tab")
        x, y, w, h = tab["box"]
        lines = curve_check(cw, expect, "tab hover", "hover", f"id:{tab.get('id')}",
                            lambda: cw.move(x + w // 2, y + h // 2), 160, (40, 80, 160), {"fill": OPACITY})
        begins(expect, "tab hover", lines.get(0), {"fill": 0.0}, OPACITY)


# ---------------------------------------------------------------- M14 to M16: off, idle, unfocused


def final_at_once(cw: ClockedWindow, expect: Expect, label: str, name: str, key: str | None,
                  action: Callable[[], None]) -> None:
    mark = cw.act(action)
    found = wait(lambda: motion_lines(records_since(cw.win, mark), name, key), 3)
    if not found:
        expect.problems.append(f"{label}: no {name} line after the press")
        return
    time.sleep(0.4)
    lines = motion_lines(records_since(cw.win, mark), name, key)
    unfinished = [line for line in lines if not line.get("done") or line.get("animated") is not False]
    expect.that(not unfinished, f"{label}: lines not final at once: {unfinished[:2]}")
    after = cw.mark()
    cw.step(40, expect_frame=False)
    expect.that(cw.frames_drawn(after) == 0, f"{label}: {cw.frames_drawn(after)} frames for a clock step")


def m14(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, {"animations": False}) as cw:
        settings(cw, "Terminal")
        control = switch(cw)
        final_at_once(cw, expect, "switch", "switch", f"row:{SWITCH_KEY}", lambda: cw.click_box(control["box"]))
        cw.key("Escape")
        cw.settle()
        button = need(main_control(cw, "Boltty menu"), "no Boltty menu button")
        final_at_once(cw, expect, "app menu", "popover", None, lambda: cw.click_box(button["box"]))
        cw.key("Escape")
        cw.settle()
        final_at_once(cw, expect, "Settings", "dialog", "settings", lambda: cw.key("ctrl+comma"))
        cw.key("Escape")
        cw.settle()
        cw.type("abcdefgh")
        cw.settle()
        final_at_once(cw, expect, "caret", "caret", None, lambda: cw.key("Home"))


def busy_window(cw: ClockedWindow) -> None:
    """A switch, the app menu and Settings, each opened and closed, on the real clock."""
    settings(cw, "Terminal")
    cw.click_box(switch(cw)["box"])
    time.sleep(0.5)
    cw.key("Escape")
    time.sleep(0.5)
    button = need(main_control(cw, "Boltty menu"), "no Boltty menu button")
    cw.click_box(button["box"])
    time.sleep(0.5)
    cw.key("Escape")
    cw.away()


def m15(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, clock=False) as cw:
        busy_window(cw)
        time.sleep(1.0)
        before = cw.frame_count()
        time.sleep(2.0)
        drawn = cw.frame_count() - before
        expect.that(drawn == 0, f"{drawn} frames in 2 s after the last motion ended")


def m16(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, clock=False) as cw:
        settings(cw, "Terminal")
        was = bool(switch(cw).get("checked"))
        cw.away()
        cw.unfocus()
        time.sleep(1.5)
        mark = cw.mark()
        frames_before = cw.frame_count()
        data = json.loads(Path(cw.config_path).read_text(encoding="utf-8"))
        data[SWITCH_KEY] = not was
        Path(cw.config_path).write_text(json.dumps(data), encoding="utf-8")
        written = time.monotonic()
        found = wait(lambda: motion_lines(records_since(cw.win, mark), "switch", f"row:{SWITCH_KEY}"), 4)
        if not found:
            expect.problems.append("the switch drew no motion line for the change in the file")
        # The settings file is read every 500 ms: 2 s from the write covers the change and its frames.
        time.sleep(max(0.0, 2.0 - (time.monotonic() - written)))
        lines = motion_lines(records_since(cw.win, mark), "switch", f"row:{SWITCH_KEY}")
        unfinished = [line for line in lines if not line.get("done")]
        expect.that(not unfinished, f"the unfocused window drew the switch moving: {unfinished[:2]}")
        first = cw.frame_count() - frames_before
        expect.that(first <= 2, f"{first} frames in the 2 s after the change, want at most 2")
        before = cw.frame_count()
        time.sleep(2.0)
        expect.that(cw.frame_count() - before == 0, f"{cw.frame_count() - before} frames in the next 2 s")


# ---------------------------------------------------------------- M17: closed means gone


CLOSE_EXTRA_STEP = 16


def screen_closed(cw: ClockedWindow, screen: str) -> bool:
    """Whether the latest line of `screen` holds no controls (or there is none)."""
    return not (cw.screen(screen) or {}).get("controls")


def gone_after_close(
    cw: ClockedWindow,
    expect: Expect,
    label: str,
    name: str,
    key: str,
    action: Callable[[], None],
    duration: int,
    gone: Callable[[], bool],
) -> None:
    """Closes with `action` while the clock stands still, steps it to the closing motion's end and checks that the
    element is gone from the record then, or at the latest after one more step of CLOSE_EXTRA_STEP ms."""
    assert cw.clock is not None
    mark = cw.act(action)
    begin = cw.clock.now
    if cw.started(name, key, mark) is None:
        expect.problems.append(f"{label}: no closing motion line after the close")
        return
    try:
        cw.step(begin + duration - cw.clock.now)
    except Fail as error:
        expect.problems.append(f"{label}: {error}")
        return
    last = cw.line_at(name, key, begin + duration)
    expect.that(bool(last) and bool(last.get("done")),
                f"{label}: the closing motion's line at {duration} ms is {last}, want a done line")
    if wait(gone, 1.0):
        return
    cw.step(CLOSE_EXTRA_STEP, expect_frame=False)
    expect.that(bool(wait(gone, 1.0)),
                f"{label}: still recorded as drawn {duration + CLOSE_EXTRA_STEP} ms after the close "
                f"({duration} ms closing motion)")


def m17(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite) as cw:
        button = need(main_control(cw, "Boltty menu"), "no Boltty menu button")
        cw.click_box(button["box"])
        cw.settle()
        screen = need(screen_with_group(cw, "app-menu"), "the app menu's items")
        gone_after_close(cw, expect, "app menu", "popover", screen, lambda: cw.key("Escape"), 100,
                         lambda: screen_closed(cw, screen))
        cw.settle()
        cw.key("ctrl+comma")
        cw.settle()
        need(not screen_closed(cw, "settings"), "Settings did not open")
        gone_after_close(cw, expect, "Settings", "dialog", "settings", lambda: cw.key("Escape"), 160,
                         lambda: screen_closed(cw, "settings"))
    # The AI features card shows only in a window whose settings file holds no choice, as in M11.
    folder = suite.folder()
    clock = Clock(folder / "clock")
    config = {k: v for k, v in MOTION_CONFIG.items() if k != "agents"}
    win = SideWindow(folder, suite.app, config, fault=suite.fault, extra_env={CLOCK_VARIABLE: str(clock.path)},
                     keep=suite.keep, ask_ai=True)
    try:
        cw = ClockedWindow(win, clock)  # type: ignore[arg-type]
        need(wait(lambda: shown(cw.landmark_lines("ai-first-start").get(0)), 15), "no AI features card")
        cw.settle()
        keep = need(wait(lambda: next((c for c in cw.controls() if c.get("label") == "Keep them on"), None), 5),
                    "no Keep them on button")

        def card_gone() -> bool:
            return not shown(cw.landmark_lines("ai-first-start").get(0)) and not any(
                c.get("label") == "Keep them on" for c in cw.controls())

        gone_after_close(cw, expect, "AI features card", "card", "ai-first-start",
                         lambda: cw.click_box(keep["box"]), 160, card_gone)
    finally:
        win.close()


# ---------------------------------------------------------------- M18: motions end on the real clock


FRAME_SLACK = 50


def ends_in_time(
    cw: ClockedWindow,
    expect: Expect,
    label: str,
    name: str,
    key: str,
    action: Callable[[], None],
    duration: int,
) -> None:
    """On the real clock: `action` starts a motion of (name, key), whose done line must come no later than `duration`
    plus FRAME_SLACK ms of motion time after its first line, and still be the element's latest line 0.6 s later."""
    mark = cw.act(action)
    first = cw.started(name, key, mark)
    if first is None:
        expect.problems.append(f"{label}: no motion line after the input")
        return
    start = int(first.get("clock_ms") or 0)
    time.sleep((duration + 600) / 1000)
    lines = motion_lines(records_since(cw.win, mark), name, key)
    done = next((line for line in lines if line.get("done") and int(line.get("clock_ms") or 0) >= start), None)
    if done is None:
        expect.problems.append(f"{label}: no done line {duration + 600} ms after the input (latest {lines[-1:]})")
        return
    late = int(done.get("clock_ms") or 0) - start
    expect.that(late <= duration + FRAME_SLACK,
                f"{label}: done {late} ms after its first line, want at most {duration} + {FRAME_SLACK}")
    expect.that(close(done.get("progress"), 1.0, 0.001), f"{label}: done line with progress {done.get('progress')}")
    expect.that(lines[-1] is done or lines[-1] == done, f"{label}: a line after the done one: {lines[-1]}")


def m18(suite: Suite, expect: Expect) -> None:
    with clocked_window(suite, clock=False) as cw:
        cw.type("abcdefgh")
        time.sleep(0.8)
        key = need(caret_key(cw, "command-input:"), "no caret line for the command input")
        ends_in_time(cw, expect, "caret to Home", "caret", key, lambda: cw.key("Home"), 120)
        ends_in_time(cw, expect, "caret to End", "caret", key, lambda: cw.key("End"), 120)
        mark = cw.mark()
        cw.type(" " * 10)
        time.sleep(0.7)
        typed = motion_lines(records_since(cw.win, mark), "caret", key)
        expect.that(bool(typed) and bool(typed[-1].get("done")),
                    f"caret after ten spaces: latest line {typed[-1:]} 0.7 s later, want a done line")
        settings(cw, "Terminal")
        time.sleep(0.6)
        control = switch(cw)
        ends_in_time(cw, expect, "switch", "switch", f"row:{SWITCH_KEY}", lambda: cw.click_box(control["box"]), 160)
        ends_in_time(cw, expect, "Settings closing", "dialog", "settings", lambda: cw.key("Escape"), 160)
        expect.that(bool(wait(lambda: screen_closed(cw, "settings"), 0.5)), "Settings: still recorded as drawn")
        time.sleep(0.6)
        button = need(main_control(cw, "Boltty menu"), "no Boltty menu button")
        mark = cw.mark()
        cw.click_box(button["box"])
        screen = need(wait(lambda: screen_with_group(cw, "app-menu"), 3), "the app menu's items")
        first = cw.started("popover", screen, mark)
        if first is None:
            expect.problems.append("app menu opening: no motion line")
        else:
            time.sleep(0.76)
            lines = motion_lines(records_since(cw.win, mark), "popover", screen)
            done = next((line for line in lines if line.get("done")), None)
            late = None if done is None else int(done.get("clock_ms") or 0) - int(first.get("clock_ms") or 0)
            expect.that(late is not None and late <= 160 + FRAME_SLACK,
                        f"app menu opening: done {late} ms after its first line, want at most 160 + {FRAME_SLACK}")
        ends_in_time(cw, expect, "app menu closing", "popover", screen, lambda: cw.key("Escape"), 100)
        expect.that(bool(wait(lambda: screen_closed(cw, screen), 0.5)), "app menu: still recorded as drawn")


# ---------------------------------------------------------------- M19: the caret on the cell edge


BLOCK = "\u2588"
# One stem per cell in the editor; the line is short enough to show whole in the editor pane beside the tools.
BAR = "|"
EDITOR_BARS = 40
INPUT_EDGE = 0.5
EDITOR_EDGE = 1.0


def run_end(image: Any, row: int, start: int, stop: int) -> int | None:
    """The drawn right edge of the bright run that begins at or after `start` on `row`: its last bright column plus
    one. Bright is past the midpoint between the darkest and brightest pixel of row[start:stop]."""
    line = image[row, max(0, start):stop].sum(axis=1)
    if line.size == 0 or int(line.max()) - int(line.min()) < 150:
        return None
    middle = (int(line.max()) + int(line.min())) / 2
    bright = [i for i, value in enumerate(line) if value > middle]
    if not bright:
        return None
    first = bright[0]
    last = first
    for i in bright[1:]:
        if i - last > 1:
            break
        last = i
    return max(0, start) + last + 1


def caret_at(cw: ClockedWindow, key: str) -> dict[str, Any]:
    time.sleep(0.4)
    return need(latest_motion(cw, "caret", key), f"no caret line for {key}")


def cell_edges(cw: ClockedWindow, expect: Expect, label: str, key: str, tolerance: float,
               append: Callable[[int], None]) -> None:
    """`append(n)` adds n blocks at the caret; the caret goes Home and End with the keys. Each step makes sure the
    input holds all the blocks typed so far before it measures: xdotool now and then drops a key while it types a
    character outside the keymap, so the missing blocks are typed again (at the end, where the caret is)."""

    def holds(total: int) -> None:
        for _ in range(4):
            if wait(lambda: cw.input_text().count(BLOCK) == total, 2):
                return
            missing = total - cw.input_text().count(BLOCK)
            if missing <= 0:
                break
            append(missing)
        need(cw.input_text().count(BLOCK) == total,
             f"{label}: the input holds {cw.input_text().count(BLOCK)} blocks, want {total}")

    append(30)
    holds(30)
    end30 = caret_at(cw, key)
    cw.key("Home")
    home = caret_at(cw, key)
    row = int(number(home, "y") or 0) + 6
    left = int(number(home, "x") or 0)
    shot = cw.shot("cells-30")
    edge30 = run_end(shot, row, left + 2, left + 2000)
    cw.key("End")
    append(30)
    holds(60)
    end60 = caret_at(cw, key)
    cw.key("Home")
    caret_at(cw, key)
    shot = cw.shot("cells-60")
    edge60 = run_end(shot, row, left + 2, left + 4000)
    cw.key("Home", *(["Right"] * 30))
    middle = caret_at(cw, key)
    if edge30 is None or edge60 is None:
        expect.problems.append(f"{label}: no run of blocks found on row {row} (edges {edge30}, {edge60})")
        return
    for what, line, edge in (("after 30 at the end", end30, edge30), ("after 60 at the end", end60, edge60),
                             ("after Home and 30 Rights", middle, edge30)):
        x = number(line, "x")
        expect.that(x is not None and abs(x - edge) <= tolerance,
                    f"{label} {what}: caret x {x}, the blocks' drawn edge {edge} (within {tolerance:g} px)")


def runs(image: Any, row: int, start: int, stop: int) -> list[tuple[int, int]]:
    """The bright runs on `row` between `start` and `stop`, each (first column, last column)."""
    line = image[row, max(0, start):stop].sum(axis=1)
    if line.size == 0 or int(line.max()) - int(line.min()) < 150:
        return []
    middle = (int(line.max()) + int(line.min())) / 2
    found: list[tuple[int, int]] = []
    for i, value in enumerate(line):
        if value <= middle:
            continue
        if found and i - found[-1][1] == 1:
            found[-1] = (found[-1][0], i)
        else:
            found.append((i, i))
    return [(max(0, start) + a, max(0, start) + b) for a, b in found]


def editor_edges(cw: ClockedWindow, expect: Expect, key: str) -> None:
    """The editor holds a line of EDITOR_BARS vertical bars, one stem each: their drawn step is the distance between
    the first and the last stem's centre over EDITOR_BARS - 1. The caret at Home is the line's start; after Home and
    half as many Rights, and at the end, it must stand that many drawn steps further."""
    cw.key("End")
    end = caret_at(cw, key)
    half = EDITOR_BARS // 2
    cw.key("Home", *(["Right"] * half))
    middle = caret_at(cw, key)
    cw.key("Home")
    home = caret_at(cw, key)
    row = int(number(home, "y") or 0) + 6
    left = int(number(home, "x") or 0)
    # The caret stands left of the first bar at Home; its own column is left out of the runs.
    stems = runs(cw.shot("editor-bars"), row, left + 2, left + 4000)
    x0 = number(home, "x")
    if len(stems) != EDITOR_BARS or x0 is None:
        expect.problems.append(f"editor: {len(stems)} stems found on row {row}, want {EDITOR_BARS} "
                               f"(caret at Home x {x0})")
        return
    step = ((stems[-1][0] + stems[-1][1]) - (stems[0][0] + stems[0][1])) / 2 / (EDITOR_BARS - 1)
    for what, line, columns in ((f"after Home and {half} Rights", middle, half), ("at the end", end, EDITOR_BARS)):
        x, want = number(line, "x"), x0 + columns * step
        expect.that(x is not None and abs(x - want) <= EDITOR_EDGE,
                    f"editor {what}: caret x {x}, want {want:.1f} ({columns} drawn steps of {step:.3f} px from Home, "
                    f"within {EDITOR_EDGE:g} px)")


def m19(suite: Suite, expect: Expect) -> None:
    config = {"animations": False, "tools_panel": "on", "tab_groups": "none"}
    with clocked_window(suite, config, clock=False, files={"HIH/cells.txt": f"{BAR * EDITOR_BARS}\n"}) as cw:
        cw.type("a")
        cw.key("BackSpace")
        key = need(wait(lambda: caret_key(cw, "command-input:"), 3), "no caret line for the command input")
        cell_edges(cw, expect, "input", key, INPUT_EDGE, lambda n: cw.type(BLOCK * n))
        cw.key("ctrl+u")
        row = wait(lambda: next((c for c in cw.buttons(group="files") if c.get("label") == "cells.txt"), None), 10)
        need(row, "cells.txt in the Files tree")
        cw.click_box(row["box"])
        need(wait(lambda: shown(cw.landmark_lines("editor-text").get(0)), 8), "cells.txt in the editor")
        time.sleep(0.5)
        cw.key("ctrl+Home")
        editor = need(wait(lambda: caret_key(cw, "editor:"), 3), "no caret line for the editor")
        editor_edges(cw, expect, editor)


# ---------------------------------------------------------------- M20: the editor caret on its row


ROW_TOLERANCE = 1.0


def caret_on_row(cw: ClockedWindow, expect: Expect, label: str, key: str) -> None:
    """The caret at rest: its recorded top against the drawn top of the row its cursor is on."""
    time.sleep(0.6)
    caret = latest_motion(cw, "caret", key)
    text = cw.landmark_lines("editor-text").get(0)
    if not caret or not shown(text):
        expect.problems.append(f"{label}: no caret line ({caret}) or no editor text")
        return
    assert text is not None
    cursors = text.get("cursors") or []
    tops = text.get("row_tops") or []
    if not cursors:
        expect.problems.append(f"{label}: the editor text records no cursor")
        return
    row = int(cursors[-1][0]) - int(text.get("first") or 0)
    if not 0 <= row < len(tops):
        expect.problems.append(f"{label}: the cursor's line {cursors[-1][0]} is not drawn (first {text.get('first')}, "
                               f"{len(tops)} rows)")
        return
    want = text["box"][1] + tops[row]
    y = number(caret, "y")
    expect.that(y is not None and abs(y - want) <= ROW_TOLERANCE,
                f"{label}: caret top {y}, its row (drawn row {row}) starts at {want} (within {ROW_TOLERANCE:g} px)")


def m20(suite: Suite, expect: Expect) -> None:
    text = "".join(f"line {n}\n" for n in range(1, 81))
    config = {"tools_panel": "on", "tab_groups": "none"}
    with clocked_window(suite, config, clock=False, files={"HIH/rows.txt": text}) as cw:
        row = wait(lambda: next((c for c in cw.buttons(group="files") if c.get("label") == "rows.txt"), None), 10)
        need(row, "rows.txt in the Files tree")
        cw.click_box(row["box"])
        need(wait(lambda: shown(cw.landmark_lines("editor-text").get(0)), 8), "rows.txt in the editor")
        time.sleep(0.5)
        cw.key("ctrl+Home")
        key = need(wait(lambda: caret_key(cw, "editor:"), 3), "no caret line for the editor")
        caret_on_row(cw, expect, "line 1", key)
        cw.key(*(["Down"] * 5))
        caret_on_row(cw, expect, "line 6", key)
        before = need(cw.landmark_lines("editor-text").get(0), "the editor text")
        box = before["box"]
        x, y = box[0] + box[2] // 3, box[1] + box[3] // 2
        cw.wheel(x, y, 3, down=True)
        time.sleep(1.0)
        after = cw.landmark_lines("editor-text").get(0) or {}
        first = int(before.get("first") or 0)
        expect.that(int(after.get("first") or 0) > first,
                    f"the wheel did not scroll the editor (first {first}, then {after.get('first')})")
        tops = after.get("row_tops") or []
        if len(tops) > 3:
            middle = after["box"][1] + tops[3] + float(after.get("line_height") or 20) / 2
            cw.click_box([x - 1, middle - 1, 2, 2])
            caret_on_row(cw, expect, "after a scroll", key)
        else:
            expect.problems.append(f"after a scroll: {len(tops)} rows drawn")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "M1": ("switch", m1), "M2": ("reverse", m2), "M3": ("segment", m3), "M4": ("ring", m4), "M5": ("mark", m5),
    "M6": ("glide", m6), "M7": ("blink", m7), "M8": ("menus", m8), "M9": ("dialogs", m9), "M10": ("folds", m10),
    "M11": ("cards", m11), "M12": ("panels", m12), "M13": ("hover", m13), "M14": ("off", m14),
    "M15": ("idle", m15), "M16": ("unfocused", m16), "M17": ("closed", m17),
    "M18": ("ends", m18),
    "M19": ("cells", m19),
    "M20": ("rows", m20),
}


def main() -> int:
    unknown = ONLY - set(CHECKS)
    if unknown:
        print(f"unknown checks: {sorted(unknown)}")
        return 2
    suite = Suite(APP, FAULT, KEEP, "boltty-motion")
    for number_, (name, check) in CHECKS.items():
        if ONLY and number_ not in ONLY:
            continue
        suite.run(number_, name, check)
    failed = [n for n, passed in suite.results.items() if not passed]
    if FAULT:
        print(f"fault run: failed checks {failed}", flush=True)
    status = suite.finish("gate_motion")
    if ONLY and not status:
        print("PARTIAL")
        return 1
    print("FAIL" if status else "PASS")
    return status


if __name__ == "__main__":
    sys.exit(main())
