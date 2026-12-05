#!/usr/bin/env python3
"""Gate for how the window follows tab switches made outside it: its follow loop (one long workspace_wait on a lane of
its own, renewed as each ends) must show another owner's switch at once, whether the window is behind the server or
ahead of it, must not send a split to a tab the window has not caught up with, and must outlive a failed reply.

Usage: gate_follow.py [--app PATH] [--only A,A2,B,B2,C] [--fault NAME] [--keep]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb at scale 1 in the side
tabs harness (side_window.SideWindow), one window per check, with top tabs, the tools panel off, animations and the
cursor blink off, and ask_before_closing off. Each window gets a second tab (Ctrl+Shift+T) before its check. Outside
switches are the owner API's workspace_set with the revision workspace_get gave just before it. What the window
shows is the tab whose `tab` control (group other than editor-tabs) is `checked` in the main-window screen line of
the control record; the tab controls are in paint order, left to right, so the checked one's place is the shown tab.
A time is measured from the moment the workspace_set reply arrives to the first look at the record that shows the
tab, the record read every 10 ms.

Expected results, fixed before the run:
  A follow-catches-up   5 rounds. Each starts with tab 0 shown and 1.5 s of quiet. Two workspace_set calls back to
                        back (active 1, then active 0), then after 100 ms a third (active 1). The window shows tab 1
                        within 300 ms of the third reply, in each of the 5 rounds.
  B split-goes-where-   5 rounds. Each starts with tab 1 shown, both tabs holding 1 pane, and 1.5 s of quiet. A
    server-says         workspace_set to tab 0, then at once Ctrl+Shift+D (split) to the window. 2 s later the
                        server's workspace holds 2 panes in tab 0, 1 pane in tab 1, and active 0, in each of the 5
                        rounds. (The new pane is closed again with Ctrl+Shift+W between rounds.)
  A2 catches-up-when-   5 rounds. Each starts with tab 0 shown and 1.5 s of quiet. The window switches itself twice
     ahead              (Ctrl+Tab, Ctrl+Tab: tab 1, then tab 0), so it is ahead of the reply its lane gets; 50 ms
                        after the second key, workspace_set to tab 1. The window shows tab 1 within 300 ms of that
                        reply, in each of the 5 rounds.
  B2 split-when-ahead   5 rounds as A2, then at once Ctrl+Shift+D: 2 s later the server's workspace holds 1 pane in
                        tab 0, 2 panes in tab 1, and active 1, in each of the 5 rounds.
  C lane-survives-error the window started with BOLTTY_LANE_FAIL_ONCE=1: in a boltty-gpui built with control-faults
                        that makes the lane's first workspace_wait reply fail as if the server had refused it, and
                        the window writes the line "workspace lane: injected failure" to stderr. That line is there
                        within 10 s of the first frame (without it the check cannot judge and fails as such); then 5
                        outside switches 1.5 s apart, alternating between the tabs, are each shown within 300 ms.

Planted faults (a boltty-gpui built with control-faults, BOLTTY_CONTROL_FAULT), each with the check it must fail:
  follow-sleeps-when-ahead  the follow loop waits a status interval (1 s) whenever its revision differs from the
                            reply's, the window ahead included, as before the fix (a split still          A2
                            catches up first, so B2 holds)
  split-target-stale        a split goes to the tab the window last showed, and the follow loop never
                            runs, so the window learns a switch only at the status tick                   B B2
  lane-ends-on-error        (with BOLTTY_LANE_FAIL_ONCE=1) a failed reply ends the follow loop, as before
                            the fix, so switches show only at the status tick                             C

On a build without the fix (v2.0.0-dev.83, pin main-83, run 2026-12-05): A failed in 1 round of 5 (366 ms) and B
passed, since a window behind the server catches up at once; A2 and B2 put the window ahead, where the old loop
sleeps 1 s, and catch it: each failed 3 of its 5 rounds (A2 at 370, 440 and 867 ms; B2 with the split in tab 0 and
active back to 0). C fails as "cannot judge" (no hook).

Prints one "PASS X name" or "FAIL X name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", REPO / "target/release/boltty-gpui")).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = [n.strip() for n in arg("--only", "A,A2,B,B2,C").split(",") if n.strip()]

CONFIG = {
    "tab_style": "horizontal",
    "tools_panel": "off",
    "animations": False,
    "cursor_blink": "off",
    "ask_before_closing": False,
}
ROUNDS = 5
SHOWN_LIMIT = 0.300
QUIET = 1.5
LOOK_EVERY = 0.010
INJECTED = "workspace lane: injected failure"
NAMES = {
    "A": "follow-catches-up",
    "B": "split-goes-where-server-says",
    "A2": "catches-up-when-ahead",
    "B2": "split-when-ahead",
    "C": "lane-survives-error",
}

results = []


def check(number, passed, why=""):
    results.append(passed)
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def shown(win):
    """The place of the tab the window shows (its checked tab control), or None."""
    line = win.screen("main-window") or {}
    tabs = [
        c
        for c in line.get("controls", [])
        if c.get("kind") == "tab" and c.get("group") != "editor-tabs"
    ]
    return next((place for place, c in enumerate(tabs) if c.get("checked")), None)


def pane_count(layout):
    if "Leaf" in layout:
        return 1
    split = layout["Split"]
    return pane_count(split["first"]) + pane_count(split["second"])


def counts(win):
    space = win.workspace()
    return [pane_count(g["layout"]) for g in space["groups"]], space["active"]


def switch(win, index):
    """An outside switch to tab `index`; returns the time its reply arrived. A change the window makes between the
    read and the write makes the server refuse the stale revision, so it reads and tries again (at most 5 times)."""
    for attempt in range(5):
        space = win.workspace()
        try:
            win.owner.call(
                3,
                "workspace_set",
                revision=space["revision"],
                groups=space["groups"],
                active=index,
            )
            return time.monotonic()
        except Fail:
            if attempt == 4:
                raise
    raise AssertionError("unreachable")


def ahead_then_switch(win):
    """From tab 0 shown: the window switches itself to tab 1 and back (Ctrl+Tab twice, as fast as xdotool sends them),
    which leaves it ahead of the reply its lane gets; 50 ms later an outside switch to tab 1. Returns its reply time."""
    win.x("key", "ctrl+Tab")
    win.x("key", "ctrl+Tab")
    time.sleep(0.05)
    return switch(win, 1)


def time_to_show(win, index, since, limit=1.0):
    """Seconds from `since` until the window shows tab `index`, or None if it does not within `limit`."""
    while time.monotonic() - since < limit:
        if shown(win) == index:
            return time.monotonic() - since
        time.sleep(LOOK_EVERY)
    return None


def settle_on(win, index):
    """Tab `index` shown (switched from outside if need be), then QUIET seconds with nothing happening."""
    if shown(win) != index or win.workspace()["active"] != index:
        switch(win, index)
    until(
        lambda: shown(win) == index and win.workspace()["active"] == index,
        f"tab {index} shown",
        5,
    )
    time.sleep(QUIET)


def start(work, name, extra_env=None):
    win = SideWindow(
        work / name, APP, CONFIG, fault=FAULT, keep=KEEP, extra_env=extra_env
    )
    until(lambda: win.screen("main-window") is not None, "the window draws", 20)
    win.new_tab()
    win.focus_window()
    win.away()
    return win


def ms(seconds):
    return "none within 1 s" if seconds is None else f"{seconds * 1000:.0f} ms"


def check_a(work):
    win = start(work, "a")
    try:
        times = []
        for _ in range(ROUNDS):
            settle_on(win, 0)
            switch(win, 1)
            switch(win, 0)
            time.sleep(0.1)
            since = switch(win, 1)
            times.append(time_to_show(win, 1, since))
        late = [t for t in times if t is None or t > SHOWN_LIMIT]
        check(
            "A",
            not late,
            f"tab 1 shown after {[ms(t) for t in times]} (want each within 300 ms)",
        )
    finally:
        win.close()


def check_a2(work):
    win = start(work, "a2")
    try:
        times = []
        for _ in range(ROUNDS):
            settle_on(win, 0)
            since = ahead_then_switch(win)
            times.append(time_to_show(win, 1, since))
        late = [t for t in times if t is None or t > SHOWN_LIMIT]
        check(
            "A2",
            not late,
            f"tab 1 shown after {[ms(t) for t in times]} (want each within 300 ms)",
        )
    finally:
        win.close()


def check_b2(work):
    win = start(work, "b2")
    try:
        wrong = []
        for round_number in range(1, ROUNDS + 1):
            close_extra_panes(win)
            settle_on(win, 0)
            ahead_then_switch(win)
            win.x("key", "ctrl+shift+d")
            time.sleep(2)
            panes, active = counts(win)
            if panes != [1, 2] or active != 1:
                wrong.append(
                    f"round {round_number}: panes per tab {panes}, active {active} (want [1, 2], active 1)"
                )
        close_extra_panes(win)
        check("B2", not wrong, "; ".join(wrong))
    finally:
        win.close()


def close_extra_panes(win):
    """Every tab back to one pane: the tab shown from outside, then Ctrl+Shift+W in its focused (newest) pane."""
    panes, _ = counts(win)
    for index, count in enumerate(panes):
        for _ in range(count - 1):
            settle_on(win, index)
            before = counts(win)[0][index]
            win.key("ctrl+shift+w")
            until(
                lambda i=index, b=before: counts(win)[0][i] == b - 1,
                f"a pane of tab {index} closes",
                5,
            )


def check_b(work):
    win = start(work, "b")
    try:
        wrong = []
        for round_number in range(1, ROUNDS + 1):
            close_extra_panes(win)
            settle_on(win, 1)
            switch(win, 0)
            win.x("key", "ctrl+shift+d")
            time.sleep(2)
            panes, active = counts(win)
            if panes != [2, 1] or active != 0:
                wrong.append(
                    f"round {round_number}: panes per tab {panes}, active {active} (want [2, 1], active 0)"
                )
        close_extra_panes(win)
        check("B", not wrong, "; ".join(wrong))
    finally:
        win.close()


def check_c(work):
    win = start(work, "c", extra_env={"BOLTTY_LANE_FAIL_ONCE": "1"})
    try:
        deadline = time.monotonic() + 10
        while INJECTED not in win.errors() and time.monotonic() < deadline:
            time.sleep(0.2)
        if INJECTED not in win.errors():
            check(
                "C",
                False,
                f"no {INJECTED!r} on the window's stderr: the hook is missing, so the check cannot judge",
            )
            return
        settle_on(win, 0)
        times = []
        for round_number in range(ROUNDS):
            target = 1 - round_number % 2
            since = switch(win, target)
            times.append(time_to_show(win, target, since))
            time.sleep(QUIET)
        late = [t for t in times if t is None or t > SHOWN_LIMIT]
        check(
            "C",
            not late,
            f"switches shown after {[ms(t) for t in times]} (want each within 300 ms)",
        )
    finally:
        win.close()


def main():
    work = Path(tempfile.mkdtemp(prefix="boltty-follow-"))
    runs = {"A": check_a, "A2": check_a2, "B": check_b, "B2": check_b2, "C": check_c}
    wanted = [n for n in ("A", "A2", "B", "B2", "C") if n in ONLY]
    try:
        for number in wanted:
            try:
                runs[number](work)
            except Fail as error:
                check(number, False, f"stopped: {error}")
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    passed = len(results) == len(wanted) and all(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
