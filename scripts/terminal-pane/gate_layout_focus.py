#!/usr/bin/env python3
"""Gate for three layout and focus rules of the window: block headers in Classic mode, panels in narrow windows, and
keys that move focus between splits.

Usage: gate_layout_focus.py [--app PATH] [--fault NAME] [--keep] [--only M3,M5,M6]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness (scripts/side-tabs/side_window.py), one window per group, with a config.xml the gate writes. It reads
the control record (landmarks and controls), the session server's own copy of each pane (owner API `screen`: its
lines, rows and columns) and the workspace (owner API `workspace_get`: the panes and which one has the focus).

M3: block headers never cover text (Classic input, one pane, the harness's prompt "$ ")

  The pane runs `echo first-command`, then `printf '%s\\n'` with 95 x's, whose command line is longer than the
  grid is wide, so it reaches every column of its rows. The grid's geometry comes from the "pane-text" landmark (its
  left edge and top are the first cell's, its height is one row) and the server's column count (cell width = the
  landmark's width / columns).

  H1 headers-drawn      the record has at least two nonzero "meta-text" landmarks (the block headers), so H2 cannot
                        pass by drawing none.
  H2 headers-clear      no header box overlaps a row of the grid that holds text (prompt, command or output: every
                        nonblank line of the server's screen), within the grid's columns. Row N is drawn from
                        pane-text's top + row_tops[N] (the landmark's field: rows below a header sit lower) to that
                        plus one row height; a text row with no row_tops entry fails H2. A header may sit on a row of
                        its own or in a gutter outside the grid's columns, as docs/terminal.md's blocks expect
                        (usability report M3: "each block's header ... sits on its own line or in a gutter"). One
                        device pixel at the top and bottom of each row is allowed for rounding.

M5: the side tabs and the tools panel give way in narrow windows (side tabs, tools panel on, one pane)

  The design rulebook says nothing about narrow windows, so this gate proposes the rule:

    A pane keeps at least MIN_COLUMNS (60) columns while the window can give it that. When it cannot, the tools
    panel hides first; if that is still not enough, the side tabs collapse to an icon column (at most
    COLLAPSED_SIDE px wide, every tab still listed). Neither gives way further than needed: a panel stays at full
    width when the panes would keep MIN_COLUMNS with it. Giving way is not a setting: when the window is wide
    again both panels come back, and config.xml still says tools_panel on.

  60 rather than 80 keeps today's default window (1200 px, side tabs and tools panel, 73 columns) as it is; 80
  would hide the tools panel at the default size.

  Today's sizes, measured once on the window (2026-11-25): side tabs 236 px, tools panel 236 px, a pane's columns
  floor((pane width - 24) / 9.6), 1 px between panes. Worked out from them before the run, the expected state at each
  step ("tools" shown or hidden; "side" full or collapsed):

  W1 1400x900, one pane            tools shown, side full       (both shown: 927 px, 94 columns)
  W2 1200x800, one pane            tools shown, side full       (73 columns)
  W3 1000x800, one pane            tools hidden, side full      (with tools 52 columns; without, 77)
  W4  800x500, one pane            tools hidden, side collapsed (side full leaves 56 columns; collapsed 75 or more)
  W5 1400x900, two panes side by side (Ctrl+Shift+D)
                                   tools hidden, side collapsed (side full leaves 58 each; collapsed 67 or more)
  W6 1000x800, one pane and an agent pane beside it (the pane's "Agent" segment, a typed task, Alt+Return: Agent is a
     mode of the input since Y42 B, where Enter starts the agent in this pane and Alt+Enter in a split)
                                   tools hidden, side collapsed (even collapsed they get under 60: both give way)
  W7 1400x900, back to one pane (Ctrl+Shift+W on the agent pane)
                                   tools shown, side full, and config.xml tools_panel still "on"

  In every step the side tabs' list rows (group side-tabs) still list every tab (one row per tab of workspace_get).

M6: keys move the focus between splits (Classic input)

  No key exists for it today, in the old window or the new (crates/boltty-state/src/keys.rs, docs/shortcuts.md).
  The proposed binding is Ctrl+Alt+Left, Right, Up and Down (FOCUS_KEYS): Ctrl+arrows and Shift+arrows belong to
  the command input (words, selection), Alt+arrows to programs (readline, editors), and Ctrl+Alt+arrows is what
  Warp uses for panes on Linux. The layout is A | (B over C): one pane A, Ctrl+Shift+D opens B to its right,
  Ctrl+Shift+E opens C below B. The focused pane is where typing goes: the gate types `echo` with a marker of its
  own and finds the pane whose text holds it, within 1 s. (workspace_get's focus is not used: a click moves the
  window's focus without changing it.) Each check first puts the focus on its start pane with a click and confirms it
  by typing.

  F1 up            from C, Up focuses B.
  F2 down          from B, Down focuses C.
  F3 left          from C, Left focuses A.
  F4 right         from A, Right focuses B or C (both are to its right).
  F5 edge          from A, Left keeps A (no wrapping round).
  F6 click-sync    a click on A, then B, then C: each time, within 1 s, workspace_get's focus is the clicked pane,
                   so whatever reads the focus from the server (a restored layout, agents) sees the pane in use.

Prints one "PASS <check> name" or "FAIL <check> name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
Planted faults (a boltty built with the control-faults feature): --fault block-header-over-text must fail H2;
--fault panels-never-give-way must fail W3 to W6; --fault pane-focus-swapped must fail F3, F4 and F5;
--fault click-focus-unsaved must fail F6. A fault run
ends with "fault run: failed checks [...]".
"""

