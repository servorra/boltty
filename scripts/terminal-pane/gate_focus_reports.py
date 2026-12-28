#!/usr/bin/env python3
"""Gate: focus reports (DECSET 1004) reach the programs that ask for them.

A program that turns on mode 1004 (`ESC [ ? 1004 h`) is told when it gains the focus (`ESC [ I`) and when it loses it
(`ESC [ O`); a program that never turned the mode on is told nothing. The focus a program has is its pane's: the
window's keyboard focus and, inside the window, which split has the focus.

Usage: gate_focus_reports.py [--app PATH] [--only F1,F2,F3] [--fault NAME] [--keep]

Window: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the side tabs
harness (side_window.py, Xvfb), config {tools_panel off}. In each pane the gate starts, through the owner API, a small
Python program that puts its terminal in raw mode, optionally writes `ESC [ ? 1004 h`, then appends every byte it
reads to a file. The window's focus is taken with an X SetInputFocus to None (SideWindow.unfocus) and given back with
`xdotool windowfocus --sync`. Only the bytes read after a step are judged, so whatever the program read before it
(for example a report of the window's first focus) does not count.

Expected results, fixed before the run (each wait is at most 2 s, then 1 s more for anything extra to arrive):
  F1 window-focus     the program turned 1004 on. Window unfocused: it reads exactly ESC [ O. Window focused again:
                      it reads exactly ESC [ I. Twice over.
  F2 mode-off-silent  the program did not turn 1004 on. Window unfocused and focused again, twice: it reads nothing.
  F3 split-focus      tab 0 split right (Ctrl+Shift+D), a program with 1004 on in each pane. Ctrl+Alt+Left (from the
                      right pane, which has the focus after the split) : the right pane's program reads exactly ESC [ O
                      and the left one's exactly ESC [ I. Ctrl+Alt+Right: the left reads exactly ESC [ O and the right
                      exactly ESC [ I.

Prints one "PASS Fn name" or "FAIL Fn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted fault
(BOLTTY_CONTROL_FAULT): no-focus-in-out, the panes write no focus reports (as 2.5.0); it must fail F1 and F3 (F2
passes, nothing is expected there).
"""

from __future__ import annotations

import base64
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

NAMES = {"F1": "window-focus", "F2": "mode-off-silent", "F3": "split-focus"}
FAULTS = {"no-focus-in-out": {"F1", "F3"}}
FOCUS_IN, FOCUS_OUT = b"\x1b[I", b"\x1b[O"
WAIT_SECONDS = 2.0
EXTRA_SECONDS = 1.0
READER = (
    "import os, sys, termios, tty\n"
    "out, ready, mode = sys.argv[1], sys.argv[2], sys.argv[3]\n"
    "tty.setraw(0)\n"
    "if mode == 'on':\n"
    "    os.write(1, b'\\x1b[?1004h')\n"
    "open(ready, 'w').close()\n"
    "with open(out, 'ab', buffering=0) as stream:\n"
    "    while True:\n"
    "        data = os.read(0, 64)\n"
    "        if not data:\n"
    "            break\n"
    "        stream.write(data)\n"
)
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


class Reader:
    """The raw-mode program in one pane and the file of the bytes it read."""

    def __init__(self, win: SideWindow, pane: str, name: str, mode: str) -> None:
        self.win = win
        self.out = win.work / "home" / f"{name}.bytes"
        ready = win.work / "home" / f"{name}.ready"
        script = win.work / "home" / "focus_reader.py"
        script.write_text(READER, encoding="utf-8")
        until(lambda: win.cwd(pane).endswith("/HIH"), f"pane {name}'s shell", 20)
        line = f"python3 {script} {self.out} {ready} {mode}\n"
        win.owner.call(3, "input", tab_id=pane, data=base64.b64encode(line.encode()).decode())
        until(ready.exists, f"the reader in pane {name} starts", 10)
        time.sleep(0.5)

    def read(self) -> bytes:
        return self.out.read_bytes() if self.out.exists() else b""


def after(readers: list[Reader], act, wants: list[bytes]) -> list[bytes]:
    """Runs `act`, waits until every reader has read at least its wanted bytes (at most WAIT_SECONDS), then
    EXTRA_SECONDS more; returns what each read during that time."""
    marks = [len(reader.read()) for reader in readers]
    act()
    deadline = time.monotonic() + WAIT_SECONDS
    while time.monotonic() < deadline:
        if all(len(r.read()) - m >= len(w) for r, m, w in zip(readers, marks, wants, strict=True)):
            break
        time.sleep(0.05)
    time.sleep(EXTRA_SECONDS)
    return [r.read()[m:] for r, m in zip(readers, marks, strict=True)]


def focus(win: SideWindow) -> None:
    win.x("windowfocus", "--sync", win.wid)


def window(step) -> None:
    work = Path(tempfile.mkdtemp(prefix="boltty-focus-reports-"))
    try:
        win = SideWindow(
            work,
            APP,
            {"tools_panel": "off"},
            fault=FAULT,
            extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"},
            keep=KEEP,
        )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            focus(win)
            step(win)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def window_rounds(win: SideWindow, reader: Reader, out: bytes, back: bytes) -> list[str]:
    problems = []
    for round_number in (1, 2):
        (got,) = after([reader], win.unfocus, [out])
        if got != out:
            problems.append(f"round {round_number}, window unfocused: read {got!r}, want {out!r}")
        (got,) = after([reader], lambda: focus(win), [back])
        if got != back:
            problems.append(f"round {round_number}, window focused again: read {got!r}, want {back!r}")
    return problems


def f1(win: SideWindow) -> None:
    reader = Reader(win, win.pane_of(0), "f1", "on")
    problems = window_rounds(win, reader, FOCUS_OUT, FOCUS_IN)
    check("F1", not problems, "; ".join(problems))


def f2(win: SideWindow) -> None:
    reader = Reader(win, win.pane_of(0), "f2", "off")
    problems = window_rounds(win, reader, b"", b"")
    check("F2", not problems, "; ".join(problems))


def f3(win: SideWindow) -> None:
    win.key("ctrl+shift+d")
    until(lambda: len(leaves(win.workspace()["groups"][0]["layout"])) == 2, "the split opens", 10)
    left_pane, right_pane = leaves(win.workspace()["groups"][0]["layout"])
    until(lambda: win.workspace()["groups"][0]["focus"] == right_pane, "the right pane has the focus", 2)
    left = Reader(win, left_pane, "left", "on")
    right = Reader(win, right_pane, "right", "on")
    problems = []
    for key, wants in (("ctrl+alt+Left", (FOCUS_IN, FOCUS_OUT)), ("ctrl+alt+Right", (FOCUS_OUT, FOCUS_IN))):

        def press(key: str = key) -> None:
            focus(win)
            win.key(key)

        got = after([left, right], press, list(wants))
        for side, read, want in zip(("left", "right"), got, wants, strict=True):
            if read != want:
                problems.append(f"{key}: the {side} pane read {read!r}, want {want!r}")
    check("F3", not problems, "; ".join(problems))


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        raise SystemExit(f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
    for number, step in (("F1", f1), ("F2", f2), ("F3", f3)):
        if ONLY and number not in ONLY:
            continue
        try:
            window(step)
        except Fail as error:
            check(number, False, str(error))
    passed = all(results.values()) and bool(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
