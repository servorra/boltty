#!/usr/bin/env python3
"""Gates EM1 to EM6: the code editor's right-click menu (Marc, Y325 A), in a real window, with the fake language
server (fake_lsp_server.py) as Rust's server where a check needs one.

Usage: gate_editor_menu.py [--app PATH] [--fault NAME] [--only EM1|...|EM6] [--keep]

Uses gate_lsp_pane.py's window (Story: a private Xvfb, the corpus's proj/ in ~/HIH/proj, main.rs opened from the
Files tree). Record contract (settled with the menu's builder): a record screen "editor-menu", a popover, whose
controls are kind "menu-item", top to bottom, each with keys (its chord or null), enabled, reason (the text a greyed
item shows, null on enabled ones) and section (0 to 3: the groups the separators divide). The editor's own
landmark editor-text gives cursors ([line, column], 0-based, the primary last) and selections
([line, column, line, column]).

Expected results, fixed before the run (main.rs is editor_fixture.py's; its line 2 is "    bta;", line 3
"    let one = proj::alpha_one();", "alpha_one" at 0-based columns 20 to 29 of line 3):
  EM1 items       Rust's server a program that does not exist; right-click on line 3: editor-menu's labels exactly
                  LABELS, sections exactly SECTIONS, keys exactly KEYS; Go to definition, Rename symbol and Code
                  actions… disabled, each with a non-empty reason; the other six enabled with no reason.
  EM2 server      the fake on scenario no-actions (definition and rename, no code actions): Go to definition and
     offers       Rename symbol enabled, Code actions… disabled with a non-empty reason; on scenario basic all three
                  enabled.
  EM3 outside     alpha_one selected (Shift+Right x9 from [2, 20]); right-click on line 2's column 5: before the
     selection    menu is drawn the primary cursor is [1, 5] and no selection has a length; Esc: no editor-menu within
                  1 s; "Q" typed: line 2 is exactly "    bQta;".
  EM4 inside      alpha_one selected; right-click on line 3's column 24: selections still exactly [[2, 20, 2, 29]] and
     selection    the primary cursor [2, 29], with the menu drawn.
  EM5 items do    each item clicked gives what its key gives on the same text: Toggle line comment on line 3 gives
     their keys   the line Ctrl+/ gave (and Ctrl+Z gave back); Select all occurrences with "one" selected gives as
                  many cursors as Ctrl+Shift+L (at least 2); Copy with "bta" selected then Paste at the end of the file
                  makes the last line exactly "bta"; Cut with "bta" selected makes line 2 exactly "    ;"; Select all
                  gives the selections Ctrl+A gave.
  EM6 server      the fake on basic, cursor in alpha_one on line 3: Go to definition makes lib.rs the active tab
     items        within 3 s; Rename symbol draws the rename field (a field in group editor-rename) within 2 s; Code
                  actions… draws the code actions menu (editor-code-actions) within 2 s.

Planted faults (BOLTTY_CONTROL_FAULT), each failing only its checks:
  editor-menu-lsp-enabled     EM1, EM2     editor-menu-keeps-cursor   EM3
  editor-menu-item-misfires   EM5          editor-menu-esc-keeps-open EM3

Prints "PASS EMn name" or "FAIL EMn name: why" per check, then PASS or FAIL.
"""

from __future__ import annotations

import os
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_lsp_pane as lsp
from gate_work import work_folder

LABELS = ["Go to definition", "Rename symbol", "Code actions…", "Select all occurrences", "Toggle line comment",
          "Cut", "Copy", "Paste", "Select all"]
SECTIONS = [0, 0, 0, 1, 1, 2, 2, 2, 3]
KEYS = ["F12", "F2", "Ctrl+.", "Ctrl+Shift+L", "Ctrl+/", "Ctrl+X", "Ctrl+C", "Ctrl+V", "Ctrl+A"]
SERVER_ITEMS = LABELS[:3]
MISSING = {"rust": {"command": ["no-such-lsp-xyz"], "root_markers": ["Cargo.toml"]}}
NAMES = {"EM1": "items", "EM2": "server-offers", "EM3": "outside-selection", "EM4": "inside-selection",
         "EM5": "items-do-their-keys", "EM6": "server-items"}