import os
import shutil
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = set(arg("--only", "").split(",")) - {""}

ABSENT = [0, 0, 0, 0]
SETTLE = 1.5  # after a resize, a split or a new pane, before measuring
FOCUS_SECONDS = 1.0
ROW_SLACK = 1  # device px at a row's top and bottom allowed for rounding
LONG_X = 95
MIN_COLUMNS = 60
COLLAPSED_SIDE = 56
FOCUS_KEYS = {
    "left": "ctrl+alt+Left",
    "right": "ctrl+alt+Right",
    "up": "ctrl+alt+Up",
    "down": "ctrl+alt+Down",
}

NAMES = {
    "H1": "headers-drawn",
    "H2": "headers-clear",
    "W1": "wide-one-pane",
    "W2": "default-one-pane",
    "W3": "tools-gives-way",
    "W4": "side-collapses",
    "W5": "two-panes",
    "W6": "agent-pane-beside",
    "W7": "panels-come-back",
    "F1": "up",
    "F2": "down",
    "F3": "left",
    "F4": "right",
    "F5": "edge",
    "F6": "click-sync",
}
GROUPS = {
    "M3": ("H1", "H2"),
    "M5": tuple(f"W{n}" for n in range(1, 8)),
    "M6": tuple(f"F{n}" for n in range(1, 7)),
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def wait_for(test, seconds):
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


# ---------------------------------------------------------------- reading the window


def landmark(win, name, index=0):
    return win.landmark_box(name, index)


def landmark_line(win, name, index=0):
    """The last line written for landmark `name`, with every field it carries ({} when none was written)."""
    return win.landmark_lines(name).get(index) or {}


def shown(box):
    return bool(box) and box != ABSENT


def screen_of(win, pane):
    return win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)


def focus(win):
    return win.workspace()["groups"][0]["focus"]


def main_controls(win):
    line = win.screen("main-window")
    return line.get("controls", []) if line else []


def config_writer(elements):
    body = "".join(f"  {element}\n" for element in elements)
    text = f'<?xml version="1.0"?>\n<boltty version="1">\n{body}</boltty>\n'

    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(text, encoding="utf-8")
        return path

    return write


def config_text(path, key):
    try:
        found = ET.parse(path).getroot().find(key)
    except (ET.ParseError, OSError):
        return None
    return (found.text or "").strip() if found is not None else None


COMMON = [
    "<new_window_panes>1</new_window_panes>",
    "<restore_layout>false</restore_layout>",
    "<animations>false</animations>",
    "<cursor_blink>off</cursor_blink>",
]


