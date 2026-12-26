#!/usr/bin/env python3
"""The pane menu's "Start this again after a restart": what it writes, what it refuses and what it says.

Usage: gate_restart_menu.py [--app WINDOW] [--fault NAME] [--only W1,W1b] [--keep]

Record contract: screen "context-menu" has the control with that label (kind menu-item, `checked` for On, `enabled`), a
greyed one with its reason as `tooltip`. What the server decides about a command (which reason, which exact line) is
gate_restore_agents.py's R8 and R8b; here it is the window that is looked at.

Checks (expected values fixed before the build):
  W1   a program runs: the row follows Classic mode, is off and enabled; a click adds the line, byte for byte, at the end
       of restore_programs and changes nothing else in the settings file, and the notice says "Added to Programs to
       start again: COMMAND"; the row is on then; a click takes the line out again, with "Removed from Programs to start
       again: COMMAND"
  W1b  greyed with its reason, and a click leaves the settings file byte for byte: at the prompt "Nothing is running
       here."; an agent "Agents come back by their Resume command."; a line of 257 bytes "Longer than 256 bytes, so it
       cannot be saved."
  W1c  32 programs on the list: another one is greyed with "The list already holds 32 programs."; one that is on the
       list is on and not greyed, and a click takes it out

Prints "PASS Wn name" or "FAIL Wn name: why" per check, then "gate-restart-menu: PASS" (exit 0) or
"gate-restart-menu: FAIL Wn ..." (exit 1).
"""

from __future__ import annotations

import argparse
import os
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
for _folder in (HERE.parent / "window-chrome", HERE.parent / "side-tabs", HERE.parent, HERE):
    sys.path.insert(0, str(_folder))
import pane_gate_kit as kit
from pane_gate_kit import Expect, PaneWindow, Suite, need, wait

GATE = "gate-restart-menu"
ITEM, BEFORE = "Start this again after a restart", "Classic mode"
LINE = "sh -c 'sleep 3001' \"a  b\""
FAULTS = {"program-toggle-not-written": ["W1", "W1c"], "greyed-program-added": ["W1b", "W1c"]}


def menu(win: PaneWindow) -> list[dict[str, Any]]:
    left, top, width, height = win.pane_box(0)
    win.right_click(left + width // 2, top + height // 4)
    return need(
        wait(lambda: (win.screen("context-menu") or {}).get("controls"), 3), "the pane's menu opens on a right click"
    )


def item(win: PaneWindow) -> dict[str, Any]:
    return need(next((c for c in menu(win) if c.get("label") == ITEM), None), f"the menu has no {ITEM!r}")


def listed(win: PaneWindow) -> list[str] | None:
    return win.config_values().get("restore_programs")


def run(win: PaneWindow, line: str) -> None:
    need(wait(win.at_prompt, 10), "the command input takes the keys")
    win.type(line)
    win.key("Return")
    need(wait(lambda: not win.at_prompt(), 10), f"{line[:40]!r} runs")
    time.sleep(1)


def w1(suite: Suite, expect: Expect) -> None:
    with suite.window({"restore_programs": ["other-program"]}) as win:
        run(win, LINE)
        before = win.config_values()
        labels = [c.get("label") for c in menu(win)]
        win.key("Escape")
        at = labels.index(BEFORE) if BEFORE in labels else -2
        expect.equal(f"the row after {BEFORE}", labels[at + 1 : at + 2], [ITEM])
        row = item(win)
        expect.equal("first: on, enabled", (row.get("checked"), row.get("enabled")), (False, True))
        win.click_control(row)
        expect.that(wait(lambda: listed(win) == ["other-program", LINE], 3), f"added: the list is {listed(win)}")
        expect.equal("the other settings", {**win.config_values(), "restore_programs": ["other-program"]}, before)
        said = f"Added to Programs to start again: {LINE}"
        expect.that(wait(lambda: said in win.notice(), 3), f"the notice says {win.notice()!r}")
        row = item(win)
        expect.equal("then: on, enabled", (row.get("checked"), row.get("enabled")), (True, True))
        win.click_control(row)
        expect.that(wait(lambda: win.config_values() == before, 3), f"removed: the list is {listed(win)}")
        said = f"Removed from Programs to start again: {LINE}"
        expect.that(wait(lambda: said in win.notice(), 3), f"the notice says {win.notice()!r}")


def greyed(win: PaneWindow, expect: Expect, label: str, reason: str) -> None:
    before = Path(win.config_path).read_bytes()
    row = item(win)
    got = (row.get("checked"), row.get("enabled"), row.get("tooltip"))
    expect.equal(f"{label}: on, enabled, reason", got, (False, False, reason))
    win.click_control(row)
    time.sleep(1)
    expect.that(Path(win.config_path).read_bytes() == before, f"{label}: a click wrote the settings file")
    win.key("Escape")
    time.sleep(0.3)


def w1b(suite: Suite, expect: Expect) -> None:
    agents = [{"name": "Gate agent", "command": "gate-agent"}]

    with suite.window({"agents": agents}) as win:
        greyed(win, expect, "at the prompt", "Nothing is running here.")
        (win.home / "bin/gate-agent").write_text("#!/bin/sh\nexec sleep 3001\n", encoding="utf-8")
        (win.home / "bin/gate-agent").chmod(0o755)
        run(win, "gate-agent first")
        greyed(win, expect, "an agent", "Agents come back by their Resume command.")
        win.click_terminal()
        win.key("ctrl+c")
        start = "sh -c 'sleep 3001' "
        run(win, start + "x" * (257 - len(start)))
        greyed(win, expect, "257 bytes", "Longer than 256 bytes, so it cannot be saved.")


def w1c(suite: Suite, expect: Expect) -> None:
    full = [*(f"program-{n}" for n in range(31)), LINE]
    with suite.window({"restore_programs": full}) as win:
        run(win, "sleep 3001")
        greyed(win, expect, "a 33rd", "The list already holds 32 programs.")
        win.click_terminal()
        win.key("ctrl+c")
        run(win, LINE)
        row = item(win)
        expect.equal("a listed one: on, enabled", (row.get("checked"), row.get("enabled")), (True, True))
        win.click_control(row)
        expect.that(wait(lambda: listed(win) == full[:-1], 3), "a click did not take it out")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "W1": ("on-and-off", w1),
    "W1b": ("greyed", w1b),
    "W1c": ("full-list", w1c),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN", "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    kit.take_lock(Path(__file__).resolve(), sys.argv[1:])
    suite = Suite(Path(arguments.app).resolve(), arguments.fault, arguments.keep, "rm")
    for number in wanted:
        suite.run(number, *CHECKS[number])
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