FAULTS = {
    "editor-menu-lsp-enabled": ("EM1", "EM2"),
    "editor-menu-keeps-cursor": ("EM3",),
    "editor-menu-item-misfires": ("EM5",),
    "editor-menu-esc-keeps-open": ("EM3",),
}
results: dict[str, bool] = {}


def menu(s: lsp.Story) -> list[dict]:
    """The menu's items as recorded now, or [] while it is not drawn."""
    screen = s.update().screens.get("editor-menu") or {}
    return [c for c in screen.get("controls", []) if c.get("kind") == "menu-item"] if screen.get("popover") else []


def cell(s: lsp.Story, line: int, column: int) -> tuple[int, int]:
    """The middle of a 0-based line and column of editor-text, in window device px."""
    area = s.text()
    x0, y0 = area["box"][0], area["box"][1]
    row = line - area.get("first", 0)
    return (int(area["left"] + (column + 0.5) * area["advance"]),
            int(y0 + area["row_tops"][row] + area["line_height"] / 2)) if row >= 0 else (x0, y0)


def right_click(s: lsp.Story, line: int, column: int) -> list[dict]:
    x, y = cell(s, line, column)
    s.win.move(x, y)
    time.sleep(0.2)
    s.win.x("click", "3")
    items = lsp.wait(lambda: menu(s), 3)
    if not items:
        raise lsp.Fail(f"right-click at [{line}, {column}]: no editor-menu within 3 s")
    return items


def choose(s: lsp.Story, label: str) -> None:
    item = next((c for c in menu(s) if c["label"] == label), None)
    if item is None:
        raise lsp.Fail(f"no item {label!r} in the menu")
    s.click(item["box"])
    lsp.wait(lambda: not menu(s), 2)
    time.sleep(0.4)


def select(s: lsp.Story, line: int, column: int, length: int) -> None:
    """Selects `length` characters from 1-based line:column."""
    s.go_to(line, column)
    for _ in range(length):
        s.win.x("key", "shift+Right")
    time.sleep(0.3)


def selections(s: lsp.Story) -> list[list[int]]:
    return [list(sel) for sel in s.text().get("selections") or [] if sel[:2] != sel[2:]]


def opened(s: lsp.Story) -> None:
    s.open("main.rs")
    time.sleep(0.8)


def em1(s: lsp.Story, wrong: list[str]) -> None:
    opened(s)
    items = right_click(s, 2, 10)
    if [c["label"] for c in items] != LABELS:
        wrong.append(f"labels {[c['label'] for c in items]}, want {LABELS}")
    if [c.get("section") for c in items] != SECTIONS:
        wrong.append(f"sections {[c.get('section') for c in items]}, want {SECTIONS}")
    if [c.get("keys") for c in items] != KEYS:
        wrong.append(f"keys {[c.get('keys') for c in items]}, want {KEYS}")
    for c in items:
        server = c["label"] in SERVER_ITEMS
        if server and (c.get("enabled") or not c.get("reason")):
            wrong.append(f"{c['label']!r} with no server: enabled {c.get('enabled')}, reason {c.get('reason')!r}")
        if not server and (not c.get("enabled") or c.get("reason")):
            wrong.append(f"{c['label']!r}: enabled {c.get('enabled')}, reason {c.get('reason')!r}")


def server_flags(scenario: str, want: dict[str, bool], wrong: list[str]) -> None:
    s = lsp.Story(scenario=scenario)
    try:
        opened(s)
        # The server's answer to initialize decides what it offers: give it time to start.
        lsp.wait(lambda: s.bar().get("server") == "ready", 8)
        items = {c["label"]: c for c in right_click(s, 2, 22)}
        for label, enabled in want.items():
            got = items.get(label) or {}
            if bool(got.get("enabled")) != enabled or (not enabled and not got.get("reason")):
                wrong.append(f"{scenario}: {label!r} enabled {got.get('enabled')} reason {got.get('reason')!r}, "
                             f"want enabled {enabled}" + ("" if enabled else " with a reason"))
    finally:
        s.close()