# ---------------------------------------------------------------- M3


def m3(win, path):
    win.send(0, "echo first-command\n")
    time.sleep(1.0)
    win.send(0, "printf '%s\\n' " + "x" * LONG_X + "\n")
    time.sleep(SETTLE)
    pane = win.panes()[0]
    screen = screen_of(win, pane)
    headers = [
        box
        for (name, _), box in latest(win).items()
        if name == "meta-text" and shown(box)
    ]
    check(
        "H1",
        len(headers) >= 2,
        f"{len(headers)} block header(s) drawn (want 2 or more)",
    )
    text = landmark(win, "pane-text")
    if not shown(text):
        check("H2", False, "no pane-text landmark to place the grid")
        return
    left, top, width, row_height = text
    right = left + width
    # Space between command blocks pushes the rows below a header down, so each row's drawn top comes from the
    # landmark's row_tops (RECORD.md), not from top + row * row_height.
    row_tops = landmark_line(win, "pane-text").get("row_tops") or []
    lines = screen["lines"]
    missing = [
        row for row, line in enumerate(lines) if line.strip() and row >= len(row_tops)
    ]
    if missing:
        check(
            "H2",
            False,
            f"the pane-text landmark gives no drawn top (row_tops, {len(row_tops)} entries) for text row(s) {missing}",
        )
        return
    covered = []
    for row, line in enumerate(lines):
        if not line.strip():
            continue
        band_top = top + row_tops[row] + ROW_SLACK
        band_bottom = top + row_tops[row] + row_height - ROW_SLACK
        for x, y, w, h in headers:
            if y < band_bottom and y + h > band_top and x < right and x + w > left:
                covered.append((row, line[:30], [x, y, w, h]))
    check(
        "H2",
        bool(headers) and not covered,
        f"{len(covered)} header/text overlap(s), first: row {covered[0][0]} {covered[0][1]!r} under header box "
        f"{covered[0][2]}"
        if covered
        else "no headers to check",
    )


def latest(win):
    found = {}
    for line in win.records():
        if line.get("record") == "landmark":
            found[(line["name"], line.get("index", 0))] = line.get("box")
    return found


# ---------------------------------------------------------------- M5


def panels(win):
    """('shown' or 'hidden', 'full' or 'collapsed' or 'gone', side box width, tool box width, every pane's columns,
    the side-tab rows listed)."""
    tools = landmark(win, "tools-panel")
    side = landmark(win, "side-tabs")
    tools_state = "shown" if shown(tools) else "hidden"
    if not shown(side):
        side_state = "gone"
    elif side[2] <= COLLAPSED_SIDE:
        side_state = "collapsed"
    else:
        side_state = "full"
    columns = [screen_of(win, pane)["cols"] for pane in win.panes()]
    rows = sum(
        c.get("kind") == "list-row" and c.get("group") == "side-tabs"
        for c in main_controls(win)
    )
    return tools_state, side_state, columns, rows


def resize(win, width, height):
    win.x("windowsize", "--sync", win.wid, str(width), str(height))
    time.sleep(SETTLE)


def expect(win, number, tools, side, tabs, extra=lambda: (True, "")):
    def state_ok():
        got_tools, got_side, _, rows = panels(win)
        return got_tools == tools and got_side == side and rows == tabs and extra()[0]

    passed = wait_for(state_ok, SETTLE)
    got_tools, got_side, columns, rows = panels(win)
    check(
        number,
        passed,
        f"tools {got_tools} (want {tools}), side {got_side} (want {side}), side-tab rows {rows} (want {tabs}), "
        f"pane columns {columns}; {extra()[1]}",
    )


def open_agent(win):
    before = set(win.panes())
    agent = next(
        c
        for c in main_controls(win)
        if c.get("group") == "command-mode" and c.get("label") == "Agent"
    )
    win.click_box(agent["box"])
    time.sleep(0.5)
    # Agent is a mode of the input (Y42 B): an empty input starts nothing, a task with Alt+Enter starts the agent
    # in a split beside this pane.
    win.type("look at the layout 6")
    time.sleep(0.3)
    win.key("alt+Return")
    new = until(lambda: set(win.panes()) - before, "the agent's pane opens", 5)
    time.sleep(SETTLE)
    return next(iter(new))


