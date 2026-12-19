#!/usr/bin/env python3
"""Gate: a window with many panes costs a typed key what a window with two does, and idles without drawing.

Usage: gate_lag.py [--app PATH] [--only L3] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the side tabs
harness (side_window.py: a private Xvfb, socket and session server), config {tab_style vertical, tools_panel off}.
"41 panes" is 40 tabs, the last one split right with Ctrl+Shift+D. The window runs with BOLTTY_REQUEST_LOG, so it
writes one line per request it sends to its server ("<operation> <pane id>"); frames drawn are the control record's
frame lines.

Expected results, fixed before the run:
  L3 idle-quiet   41 panes, the window's own window group. The window is unfocused (X focus None) and the pointer is
                  off it, so no caret blinks and nothing is hovered. After it settles (3 s without a drawn frame, at
                  most 30 s of waiting), for 10 s: 0 frames drawn, and 0 `workspace_get` and 0 `windows_list`
                  requests in the window's request log.

Prints one "PASS Ln name" or "FAIL Ln name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted fault
(BOLTTY_CONTROL_FAULT): status-global-revision, the server's status answers the global workspace revision whatever
the caller's window group (as 2.5), so the window sees an outside change every status tick; it must fail L3.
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
ONLY = set((arg("--only", "") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
NAMES = {"L3": "idle-quiet"}
FAULTS = {"status-global-revision": {"L3"}}
TABS = 40
QUIET_SECONDS, SETTLE_LIMIT, WATCH_SECONDS = 3.0, 30.0, 10.0
WATCHED_OPS = ("workspace_get", "windows_list")
results: dict[str, bool] = {}


def check(number: str, passed: bool, why: str = "") -> None:
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def leaves(layout: dict) -> list[str]:
    if "Leaf" in layout:
        return [layout["Leaf"]]
    split = layout["Split"]
    return leaves(split["first"]) + leaves(split["second"])


def panes(win: SideWindow) -> int:
    return sum(len(leaves(group["layout"])) for group in win.workspace()["groups"])


def requests(log: Path) -> list[str]:
    return [line.split()[0] for line in log.read_text(encoding="utf-8").splitlines() if line.strip()] if log.exists() else []


def frames_presented(win: SideWindow) -> int:
    """Frames the window has presented: the frame trace's `frame` lines (one per frame drawn to the screen)."""
    trace = win.work / "frames.csv"
    if not trace.exists():
        return 0
    return sum(1 for line in trace.read_text(encoding="utf-8").splitlines() if line.startswith("frame,"))


def window_with_panes(work: Path, log: Path) -> SideWindow:
    win = SideWindow(
        work,
        APP,
        {"tab_style": "vertical", "tools_panel": "off"},
        fault=FAULT,
        extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin", "BOLTTY_REQUEST_LOG": str(log)},
        keep=KEEP,
    )
    until(lambda: win.screen("main-window"), "the window draws", 20)
    for _ in range(TABS - 1):
        win.new_tab()
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+d")
    until(lambda: panes(win) == TABS + 1, f"{TABS + 1} panes", 20)
    return win


def l3(work: Path) -> None:
    log = work / "requests.log"
    win = window_with_panes(work, log)
    try:
        win.unfocus()
        win.away()
        deadline = time.monotonic() + SETTLE_LIMIT
        last, quiet_since = frames_presented(win), time.monotonic()
        while time.monotonic() < deadline and time.monotonic() - quiet_since < QUIET_SECONDS:
            time.sleep(0.2)
            now = frames_presented(win)
            if now != last:
                last, quiet_since = now, time.monotonic()
        frames, asked = frames_presented(win), len(requests(log))
        time.sleep(WATCH_SECONDS)
        drawn = frames_presented(win) - frames
        ops = requests(log)[asked:]
        counts = {op: ops.count(op) for op in WATCHED_OPS}
        problems = []
        if drawn:
            problems.append(f"{drawn} frames drawn in {WATCH_SECONDS:g} s")
        problems += [f"{count} {op} requests" for op, count in counts.items() if count]
        check("L3", not problems, "; ".join(problems) + f" (idle, {TABS + 1} panes)")
    finally:
        win.close()


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if FAULT and FAULT not in FAULTS:
        raise SystemExit(f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
    for number, step in (("L3", l3),):
        if ONLY and number not in ONLY:
            continue
        work = Path(tempfile.mkdtemp(prefix="boltty-lag-"))
        try:
            step(work)
        except Fail as error:
            check(number, False, str(error))
        finally:
            if not KEEP:
                shutil.rmtree(work, ignore_errors=True)
    passed = all(results.values()) and bool(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