def em2(wrong: list[str]) -> None:
    server_flags("no-actions", {"Go to definition": True, "Rename symbol": True, "Code actions…": False}, wrong)
    server_flags("basic", dict.fromkeys(SERVER_ITEMS, True), wrong)


def em3(s: lsp.Story, wrong: list[str]) -> None:
    opened(s)
    select(s, 3, 21, 9)
    if selections(s) != [[2, 20, 2, 29]]:
        raise lsp.Fail(f"setup: alpha_one not selected: {selections(s)}")
    right_click(s, 1, 5)
    if s.cursor() != [1, 5] or selections(s):
        wrong.append(f"after a right-click outside the selection: cursor {s.cursor()}, selections {selections(s)}; "
                     "want [1, 5] and none")
    s.win.key("Escape")
    if lsp.wait(lambda: not menu(s), 1) is None:
        wrong.append("Esc did not close the menu within 1 s")
        s.win.key("Escape")
    s.win.type("Q")
    if lsp.wait(lambda: s.line(2) == "    bQta;", 2) is None:
        wrong.append(f"after Esc, Q typed: line 2 is {s.line(2)!r}, want '    bQta;'")


def em4(s: lsp.Story, wrong: list[str]) -> None:
    opened(s)
    select(s, 3, 21, 9)
    right_click(s, 2, 24)
    if selections(s) != [[2, 20, 2, 29]] or s.cursor() != [2, 29]:
        wrong.append(f"after a right-click inside the selection: selections {selections(s)}, cursor {s.cursor()}; "
                     "want [[2, 20, 2, 29]] and [2, 29]")
    s.win.key("Escape")


def em5(s: lsp.Story, wrong: list[str]) -> None:
    opened(s)
    original = s.line(3)
    # Toggle line comment: what Ctrl+/ gives, then the menu's.
    s.go_to(3, 5)
    s.win.key("ctrl+slash")
    by_key = lsp.wait(lambda: s.line(3) if s.line(3) != original else None, 2)
    s.win.key("ctrl+z")
    lsp.wait(lambda: s.line(3) == original, 2)
    right_click(s, 2, 4)
    choose(s, "Toggle line comment")
    if by_key is None or s.line(3) != by_key:
        wrong.append(f"Toggle line comment: line 3 {s.line(3)!r}, Ctrl+/ gave {by_key!r}")
    s.win.key("ctrl+z")
    lsp.wait(lambda: s.line(3) == original, 2)
    # Select all occurrences of "one".
    select(s, 3, 9, 3)
    s.win.key("ctrl+shift+l")
    time.sleep(0.5)
    count = len(s.text().get("cursors") or [])
    s.win.key("Escape")
    select(s, 3, 9, 3)
    right_click(s, 2, 9)
    choose(s, "Select all occurrences")
    got = len(s.text().get("cursors") or [])
    if count < 2 or got != count:
        wrong.append(f"Select all occurrences: {got} cursors, Ctrl+Shift+L gave {count}")
    s.win.key("Escape")
    # Copy "bta", then Paste at the end of the file.
    select(s, 2, 5, 3)
    right_click(s, 1, 5)
    choose(s, "Copy")
    s.win.key("ctrl+End")
    time.sleep(0.3)
    end = s.cursor() or [9, 0]
    right_click(s, end[0], end[1])
    choose(s, "Paste")
    last = s.text().get("lines") or []
    if not last or last[-1] != "bta":
        wrong.append(f"Copy then Paste at the end: last line {last[-1] if last else None!r}, want 'bta'")
    # Cut "bta" from line 2.
    select(s, 2, 5, 3)
    right_click(s, 1, 5)
    choose(s, "Cut")
    if s.line(2) != "    ;":
        wrong.append(f"Cut: line 2 {s.line(2)!r}, want '    ;'")
    # Select all: what Ctrl+A gives.
    s.win.key("ctrl+a")
    time.sleep(0.3)
    by_key_all = selections(s)
    s.win.key("ctrl+Home")
    right_click(s, 0, 2)
    choose(s, "Select all")
    if not by_key_all or selections(s) != by_key_all:
        wrong.append(f"Select all: selections {selections(s)}, Ctrl+A gave {by_key_all}")


