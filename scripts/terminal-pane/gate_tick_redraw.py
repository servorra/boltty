#!/usr/bin/env python3
"""Gate: the window's once-a-second look at its panes draws a frame only when something drawn changes.

Usage: gate_tick_redraw.py [--app PATH] [--fault NAME] [--only T1,T2,T3] [--keep]

Every second the window asks the session server how each pane looks (its foreground program, whether it waits,
its title) and redraws when the look changed. The side tabs draw any program that is neither the shell nor an agent
tool the same way (mark "shell", state "working"; main_window/side_tabs.rs `mark_of` and `state_of`), so a pane
whose foreground program changes from one such program to another changes nothing on screen, and the window should
draw nothing for it.

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) in a real window (pane_gate_kit.Suite) with
BOLTTY_FRAME_TRACE and the control record, as scripts/terminal-pane/gate_hidden_redraw.py does, and judges frames the
same way: a frame "changed nothing" when the window's pixels (XGetImage, every 50 ms) are the same 20 ms before and
80 ms after it. Five tabs, one pane each, side tabs on the left: tab 0 shown and idle, tabs 1 to 4 hidden; tab 2 stays
idle at its prompt until T2. The pointer is parked outside the window and no key is sent during a measurement.

Checks (each prints "PASS Tn name" or "FAIL Tn name: why"):

  T1 flip quiet    Tabs 1, 3 and 4 run `while :; do sleep 0.7; python3 -c 'import time; time.sleep(0.7)'; done`: the
                   foreground program changes between sleep and python3 every 0.7 s, so consecutive looks one second
                   apart find another program most of the time, and each row draws the same throughout. From 3 s
                   after they start, for 10 s: at most 1 frame that changed nothing (on v2.4.0-dev.9 the window
                   draws one for each changed look: see the fault). Nothing else runs.
  T2 real change   The idle tab 2 runs `sleep 2; cat` (cat waits to read: needs you): 0.3 s before cat starts
                   its side-tab-row has state "working"; from the moment cat starts (2 s after the command), within
                   2 s (one look and a frame) the row has state "waiting", and a frame in that time changed the
                   pixels.
  T3 title         Tab 3's loop is stopped, 3 s later it sets its title (`printf '\\033]0;tick-title\\a'`): within 2 s
                   tab 3's side-tab-row has text "tick-title", and a frame in that time changed the pixels.

Planted fault (BOLTTY_CONTROL_FAULT, a build with control-faults; the run ends with "fault run: failed checks [...]"
and the check named must be among them):

  tick-raw-look T1   the tick compares the panes' raw looks (foreground program included) to decide whether to
                     draw, as v2.4.0-dev.9 does (main_window.rs, the status loop's shows_other_than).

Prints PASS (exit 0) or FAIL (exit 1) last.
"""

from __future__ import annotations

import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import gate_hidden_redraw as hidden
from pane_gate_kit import Expect, PaneWindow, Suite, take_lock, wait

GATE = "gate-tick-redraw"
TABS = 5
SHOWN = 0
FLIPPING = (1, 3, 4)
WAITER, TITLED = 2, 3
FLIP = "while :; do sleep 0.7; python3 -c 'import time; time.sleep(0.7)'; done\r"
SETTLE_S = 3.0
QUIET_S = 10.0
MAX_UNCHANGED = 1
STOP_S = 3.0
WAIT_COMMAND = "sleep 2; cat\r"
READ_AFTER_S = 2.0
CHANGE_S = 2.0
TITLE = "tick-title"
NAMES = {"T1": "flip quiet", "T2": "real change", "T3": "title"}
FAULTS = {"tick-raw-look": "T1"}


def row(win: PaneWindow, tab: int) -> dict:
    rows = [line for line in win.lines_of("side-tab-row") if line.get("tab") == tab]
    return rows[-1] if rows else {}


def changed_frame(trace: hidden.Trace, reader: hidden.Reader, start: float, end: float) -> bool:
    """Whether a frame between `start` and `end` (wall clock) changed the window's pixels."""
    return any(reader.unchanged(f) is False for f in trace.frames() if start <= f <= end)


