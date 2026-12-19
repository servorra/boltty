#!/usr/bin/env python3
"""Gate: Settings > Keys lists Rename tab with its shortcut.

The Keys page shows the window's shortcuts read only, one row per action of the window's key table. Rename tab
(Ctrl+Shift+R) has a row like every other action with a shortcut, right after "Move tab down".

Usage: gate_keys_page.py [--app PATH] [--fault NAME] [--keep]

Window: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the side tabs
harness (side_window.py, Xvfb, scale 1), config {tools_panel off}. Settings opens from the gear (main-window control
3); the page opens with a click on its section-list item ("list-row" controls of group "settings-pages").

The control record names each row's title in a `settings-row-title` landmark ("text", one per row index) and its
shortcut in a `settings-row-keys` landmark of the same index ("text", the keys as the row draws them).

Expected results, fixed before the run:
  K1 rename-tab-row   within 2 s of the Keys page opening: the titles in index order hold "Move tab down" directly
                      followed by "Rename tab", each exactly once; "Move tab down"'s keys read Ctrl+Shift+PageDown
                      and "Rename tab"'s Ctrl+Shift+R (compared without spaces, case ignored).

Prints "PASS K1 rename-tab-row" or "FAIL K1 rename-tab-row: why", then PASS (exit 0) or FAIL (exit 1). Planted fault
(BOLTTY_CONTROL_FAULT): keys-no-rename-row, the page lists no Rename tab row (as 2.5.0); it must fail K1.
"""

from __future__ import annotations

import os
import shutil
import signal
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty"))) or "").resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
FAULTS = {"keys-no-rename-row": {"K1"}}
PAGE_SECONDS = 2.0
BEFORE, ROW = "Move tab down", "Rename tab"
KEYS = {BEFORE: "ctrl+shift+pagedown", ROW: "ctrl+shift+r"}


def texts(win: SideWindow, name: str) -> dict[int, str]:
    return {index: str(line.get("text") or "") for index, line in sorted(win.landmark_lines(name).items())}


def settings_controls(win: SideWindow) -> list[dict]:
    line = win.screen("settings")
    return line.get("controls", []) if line else []


def open_keys(win: SideWindow) -> None:
    gear = next((c for c in win.screen("main-window")["controls"] if c.get("id") == 3), None)
    if gear is None:
        raise Fail("no gear (main-window control 3)")
    win.click_box(gear["box"])
    win.away()
    until(lambda: settings_controls(win), "Settings opens", 5)
    item = next(
        (
            c
            for c in settings_controls(win)
            if c.get("kind") == "list-row" and c.get("group") == "settings-pages" and c.get("label") == "Keys"
        ),
        None,
    )
    if item is None:
        raise Fail("no Keys item in the section list")
    win.click_box(item["box"])
    win.away()
    until(lambda: (win.screen("settings") or {}).get("page") == "Keys", "the Keys page opens", 5)


def judge(win: SideWindow) -> str | None:
    titles = texts(win, "settings-row-title")
    keys = texts(win, "settings-row-keys")
    order = [titles[index] for index in sorted(titles)]
    problems = []
    for title in (BEFORE, ROW):
        if order.count(title) != 1:
            problems.append(f"{order.count(title)} rows titled {title!r}, want 1")
    if not problems:
        at = order.index(BEFORE)
        if at + 1 >= len(order) or order[at + 1] != ROW:
            problems.append(f"the row after {BEFORE!r} is {order[at + 1] if at + 1 < len(order) else None!r}")
        for title in (BEFORE, ROW):
            index = sorted(titles)[order.index(title)]
            got = keys.get(index)
            if got is None or got.replace(" ", "").lower() != KEYS[title]:
                problems.append(f"{title!r} keys {got!r}, want {KEYS[title]}")
    return "; ".join(problems) or None


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if FAULT and FAULT not in FAULTS:
        raise SystemExit(f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
    work = Path(tempfile.mkdtemp(prefix="boltty-keys-page-"))
    why: str | None = "not run"
    try:
        win = SideWindow(work, APP, {"tools_panel": "off"}, fault=FAULT, keep=KEEP)
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            open_keys(win)
            deadline = time.monotonic() + PAGE_SECONDS
            why = judge(win)
            while why and time.monotonic() < deadline:
                time.sleep(0.1)
                why = judge(win)
        except Fail as error:
            why = str(error)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    print("PASS K1 rename-tab-row" if not why else f"FAIL K1 rename-tab-row: {why}", flush=True)
    print("PASS" if not why else "FAIL")
    return 0 if not why else 1


if __name__ == "__main__":
    sys.exit(main())
