#!/usr/bin/env python3
"""Gate for Classic panes: a terminal pane whose commands are typed straight into the shell, with the shell's own
prompt and no agent support, switched per pane and live; and the pane's slim chip row under it.

Usage: gate_classic_pane.py [--app PATH] [--fault NAME] [--only C1,C2] [--keep]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) in the pane gates' window
(scripts/window-chrome/pane_gate_kit.py: a private Xvfb, scratch HOME, bash, stand-in programs). Every shell reads
~/bashrc-extra, which sets the prompt PS1 to "gate-classic$ ", so a line starting "gate-classic$" in a pane's text
(the server's copy of its history and screen) is the shell's own prompt. A pane in the Editor input shows no prompt
of the shell's (the input takes its place), so that line is never there.

What the window must provide (the contract):

  landmark pane-chips         one per pane of the active tab, index the pane's reading-order place: the chip row's
                              box, with "pane" (the pane's id, as workspace_get names it) and "classic" (bool). Drawn
                              under every terminal pane, Classic or not; absent for a pane that is not drawn.
  landmark pane-editing-line  one per pane, index as pane-chips, "pane" as there: the editing line's box (the prompt
                              chevron and the text) while the pane has one; written absent while the pane is Classic.
  controls                    in each pane's chip row, a switch "Agent access" and, right of it in the same row, a
                              switch "Classic" (kind switch, checked while the pane is Classic). In a Classic pane the
                              Agent access switch is checked false, enabled false, with tooltip CLASSIC_REASON.
  palette                     "Pane Classic mode" switches the focused pane. In a Classic pane the rows "Start an
                              agent", "Ask for a command" and "Pane agent access" are listed with enabled false and
                              tooltip CLASSIC_REASON; in any other pane they are enabled.
  pane menu                   the right-click menu of a pane (screen context-menu) has a menu-item "Classic mode",
                              checked while that pane is Classic, which switches that pane.

Checks (expected values fixed before the build):

  C1  switch       A fresh window (Editor input): pane-chips classic false; inside its box the switches Agent access
                   (enabled) and Classic (unchecked, enabled), Classic left edge right of Agent access's right edge,
                   their vertical centres within 2 px; pane-editing-line shown.
  C2  live         Classic clicked: within 1 s pane-chips classic true, the switch checked, pane-editing-line absent,
                   no control of group command-mode in the chip row. Before, the pane's text holds no prompt line;
                   after, "echo cl-$((6*7))" typed (no Enter) is in the pane's text within 2 s and not in the
                   command input; after Return a line "cl-42" and, after it, a line starting "gate-classic$".
  C3  same shell   Across Classic on and off the pane's shell keeps its pid and the server its pid.
  C4  no agents    Agent access switched on first (permission_get true); Classic on: within 1 s permission_get false
                   and the Agent access switch checked false, enabled false, tooltip CLASSIC_REASON; a click on it:
                   1 s later permission_get still false.
  C5  unavailable  In the Classic pane the palette rows "Start an agent", "Ask for a command" and "Pane agent access"
                   have enabled false and tooltip CLASSIC_REASON; Ctrl+Shift+K draws no ask-chip and Ctrl+Shift+G no
                   agent-picker screen with controls. In the other pane of a split (not Classic) the three rows are
                   enabled.
  C6  per pane     Two panes side by side, Classic on in the first only: the second keeps classic false, its editing
                   line and enabled switches; text typed there goes to its command input (input text exactly the
                   typed text within 2 s) and not into its shell (not in its pane text 1 s later).
  C7  off again    Classic on, then off: within 1 s the editing line shows, the Shell | Agent | Ask segments are back
                   in the chip row, Agent access stays off (permission_get false, switch unchecked, enabled, no
                   tooltip); typed text goes to the command input, not the shell; "echo back-$((3*3))" and Return
                   through it: a line "back-9" and no line starting "gate-classic$" after it.
  C8  menus        The palette's "Pane Classic mode" turns the focused pane Classic (pane-chips classic true); the
                   pane menu's "Classic mode" is then checked, and picking it turns the pane back (classic false).
                   In a split, the menu of the second pane switches only the second pane.
  C9  setting      command_input "classic" in the settings file: the first pane and a new tab's pane start Classic
                   (switch checked, no editing line, Agent access off and disabled); turning Classic off in one pane
                   leaves the file's command_input "classic". With the default settings, switching a pane Classic on
                   and off writes no command_input key.
  C10 restart      Two tabs, Classic on in the first tab's pane only: after the window process restarts on the same
                   server, and again after the window and the server stop and start with restore_layout on, the first
                   tab's pane is Classic (no editing line, typed keys in its pane text) and the second tab's is not.
  C11 chips        Finding 12 of the 2.4 refinement list, in a Classic pane and in an Editor pane in ~/alpha (branch
                   side-gate): the folder and branch chips are 28 px high (the rulebook's chip height); at rest their
                   top edge (inside 8 px of each end) and the pixel 3 px in from the left at mid-height are within 4
                   per channel of the background in the gap between the two chips (no border, no fill); the switches'
                   boxes meet no fact-chip surface box; the Agent mode chip (kind chip, group agent-chip) at rest has
                   neither border nor fill either, and under the pointer its inside differs from the background by more
                   than 6 in some channel while its top edge matches its inside within 4 (a plate, no border).
  C12 narrow       Three panes side by side in a 1200 px window, each in a folder with a 60-character name in ~/alpha:
                   in each pane both switches lie inside the pane's box and overlap neither each other nor any other
                   control of the chip row. Then two Editor panes side by side in a 1400 px window, each in that
                   long folder: the switches keep their words and the facts give way first, so the text read
                   (tesseract) in each pane's pane-chips box holds "access" and "classic".

Planted faults (BOLTTY_CONTROL_FAULT; the run ends with "fault run: failed checks [...]", the check named must be
among them):

  classic-switch-missing C1, classic-line-stays C2, classic-restarts-shell C3, classic-keeps-access C4,
  classic-access-enabled C4, classic-palette-enabled C5, classic-window-wide C6, classic-off-access-on C7,
  classic-palette-row-missing C8, classic-menu-first-pane C8, classic-setting-ignored C9, classic-writes-setting C9,
  classic-not-restored C10, chips-bordered C11, switch-in-chip C11, pane-switches-overflow C12,
  chip-words-go-first C12.

Prints one PASS or FAIL line per check, then "gate-classic-pane: PASS" (exit 0) or "gate-classic-pane: FAIL ..."
(exit 1). Takes the window-gate lock unless the caller holds it.
"""