def run(suite: Suite, only: set[str], results: dict[str, list[str]]) -> None:
    folder = Path(tempfile.mkdtemp(prefix="boltty-tick-", dir=os.environ.get("TMPDIR") or "/tmp"))
    trace = hidden.Trace(folder / "frames.csv")
    try:
        with suite.window(hidden.CONFIG, extra_env={"BOLTTY_FRAME_TRACE": str(trace.path)}) as win:
            for _ in range(TABS - 1):
                win.new_tab()
            for tab in FLIPPING:
                hidden.print_in(win, tab, FLIP)
            win.x("windowfocus", "--sync", str(win.wid))
            win.key(f"ctrl+{SHOWN + 1}")
            time.sleep(1.0)
            win.x("mousemove", "--sync", str(win.pw + 50), str(win.ph + 50))
            reader = hidden.Reader(win.env["DISPLAY"], (0, 0, win.pw, win.ph))
            try:
                measure(win, trace, reader, only, results)
            finally:
                reader.stop()
    finally:
        if not suite.keep:
            shutil.rmtree(folder, ignore_errors=True)


def measure(win: PaneWindow, trace: hidden.Trace, reader: hidden.Reader, only: set[str],
            results: dict[str, list[str]]) -> None:
    time.sleep(SETTLE_S)
    start = time.time()
    time.sleep(QUIET_S + hidden.AFTER_S + 0.2)
    if not only or "T1" in only:
        frames = [f for f in trace.frames() if start <= f <= start + QUIET_S]
        verdicts = [reader.unchanged(f) for f in frames]
        empty = sum(1 for v in verdicts if v is True)
        results["T1"] = [] if empty <= MAX_UNCHANGED else [
            (f"{empty} of {len(frames)} frames in {QUIET_S:g} s changed nothing while hidden tabs only changed their "
             f"foreground program (at most {MAX_UNCHANGED})")]
    if not only or "T2" in only:
        hidden.print_in(win, WAITER, WAIT_COMMAND)
        time.sleep(READ_AFTER_S - 0.3)
        before = row(win, WAITER).get("state")
        time.sleep(0.3)
        begin = time.time()
        waiting = wait(lambda: row(win, WAITER).get("state") == "waiting", CHANGE_S)
        time.sleep(hidden.AFTER_S + 0.1)
        wrong = []
        if before != "working":
            wrong.append(f"setup: tab {WAITER}'s row state {before!r} 0.3 s before its read (want 'working')")
        if not waiting:
            wrong.append(f"tab {WAITER}'s row state {row(win, WAITER).get('state')!r} {CHANGE_S:g} s after its read "
                         "started (want 'waiting')")
        elif not changed_frame(trace, reader, begin - 0.2, begin + CHANGE_S):
            wrong.append(f"no frame changed the pixels within {CHANGE_S:g} s of tab {WAITER}'s read starting")
        results["T2"] = wrong
    if not only or "T3" in only:
        hidden.print_in(win, TITLED, "\x03")
        time.sleep(STOP_S)
        begin = time.time()
        hidden.print_in(win, TITLED, f"printf '\\033]0;{TITLE}\\a'\r")
        titled = wait(lambda: row(win, TITLED).get("text") == TITLE, CHANGE_S)
        time.sleep(hidden.AFTER_S + 0.1)
        wrong = []
        if not titled:
            wrong.append(f"tab {TITLED}'s row text {row(win, TITLED).get('text')!r} {CHANGE_S:g} s after the title "
                         f"was set (want {TITLE!r})")
        elif not changed_frame(trace, reader, begin, begin + CHANGE_S):
            wrong.append(f"no frame changed the pixels within {CHANGE_S:g} s of tab {TITLED}'s title change")
        results["T3"] = wrong


def main() -> int:
    args = sys.argv[1:]

    def arg(name: str) -> str | None:
        return args[args.index(name) + 1] if name in args else None

    take_lock(Path(__file__).resolve(), args)
    app = Path(arg("--app") or os.environ.get("BOLTTY_BIN") or hidden.REPO / "target/release/boltty").resolve()
    fault, keep = arg("--fault"), "--keep" in args
    only = {name for name in (arg("--only") or "").split(",") if name}
    if only - set(NAMES):
        print(f"unknown checks: {sorted(only - set(NAMES))}")
        return 2
    suite = Suite(app, fault, keep, "boltty-tick")
    results: dict[str, list[str]] = {}
    expect = Expect()
    try:
        run(suite, only, results)
    except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
        expect.problems.append(f"HARNESS {error!r}")
    failed = []
    for name, title in NAMES.items():
        if only and name not in only:
            continue
        wrong = results.get(name, expect.problems or ["not reached"])
        if wrong:
            failed.append(name)
            print(f"FAIL {name} {title}: " + "; ".join(str(w) for w in wrong)[:1500], flush=True)
        else:
            print(f"PASS {name} {title}", flush=True)
    if fault:
        print(f"fault run: failed checks {failed}", flush=True)
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