def m5(win, path):
    steps = [
        ("W1", lambda: (resize(win, 1400, 900), expect(win, "W1", "shown", "full", 1))),
        ("W2", lambda: (resize(win, 1200, 800), expect(win, "W2", "shown", "full", 1))),
        (
            "W3",
            lambda: (resize(win, 1000, 800), expect(win, "W3", "hidden", "full", 1)),
        ),
        (
            "W4",
            lambda: (
                resize(win, 800, 500),
                expect(win, "W4", "hidden", "collapsed", 1),
            ),
        ),
    ]
    run_steps(steps)
    if "W5" in wanted_numbers():
        try:
            resize(win, 1400, 900)
            win.x("windowfocus", "--sync", win.wid)
            win.key("ctrl+shift+d")
            until(lambda: len(win.panes()) == 2, "the split opens", 5)
            time.sleep(SETTLE)
            expect(win, "W5", "hidden", "collapsed", 1)
            win.key("ctrl+shift+w")
            until(lambda: len(win.panes()) == 1, "the split closes", 5)
        except (Fail, StopIteration) as error:
            check("W5", False, f"stopped: {error}")
    agent = None
    if "W6" in wanted_numbers():
        try:
            resize(win, 1000, 800)
            agent = open_agent(win)
            expect(win, "W6", "hidden", "collapsed", len(win.workspace()["groups"]))
        except (Fail, StopIteration) as error:
            check("W6", False, f"stopped: {error}")
    if "W7" in wanted_numbers():
        try:
            if agent is not None:
                win.x("windowfocus", "--sync", win.wid)
                until(lambda: focus(win) == agent, "the agent's pane has the focus", 2)
                win.key("ctrl+shift+w")
                until(lambda: len(win.panes()) == 1, "the agent's pane closes", 5)
            resize(win, 1400, 900)
            tabs = len(win.workspace()["groups"])
            expect(
                win,
                "W7",
                "shown",
                "full",
                tabs,
                lambda: (
                    config_text(path, "tools_panel") in ("on", None),
                    f"config.xml tools_panel {config_text(path, 'tools_panel')!r} (want 'on')",
                ),
            )
        except Fail as error:
            check("W7", False, f"stopped: {error}")


# ---------------------------------------------------------------- M6


def typed_into(win, counter=[0]):
    """The panes a typed command runs in: the focused pane, as a person sees it. The window keeps the focus of a
    click to itself (workspace_get's focus is the server's and is not changed by a click), so the gate types a
    command with a marker of its own and looks for the marker in each pane's text."""
    counter[0] += 1
    mark = f"focusmark{counter[0]}q"
    win.x("windowfocus", "--sync", win.wid)
    win.type(f"echo {mark}")
    win.key("Return")
    found = []
    end = time.monotonic() + FOCUS_SECONDS
    while time.monotonic() < end and not found:
        time.sleep(0.1)
        found = [pane for pane in win.panes() if mark in win.pane_text(pane)]
    return found