from __future__ import annotations

import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image, ImageOps

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS / "window-chrome"))
from pane_gate_kit import Expect, Fail, PaneWindow, Suite, need, shown, take_lock, wait

GATE = "gate-classic-pane"
PS1 = "PS1='gate-classic\\$ '\n"
PROMPT = "gate-classic$"
CLASSIC_REASON = "Not in a Classic pane: turn Classic off first."
AGENT_ROWS = ("Start an agent", "Ask for a command", "Pane agent access")
PALETTE_ACTION = "Pane Classic mode"
MENU_ITEM = "Classic mode"
CHIP_HEIGHT = 28
LONG_FOLDER = "classic-narrow-" + "n" * 45
WIDE_WINDOW = 1400
SWITCH_WORDS = ("access", "classic")
FILES = {"bashrc-extra": PS1}


# ---------------------------------------------------------------- reading the window


def by_pane(win: PaneWindow, name: str, pane: str) -> dict[str, Any] | None:
    """The drawn landmark `name` whose field pane is `pane`, or None."""
    for line in win.landmark_lines(name).values():
        if line.get("pane") == pane and shown(line):
            return line
    return None


def inside(box: list[int], control: dict) -> bool:
    x, y, w, h = control.get("box") or [0, 0, 0, 0]
    cx, cy = x + w / 2, y + h / 2
    return box[0] <= cx <= box[0] + box[2] and box[1] <= cy <= box[1] + box[3]