def em6(s: lsp.Story, wrong: list[str]) -> None:
    opened(s)
    lsp.wait(lambda: s.bar().get("server") == "ready", 8)
    s.go_to(3, 23)
    right_click(s, 2, 22)
    choose(s, "Go to definition")
    if lsp.wait(lambda: s.active_tab("lib.rs"), 3) is None:
        wrong.append("Go to definition: lib.rs not the active tab within 3 s")
    s.open("main.rs")
    s.go_to(3, 23)
    right_click(s, 2, 22)
    choose(s, "Rename symbol")
    if lsp.wait(lambda: next((c for c in s.controls() if c.get("kind") == "field"
                              and c.get("group") == "editor-rename"), None), 2) is None:
        wrong.append("Rename symbol: no rename field within 2 s")
    s.win.key("Escape")
    time.sleep(0.3)
    right_click(s, 2, 22)
    choose(s, "Code actions…")
    if lsp.wait(lambda: s.present("editor-code-actions"), 2) is None:
        wrong.append("Code actions…: no code actions menu within 2 s")


def run(number: str, body, window: bool = True, **story) -> None:
    """Runs one check: in a window of its own, or (window False) a body that opens its own windows."""
    wrong: list[str] = []
    s = None
    try:
        if window:
            s = lsp.Story(**story)
            body(s, wrong)
        else:
            body(wrong)
    except (lsp.Fail, lsp.chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    finally:
        if s is not None:
            s.close()
    results[number] = not wrong
    print(f"PASS {number} {NAMES[number]}" if not wrong else f"FAIL {number} {NAMES[number]}: {'; '.join(wrong)}",
          flush=True)


CHECKS = {
    "EM1": lambda: run("EM1", em1, servers=MISSING),
    "EM2": lambda: run("EM2", em2, window=False),
    "EM3": lambda: run("EM3", em3, servers=MISSING),
    "EM4": lambda: run("EM4", em4, servers=MISSING),
    "EM5": lambda: run("EM5", em5, servers=MISSING),
    "EM6": lambda: run("EM6", em6),
}


def main() -> int:
    if lsp.FAULT is not None and lsp.FAULT not in FAULTS:
        print(f"FAIL: unknown fault {lsp.FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not lsp.APP.is_file():
        print(f"FAIL: no boltty at {lsp.APP}")
        return 1
    # gate_lsp_pane made a work folder of its own when imported; this gate's windows go in one of its own.
    if not os.environ.get("BOLTTY_LSP_PANE_WORK"):
        shutil.rmtree(lsp.WORK, ignore_errors=True)
    lsp.WORK = work_folder("BOLTTY_EDITOR_MENU_WORK", "editor-menu")
    lsp.WORK.mkdir(mode=0o700, parents=True, exist_ok=True)
    chosen = lsp.ONLY.split(",") if lsp.ONLY else list(CHECKS)
    try:
        for number in chosen:
            CHECKS[number]()
    finally:
        if not lsp.KEEP:
            shutil.rmtree(lsp.WORK, ignore_errors=True)
    if lsp.FAULT:
        failed = sorted(n for n in chosen if not results.get(n))
        want = sorted(n for n in FAULTS[lsp.FAULT] if n in chosen)
        print(f"fault run: failed checks {failed}, want {want}")
        passed = failed == want
    else:
        passed = all(results.get(n) for n in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    os.umask(0o077)
    sys.exit(main())