def m6(win, path):
    win.x("windowfocus", "--sync", win.wid)
    (a,) = win.panes()
    win.key("ctrl+shift+d")
    until(lambda: len(win.panes()) == 2, "B opens", 5)
    (b,) = set(win.panes()) - {a}
    win.key("ctrl+shift+e")
    until(lambda: len(win.panes()) == 3, "C opens", 5)
    (c,) = set(win.panes()) - {a, b}
    time.sleep(SETTLE)
    names = {a: "A", b: "B", c: "C"}
    # Which pane landmark box belongs to which pane: click each and see where typing goes.
    boxes = {}
    for index in range(3):
        box = landmark(win, "pane", index)
        if shown(box):
            win.click_box([box[0] + box[2] // 2 - 10, box[1] + box[3] // 2, 20, 20])
            got = typed_into(win)
            if len(got) == 1:
                boxes[got[0]] = box

    def put_focus(pane):
        box = boxes.get(pane)
        if box is None:
            raise Fail(f"no box found for pane {names[pane]}")
        win.click_box([box[0] + box[2] // 2 - 10, box[1] + box[3] // 2, 20, 20])

    def move(number, start, direction, targets, what):
        put_focus(start)
        now = typed_into(win)
        if now != [start]:
            check(
                number,
                False,
                f"the test could not start from {names[start]} (typing went to "
                f"{[names.get(p) for p in now]})",
            )
            return
        win.x("windowfocus", "--sync", win.wid)
        win.key(FOCUS_KEYS[direction])
        time.sleep(0.3)
        landed = typed_into(win)
        check(
            number,
            len(landed) == 1 and landed[0] in targets,
            f"from {names[start]}, {FOCUS_KEYS[direction]} left typing in {[names.get(p) for p in landed]} "
            f"(want {what})",
        )

    def click_sync():
        wrong = []
        for pane in (a, b, c):
            put_focus(pane)
            if not wait_for(lambda: focus(win) == pane, FOCUS_SECONDS):
                wrong.append(
                    f"clicked {names[pane]}, server focus {names.get(focus(win), focus(win))}"
                )
        check("F6", not wrong, "; ".join(wrong))

    steps = [
        ("F1", lambda: move("F1", c, "up", {b}, "B")),
        ("F2", lambda: move("F2", b, "down", {c}, "C")),
        ("F3", lambda: move("F3", c, "left", {a}, "A")),
        ("F4", lambda: move("F4", a, "right", {b, c}, "B or C")),
        ("F5", lambda: move("F5", a, "left", {a}, "A, no wrapping")),
        ("F6", click_sync),
    ]
    run_steps(steps)


# ---------------------------------------------------------------- running it


def wanted_numbers():
    chosen = set()
    for group, numbers in GROUPS.items():
        if not ONLY or group in ONLY or any(n in ONLY for n in numbers):
            chosen.update(n for n in numbers if not ONLY or group in ONLY or n in ONLY)
    return chosen


def run_steps(steps):
    for number, step in steps:
        if number not in wanted_numbers():
            continue
        try:
            step()
        except (
            Fail,
            KeyError,
            IndexError,
            TypeError,
            ValueError,
            StopIteration,
        ) as error:
            if number not in results:
                check(number, False, f"stopped: {error}")


def run_window(group, elements, body):
    numbers = [n for n in GROUPS[group] if n in wanted_numbers()]
    if not numbers:
        return
    work = Path(tempfile.mkdtemp(prefix="boltty-layout-focus-"))
    try:
        home_bin = work / "scale-1" / "home" / "bin"
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                keep=KEEP,
                config_file=config_writer(elements),
                extra_env={
                    "PATH": f"{home_bin}:{os.environ.get('PATH', '/usr/bin:/bin')}"
                },
            )
        except Fail as error:
            for number in numbers:
                check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE)
            try:
                body(win, win.config_path)
            except (
                Fail,
                KeyError,
                IndexError,
                TypeError,
                ValueError,
                StopIteration,
            ) as error:
                for number in numbers:
                    if number not in results:
                        check(number, False, f"stopped: {error}")
        finally:
            for number in numbers:
                if number not in results:
                    check(number, False, "not reached")
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES and number not in GROUPS]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join([*GROUPS, *NAMES])}", file=sys.stderr)
        return 2
    run_window("M3", COMMON + ["<command_input>classic</command_input>"], m3)
    run_window(
        "M5",
        COMMON
        + [
            "<tab_style>vertical</tab_style>",
            "<tools_panel>on</tools_panel>",
            "<agent_pane_access>read+run</agent_pane_access>",
            "<agents><agent><name>Pi</name><command>pi</command></agent></agents>",
        ],
        m5,
    )
    run_window("M6", COMMON + ["<command_input>classic</command_input>"], m6)
    expected = sorted(wanted_numbers(), key=lambda n: list(NAMES).index(n))
    passed = all(results.get(n) for n in expected)
    if FAULT:
        print(
            f"fault run: failed checks {[n for n in expected if not results.get(n)]}",
            flush=True,
        )
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