def row_controls(win: PaneWindow, pane: str) -> list[dict]:
    """The controls drawn inside the pane's chip row."""
    chips = by_pane(win, "pane-chips", pane)
    if not chips:
        return []
    return [c for c in win.buttons() if inside(chips["box"], c)]


def switch(win: PaneWindow, pane: str, label: str) -> dict | None:
    return next((c for c in row_controls(win, pane) if c.get("kind") == "switch" and c.get("label") == label), None)


def classic(win: PaneWindow, pane: str) -> bool | None:
    chips = by_pane(win, "pane-chips", pane)
    return None if chips is None else chips.get("classic")


def access(win: PaneWindow, pane: str) -> bool:
    return bool(win.owner.call(3, "permission_get", tab_id=pane).get("allow_agent"))


def lines(win: PaneWindow, pane: str) -> list[str]:
    return [line.rstrip() for line in win.pane_text(pane).split("\n")]


def prompt_after(win: PaneWindow, pane: str, marker: str) -> bool | None:
    """Whether a prompt line follows the last line equal to `marker`; None while there is no such line."""
    text = lines(win, pane)
    found = [i for i, line in enumerate(text) if line.strip() == marker]
    if not found:
        return None
    return any(line.startswith(PROMPT) for line in text[found[-1] + 1:])


def server_pid(win: PaneWindow) -> Any:
    return win.owner.call(3, "hello").get("server_pid")


def shell_pid(win: PaneWindow, pane: str, name: str) -> str:
    """The pane's shell's pid, written to a file by the shell itself."""
    path = win.home / f"pid-{name}"
    win.input_to(pane, f"echo $$ > ~/pid-{name}\r")
    need(wait(lambda: path.exists() and path.read_text().strip(), 5), f"the shell in {pane} writes its pid")
    return path.read_text().strip()


def set_classic(win: PaneWindow, pane: str, on: bool) -> None:
    """Clicks the pane's Classic switch when it is not already `on`, and waits for the row to say so."""
    if classic(win, pane) is on:
        return
    control = need(switch(win, pane, "Classic"), f"no Classic switch in {pane}'s chip row")
    win.click_control(control)
    need(wait(lambda: classic(win, pane) is on, 1), f"pane-chips classic is not {on} within 1 s of the click")
    time.sleep(0.3)


def palette_rows(win: PaneWindow) -> dict[str, dict]:
    """The palette rows of AGENT_ROWS, each looked up with its own words; the palette is closed again after each."""
    rows = {}
    for label in AGENT_ROWS:
        win.palette(label)
        row = next(iter(win.buttons(label=label, screen="palette")), None)
        if row:
            rows[label] = row
        win.key("Escape")
        time.sleep(0.3)
    return rows


def split(win: PaneWindow) -> list[str]:
    count = len(win.panes())
    win.key("ctrl+shift+d")
    need(wait(lambda: len(win.panes()) > count, 10), "the split opens")
    time.sleep(1.5)
    return win.panes()


def focus_pane(win: PaneWindow, pane: str) -> None:
    box = need(by_pane(win, "pane-chips", pane), f"no chip row for {pane}")["box"]
    for index, line in win.landmark_lines("pane").items():
        if shown(line) and line["box"][0] <= box[0] + box[2] / 2 <= line["box"][0] + line["box"][2]:
            win.click_terminal(index)
            return
    raise Fail(f"no pane landmark over {pane}'s chip row")


# ---------------------------------------------------------------- checks


def c1(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        expect.equal("pane-chips classic", classic(win, pane), False)
        agent, mode = switch(win, pane, "Agent access"), switch(win, pane, "Classic")
        if expect.that(agent and mode, f"switches in the chip row: {[c.get('label') for c in row_controls(win, pane)]}"):
            expect.equal("Classic switch", (mode.get("checked"), mode.get("enabled")), (False, True))
            expect.equal("Agent access enabled", agent.get("enabled"), True)
            expect.that(mode["box"][0] >= agent["box"][0] + agent["box"][2], "Classic is not right of Agent access")
            middle = [c["box"][1] + c["box"][3] / 2 for c in (agent, mode)]
            expect.that(abs(middle[0] - middle[1]) <= 2, f"the switches' centres {middle} are not on one row")
        expect.that(by_pane(win, "pane-editing-line", pane), "no pane-editing-line for an Editor pane")


def c2(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        win.input_to(pane, "true\r")
        time.sleep(1.0)
        expect.that(not any(line.startswith(PROMPT) for line in lines(win, pane)),
                    "an Editor pane's text holds the shell's prompt")
        set_classic(win, pane, True)
        mode = switch(win, pane, "Classic") or {}
        expect.equal("Classic switch checked", mode.get("checked"), True)
        expect.that(not by_pane(win, "pane-editing-line", pane), "the editing line is still drawn")
        segments = [c.get("label") for c in row_controls(win, pane) if c.get("group") == "command-mode"]
        expect.equal("command-mode segments in the chip row", segments, [])
        win.click_terminal(0)
        typed = "echo cl-$((6*7))"
        win.type(typed)
        expect.that(wait(lambda: typed in win.pane_text(pane), 2), "typed keys did not reach the shell within 2 s")
        expect.that(typed not in win.input_text(), "typed keys went into the command input")
        win.key("Return")
        expect.that(wait(lambda: prompt_after(win, pane, "cl-42"), 3),
                    f"no 'cl-42' followed by the prompt: {lines(win, pane)[-6:]}")


def c3(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        before = (shell_pid(win, pane, "a"), server_pid(win))
        set_classic(win, pane, True)
        time.sleep(1.0)
        middle = (shell_pid(win, pane, "b"), server_pid(win))
        set_classic(win, pane, False)
        time.sleep(1.0)
        after = (shell_pid(win, pane, "c"), server_pid(win))
        expect.equal("shell and server pids, Classic on", middle, before)
        expect.equal("shell and server pids, Classic off", after, before)


def c4(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        agent = need(switch(win, pane, "Agent access"), "no Agent access switch")
        if not access(win, pane):
            win.click_control(agent)
        need(wait(lambda: access(win, pane), 2), "Agent access could not be turned on before the check")
        set_classic(win, pane, True)
        expect.that(wait(lambda: not access(win, pane), 1), "permission_get still true 1 s after Classic on")
        agent = switch(win, pane, "Agent access") or {}
        expect.equal(
            "Agent access switch",
            (agent.get("checked"), agent.get("enabled"), agent.get("tooltip")),
            (False, False, CLASSIC_REASON),
        )
        if agent:
            win.click_control(agent)
            time.sleep(1.0)
            expect.equal("permission_get after a click on the disabled switch", access(win, pane), False)


def c5(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        first, second = split(win)[:2]
        focus_pane(win, first)
        set_classic(win, first, True)
        focus_pane(win, first)
        rows = palette_rows(win)
        for label in AGENT_ROWS:
            row = rows.get(label) or {}
            expect.equal(f"Classic pane: {label}", (row.get("enabled"), row.get("tooltip")), (False, CLASSIC_REASON))
        focus_pane(win, first)
        win.key("ctrl+shift+k")
        time.sleep(1.0)
        expect.that(not win.line_of("ask-chip"), "Ctrl+Shift+K drew the ask chip in a Classic pane")
        expect.that(not (win.screen("ask-input") or {}).get("controls"), "Ctrl+Shift+K drew Ask's input")
        win.key("ctrl+shift+g")
        time.sleep(1.0)
        expect.that(not (win.screen("agent-picker") or {}).get("controls"), "Ctrl+Shift+G opened the agent picker")
        win.key("Escape")
        focus_pane(win, second)
        rows = palette_rows(win)
        for label in AGENT_ROWS:
            row = rows.get(label) or {}
            expect.equal(f"other pane: {label} enabled", row.get("enabled"), True)


def c6(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        first, second = split(win)[:2]
        focus_pane(win, first)
        set_classic(win, first, True)
        expect.equal("second pane classic", classic(win, second), False)
        expect.that(by_pane(win, "pane-editing-line", second), "the second pane lost its editing line")
        for label in ("Agent access", "Classic"):
            control = switch(win, second, label) or {}
            expect.equal(f"second pane's {label} enabled", control.get("enabled"), True)
        focus_pane(win, second)
        typed = "echo only-input"
        win.type(typed)
        expect.that(wait(lambda: win.input_text() == typed, 2), f"the second pane's input holds {win.input_text()!r}")
        time.sleep(1.0)
        expect.that(typed not in win.pane_text(second), "typed keys reached the second pane's shell")


def c7(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        set_classic(win, pane, True)
        set_classic(win, pane, False)
        expect.that(wait(lambda: by_pane(win, "pane-editing-line", pane), 1), "the editing line did not come back")
        segments = [c.get("label") for c in row_controls(win, pane) if c.get("group") == "command-mode"]
        expect.equal("command-mode segments", segments, ["Shell", "Agent", "Ask"])
        expect.equal("permission_get", access(win, pane), False)
        agent = switch(win, pane, "Agent access") or {}
        expect.equal(
            "Agent access switch", (agent.get("checked"), agent.get("enabled"), agent.get("tooltip")), (False, True, None)
        )
        win.click_terminal(0)
        need(wait(win.at_prompt, 5), "the command input takes the keys again")
        typed = "echo back-$((3*3))"
        win.type(typed)
        expect.that(wait(lambda: win.input_text() == typed, 2), f"the input holds {win.input_text()!r}")
        expect.that(typed not in win.pane_text(pane), "typed keys reached the shell before Enter")
        win.key("Return")
        expect.that(wait(lambda: prompt_after(win, pane, "back-9") is not None, 3), "no line 'back-9'")
        time.sleep(1.0)
        expect.equal("a prompt line after 'back-9'", prompt_after(win, pane, "back-9"), False)


def c8(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        win.click_terminal(0)
        win.palette_run(PALETTE_ACTION)
        expect.that(wait(lambda: classic(win, pane) is True, 1), "the palette action did not turn the pane Classic")
        x, y, w, h = win.pane_box(0)
        win.right_click(x + w // 2, y + h // 3)
        item = next((c for c in (win.screen("context-menu") or {}).get("controls", [])
                     if c.get("label") == MENU_ITEM), None)
        if expect.that(item, "no Classic mode item in the pane menu"):
            expect.equal("menu item checked", item.get("checked"), True)
            win.click_control(item)
            expect.that(wait(lambda: classic(win, pane) is False, 1), "the menu item did not turn Classic off")
        win.key("Escape")
        first, second = split(win)[:2]
        line = need(by_pane(win, "pane-chips", second), "no chip row for the second pane")
        boxes = [ln["box"] for ln in win.landmark_lines("pane").values() if shown(ln)]
        box = next(b for b in boxes if b[0] <= line["box"][0] + 1 <= b[0] + b[2])
        win.right_click(box[0] + box[2] // 2, box[1] + box[3] // 3)
        item = next((c for c in (win.screen("context-menu") or {}).get("controls", [])
                     if c.get("label") == MENU_ITEM), None)
        if expect.that(item, "no Classic mode item in the second pane's menu"):
            win.click_control(item)
            expect.that(wait(lambda: classic(win, second) is True, 1), "the second pane did not turn Classic")
            expect.equal("first pane classic", classic(win, first), False)


def c9(suite: Suite, expect: Expect) -> None:
    with suite.window({"command_input": "classic"}, prompt=False, files=FILES) as win:
        first = win.pane_of(0)
        need(wait(lambda: classic(win, first) is not None, 5), "no chip row under the first pane")
        count = len(win.workspace()["groups"])
        win.key("ctrl+shift+t")
        need(wait(lambda: len(win.workspace()["groups"]) > count, 10), "a new tab opens")
        second = win.pane_of(count)
        time.sleep(2.0)
        for name, pane in (("first", first), ("new tab's", second)):
            if pane == second:
                win.show_tab(count)
            else:
                win.show_tab(0)
            expect.equal(f"{name} pane classic", classic(win, pane), True)
            expect.that(not by_pane(win, "pane-editing-line", pane), f"the {name} pane has an editing line")
            agent = switch(win, pane, "Agent access") or {}
            expect.equal(f"{name} pane's Agent access", (agent.get("checked"), agent.get("enabled")), (False, False))
            expect.equal(f"{name} pane's permission_get", access(win, pane), False)
        win.show_tab(0)
        set_classic(win, first, False)
        expect.equal("command_input in the file", win.config_values().get("command_input"), "classic")
    with suite.window(files=FILES) as win:
        pane = win.pane_of(0)
        set_classic(win, pane, True)
        set_classic(win, pane, False)
        time.sleep(1.0)
        expect.that("command_input" not in win.config_values(), "switching a pane wrote command_input")


def classic_state(win: PaneWindow, tab: int) -> tuple[Any, bool, bool]:
    """(classic, editing line drawn, typed keys reach the shell) of tab `tab`'s pane, shown first."""
    win.show_tab(tab)
    pane = win.pane_of(tab)
    need(wait(lambda: classic(win, pane) is not None, 10), f"no chip row for tab {tab}'s pane")
    mark = f"echo typed-{tab}-{int(time.monotonic() * 1000) % 100000}"
    win.click_terminal(0)
    # The trailing space ends the mark's last word: the server masks the word under the cursor of a live screen, so
    # a mark that ends at the cursor can read back as "*".
    win.type(mark + " ")
    reached = bool(wait(lambda: mark in win.pane_text(pane), 2))
    win.key("ctrl+u")
    win.key("Escape")
    time.sleep(0.3)
    return classic(win, pane), bool(by_pane(win, "pane-editing-line", pane)), reached


def c10(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "restore_layout": True}, files=FILES) as win:
        win.open_tab(rc=PS1)
        win.show_tab(0)
        set_classic(win, win.pane_of(0), True)
        time.sleep(1.5)
        want = {0: (True, False, True), 1: (False, True, False)}
        win.restart_window()
        for tab, value in want.items():
            expect.equal(f"after a window restart, tab {tab}", classic_state(win, tab), value)
        server = int(server_pid(win))
        win.process.terminate()
        win.process.wait(10)
        os.kill(server, 15)
        need(wait(lambda: not Path(f"/proc/{server}").exists(), 15), "the server ends")
        win.restart_window()
        need(wait(lambda: len(win.workspace()["groups"]) == 2, 20), "the two tabs are restored")
        for tab, value in want.items():
            expect.equal(f"after a server restart, tab {tab}", classic_state(win, tab), value)


def pixel_gap(image: np.ndarray, chips: list[dict]) -> np.ndarray:
    """The background between the folder and the branch chip, at their mid-height."""
    folder, branch = (c["box"] for c in chips)
    x = (folder[0] + folder[2] + branch[0]) // 2
    return image[folder[1] + folder[3] // 2, x]


def no_border_no_fill(image: np.ndarray, box: list[int], background: np.ndarray) -> list[str]:
    x, y, w, h = box
    wrong = []
    edge = image[y, x + 8: x + w - 8]
    if edge.size and int(np.abs(edge - background).max()) > 4:
        wrong.append(f"a top edge at {box} (max {int(np.abs(edge - background).max())} from the background)")
    if int(np.abs(image[y + h // 2, x + 3] - background).max()) > 4:
        wrong.append(f"a fill at {box}")
    return wrong


def overlaps(a: list[int], b: list[int]) -> bool:
    return a[0] < b[0] + b[2] and b[0] < a[0] + a[2] and a[1] < b[1] + b[3] and b[1] < a[1] + a[3]


def fact_surfaces(win: PaneWindow) -> list[list[int]]:
    latest: dict[int, dict] = {}
    for line in win.records():
        if line.get("record") == "surface" and line.get("name") == "fact-chip":
            latest[line.get("index", 0)] = line
    return [line["box"] for line in latest.values() if (line.get("box") or [0, 0, 0, 0])[2] > 0]


def c11(suite: Suite, expect: Expect) -> None:
    with suite.window(files=FILES, start="HIH") as win:
        win.input_to(win.pane_of(0), "cd ~/alpha\r")
        pane = win.pane_of(0)
        need(wait(lambda: len([c for c in win.lines_of("input-chip") if c.get("kind") in ("folder", "branch")]) == 2,
                  10), "folder and branch chips in ~/alpha")
        for state in ("editor", "classic"):
            if state == "classic":
                set_classic(win, pane, True)
            win.away()
            time.sleep(1.0)
            chips = [c for c in win.lines_of("input-chip") if c.get("kind") in ("folder", "branch")]
            if not expect.that(len(chips) == 2, f"{state}: folder and branch chips {len(chips)}"):
                continue
            for chip in chips:
                expect.equal(f"{state}: {chip.get('kind')} chip height", chip["box"][3], CHIP_HEIGHT)
            image = win.shot(f"chips-{state}")
            background = pixel_gap(image, chips)
            for chip in chips:
                for problem in no_border_no_fill(image, chip["box"], background):
                    expect.that(False, f"{state}: {chip.get('kind')} chip: {problem}")
            for label in ("Agent access", "Classic"):
                control = switch(win, pane, label)
                if expect.that(control, f"{state}: no {label} switch"):
                    met = [box for box in fact_surfaces(win) if overlaps(box, control["box"])]
                    expect.that(not met, f"{state}: the {label} switch lies in a chip {met}")
        set_classic(win, pane, False)
        segment = next(iter(win.buttons(group="command-mode", label="Agent")), None)
        need(segment, "no Agent segment")
        win.click_control(segment)
        chip = wait(lambda: next(iter(win.buttons(group="agent-chip")), None), 3)
        if not expect.that(chip, "no agent chip in Agent mode"):
            return
        win.away()
        time.sleep(0.8)
        image = win.shot("agent-chip-rest")
        chips = [c for c in win.lines_of("input-chip") if c.get("kind") in ("folder", "branch")]
        background = pixel_gap(image, chips) if len(chips) == 2 else image[chip["box"][1] - 2, chip["box"][0]]
        for problem in no_border_no_fill(image, chip["box"], background):
            expect.that(False, f"agent chip at rest: {problem}")
        x, y, w, h = chip["box"]
        win.move(x + w // 2, y + h // 2)
        time.sleep(0.8)
        image = win.shot("agent-chip-hover")
        plate = image[y + h // 2, x + 3]
        expect.that(int(np.abs(plate - background).max()) > 6, "agent chip under the pointer: no plate")
        edge = image[y, x + 8: x + w - 8]
        expect.that(edge.size and int(np.abs(edge - plate).max()) <= 4, "agent chip under the pointer: a border")


def c12(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "horizontal"}, files=FILES) as win:
        folder = win.home / "alpha" / LONG_FOLDER
        folder.mkdir(parents=True)
        # New panes start where ~/start-dir says (pane_gate_kit's .bashrc).
        (win.home / "start-dir").write_text(str(folder), encoding="utf-8")
        win.input_to(win.pane_of(0), f"cd ~/alpha/{LONG_FOLDER}\r")
        time.sleep(1.0)
        split(win)
        win.key("ctrl+shift+d")
        need(wait(lambda: len(win.panes()) >= 3, 10), "a third pane")
        time.sleep(2.0)
        boxes = [line["box"] for line in win.lines_of("pane")]
        panes = win.panes()
        set_classic(win, panes[1], True)
        win.away()
        time.sleep(1.0)
        for pane in panes:
            controls = row_controls(win, pane)
            pair = [switch(win, pane, label) for label in ("Agent access", "Classic")]
            if not expect.that(all(pair), f"{pane}: switches {[c.get('label') for c in controls]}"):
                continue
            home = next((b for b in boxes if b[0] <= pair[0]["box"][0] < b[0] + b[2]), None)
            for control in pair:
                x, _, w, _ = control["box"]
                expect.that(home and home[0] <= x and x + w <= home[0] + home[2],
                            f"{pane}: {control['label']} at {control['box']} leaves its pane {home}")
                for other in controls:
                    if other is not control and overlaps(other["box"], control["box"]):
                        expect.that(False, f"{pane}: {control['label']} overlaps {other.get('label')!r}")
    switch_words(suite, expect)


def read_text(win: PaneWindow, image: np.ndarray, box: list[int], name: str) -> str:
    """The words tesseract reads in `box` of the screenshot: grey, stretched to full contrast, dark text on light,
    four times the size."""
    x, y, w, h = box
    crop = Image.fromarray(image[y : y + h, x : x + w].astype("uint8")).convert("L")
    crop = ImageOps.autocontrast(crop, cutoff=1)
    if np.asarray(crop).mean() < 128:
        crop = ImageOps.invert(crop)
    crop = crop.resize((crop.width * 4, crop.height * 4), Image.LANCZOS)
    path = win.work / f"{name}.png"
    crop.save(path)
    reply = subprocess.run(["tesseract", str(path), "-", "--psm", "7"], capture_output=True, text=True, timeout=60,
                           check=False)
    return reply.stdout.strip().lower()


def switch_words(suite: Suite, expect: Expect) -> None:
    """Two Editor panes side by side in a 1400 px window, in the long folder: each chip row reads both words."""
    with suite.window(files=FILES) as win:
        folder = win.home / "alpha" / LONG_FOLDER
        folder.mkdir(parents=True)
        (win.home / "start-dir").write_text(str(folder), encoding="utf-8")
        win.input_to(win.pane_of(0), f"cd ~/alpha/{LONG_FOLDER}\r")
        time.sleep(1.0)
        win.pw = WIDE_WINDOW
        win.x("windowsize", "--sync", win.wid, str(win.pw), str(win.ph))
        time.sleep(1.0)
        split(win)
        win.away()
        time.sleep(1.5)
        panes = win.panes()
        expect.that(len(panes) == 2, f"two panes in the {WIDE_WINDOW} px window: {panes}")
        image = win.shot("switch-words")
        for pane in panes:
            chips = by_pane(win, "pane-chips", pane)
            if not expect.that(chips is not None and chips["box"][2] > 0, f"{pane}: no pane-chips box"):
                continue
            text = read_text(win, image, chips["box"], f"switch-words-{pane}")
            missing = [word for word in SWITCH_WORDS if word not in text]
            expect.that(not missing, f"{pane} in a {WIDE_WINDOW} px window: the chip row reads {text!r}, "
                                     f"without {missing}")


CHECKS = [
    ("C1", "switch", c1), ("C2", "live", c2), ("C3", "same shell", c3), ("C4", "no agents", c4),
    ("C5", "unavailable", c5), ("C6", "per pane", c6), ("C7", "off again", c7), ("C8", "menus", c8),
    ("C9", "setting", c9), ("C10", "restart", c10), ("C11", "chips", c11), ("C12", "narrow", c12),
]


def main() -> int:
    args = sys.argv[1:]

    def arg(name: str, default: str | None = None) -> str | None:
        return args[args.index(name) + 1] if name in args else default

    take_lock(Path(__file__).resolve(), args)
    app = Path(arg("--app") or os.environ.get("BOLTTY_BIN") or REPO / "target/release/boltty").resolve()
    fault, keep = arg("--fault"), "--keep" in args
    only = {name for name in (arg("--only") or "").split(",") if name}
    unknown = only - {number for number, _, _ in CHECKS}
    if unknown:
        print(f"unknown checks: {sorted(unknown)}")
        return 2
    suite = Suite(app, fault, keep, "boltty-classic")
    for number, name, check in CHECKS:
        if not only or number in only:
            suite.run(number, name, check)
    if fault:
        failed = [number for number, passed in suite.results.items() if not passed]
        print(f"fault run: failed checks {failed}", flush=True)
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
