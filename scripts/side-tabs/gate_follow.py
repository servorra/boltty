#!/usr/bin/env python3
"""Gate for how the window follows tab switches made outside it: its follow loop (one long workspace_wait on a lane of
its own, renewed as each ends) must show a switch made outside the window at once, whether the window is behind the
server or ahead of it, must not send a split to a tab the window has not caught up with, and must outlive a failed
reply.

Usage: gate_follow.py [--app PATH] [--only A,A2,B,B2,C] [--fault NAME] [--keep]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness (side_window.SideWindow), one window per check, with top tabs, the tools panel off, animations and the
cursor blink off, and ask_before_closing off. Each window gets a second tab (Ctrl+Shift+T) before its check, and the
owner API names the tabs gate-zero and gate-one.

Each window keeps its own current tab, which a workspace_set from a connection naming no client does not move. What
still moves it from outside is a command typed in the pane that has its keyboard: `boltty-cli switch NAME` (a basic
action under the default pane_commands, so nothing asks). An outside switch is that command, the boltty-cli beside
the app, typed into the shown tab's focused pane through the owner API's input and followed by writing a flag file
when it succeeds; its reply has arrived when the flag exists (looked for every 5 ms). A window gets back to a tab by
a click on its title-bar tab. What the window shows is the tab whose `tab` control (group other than editor-tabs) is
`checked` in the main-window screen line of the control record; the tab controls are in paint order, left to right,
so the checked one's place is the shown tab. "Active" below is that shown tab; the panes per tab are the server's
workspace_get layout, which every window shares. A time is measured from the flag to the first look at the record
that shows the tab, the record read every 10 ms.

Expected results, fixed before the run:
  A follow-catches-up   5 rounds. Each starts with tab 0 shown and 1.5 s of quiet. An outside switch to tab 1. The
                        window shows tab 1 within 300 ms of its reply, in each of the 5 rounds. (Two switches back to
                        back, as this check made before windows kept their own tab, cannot come from a pane: after
                        the first, the keyboard is in the other tab, and the server refuses the second.)
  B split-goes-where-   5 rounds. Each starts with tab 1 shown, both tabs holding 1 pane, and 1.5 s of quiet. An
    server-says         outside switch to tab 0, then at once Ctrl+Shift+D (split) to the window. 2 s later the
                        server's workspace holds 2 panes in tab 0, 1 pane in tab 1, and active 0, in each of the 5
                        rounds. (The new pane is closed again with Ctrl+Shift+W between rounds.)
  A2 catches-up-when-   5 rounds. Each starts with tab 0 shown, 1.5 s of quiet and the switch command to tab 1 typed
     ahead              in tab 0's pane without its Enter. The window switches itself twice (Ctrl+Tab, Ctrl+Tab: tab
                        1, then tab 0), so it is ahead of the reply its lane gets; 50 ms after the second key, the
                        Enter. The window shows tab 1 within 300 ms of the switch's reply, in each of the 5 rounds.
  B2 split-when-ahead   5 rounds as A2, then at once Ctrl+Shift+D: 2 s later the server's workspace holds 1 pane in
                        tab 0, 2 panes in tab 1, and active 1, in each of the 5 rounds.
  C lane-survives-error the window started with BOLTTY_LANE_FAIL_ONCE=1: in a boltty built with control-faults
                        that makes the lane's first workspace_wait reply fail as if the server had refused it, and
                        the window writes the line "workspace lane: injected failure" to stderr. That line is there
                        within 10 s of the first frame (without it the check cannot judge and fails as such, as on a
                        release build); then 5 outside switches 1.5 s apart, alternating between the tabs, are each
                        shown within 300 ms.

Planted faults (a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each with the check it must fail:
  split-target-stale        a key acts on the tab the window last showed (no catch-up first), and the
                            follow loop never runs, so the window learns a switch only at the status
                            tick                                                                    A A2 B B2
  lane-ends-on-error        (with BOLTTY_LANE_FAIL_ONCE=1) a failed reply ends the follow loop, as before
                            the fix, so switches show only at the status tick                             C
The build's fault follow-sleeps-when-ahead (the follow loop sleeps 1 s while the window is ahead of its reply) is not
planted here: a switch from a pane comes only after the command has started, when the loop is no longer ahead, so
nothing a pane can do reaches it.

Before windows kept their own tab, the outside switch was a workspace_set. On a build without the fix then
(v2.0.0-dev.83, pin main-83, run 2026-12-05): A failed in 1 round of 5 (366 ms) and B
passed, since a window behind the server catches up at once; A2 and B2 put the window ahead, where the old loop
sleeps 1 s, and catch it: each failed 3 of its 5 rounds (A2 at 370, 440 and 867 ms; B2 with the split in tab 0 and
active back to 0). C fails as "cannot judge" (no hook).

Prints one "PASS X name" or "FAIL X name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import base64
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


APP = Path(arg("--app", REPO / "target/release/boltty")).resolve()
CLI = APP.parent / "boltty-cli"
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
TAB_NAMES = ["gate-zero", "gate-one"]
FLAG_EVERY = 0.005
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
    """The panes of each tab (the server's layout) and the tab the window shows."""
    space = win.workspace()
    return [pane_count(g["layout"]) for g in space["groups"]], shown(win)


def first_pane(win, index):
    def walk(layout):
        return layout["Leaf"] if "Leaf" in layout else walk(layout["Split"]["first"])

    return walk(win.workspace()["groups"][index]["layout"])


def type_into(win, pane, text):
    data = base64.b64encode(text.encode()).decode()
    win.owner.call(3, "input", tab_id=pane, data=data)


def name_tabs(win):
    for index, name in enumerate(TAB_NAMES):
        win.owner.call(3, "tab_rename", tab_id=first_pane(win, index), name=name)


def typed_switch(win, index):
    """Types the switch to tab `index` into the shown tab's pane, without its Enter; returns the flag files to wait on
    (success, refusal) and the refusal's text file."""
    stamp = time.monotonic_ns()
    home = win.work / "home"
    done, refused, said = home / f"switched-{stamp}", home / f"refused-{stamp}", home / f"refusal-{stamp}"
    pane = first_pane(win, shown(win))
    type_into(win, pane, f"{CLI} switch {TAB_NAMES[index]} 2>{said} && : > {done} || : > {refused}")
    return pane, (done, refused, said)


def replied(flags):
    """The time the switch's reply arrived (its flag appeared); a refused switch is the harness's failure."""
    done, refused, said = flags
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if done.exists():
            return time.monotonic()
        if refused.exists():
            raise Fail(f"the pane's switch was refused: {said.read_text(errors='replace').strip()!r}")
        time.sleep(FLAG_EVERY)
    raise Fail("the pane's switch did not end within 5 s")


def switch(win, index):
    """An outside switch to tab `index` from the shown tab's pane; returns the time its reply arrived."""
    pane, flags = typed_switch(win, index)
    type_into(win, pane, "\r")
    return replied(flags)


def ahead_then_switch(win):
    """From tab 0 shown: the switch to tab 1 is typed in tab 0's pane; the window switches itself to tab 1 and back
    (Ctrl+Tab twice, as fast as xdotool sends them), which leaves it ahead of the reply its lane gets; 50 ms later the
    switch's Enter. Returns its reply time."""
    pane, flags = typed_switch(win, 1)
    time.sleep(0.3)
    win.x("key", "ctrl+Tab")
    win.x("key", "ctrl+Tab")
    time.sleep(0.05)
    type_into(win, pane, "\r")
    return replied(flags)


def click_tab(win, index):
    """Shows tab `index` as a person does: a click on its title-bar tab."""
    line = win.screen("main-window") or {}
    tabs = [c for c in line.get("controls", []) if c.get("kind") == "tab" and c.get("group") != "editor-tabs"]
    win.click_box(tabs[index]["box"])


def time_to_show(win, index, since, limit=1.0):
    """Seconds from `since` until the window shows tab `index`, or None if it does not within `limit`."""
    while time.monotonic() - since < limit:
        if shown(win) == index:
            return time.monotonic() - since
        time.sleep(LOOK_EVERY)
    return None


def settle_on(win, index):
    """Tab `index` shown (a click on its tab if need be), then QUIET seconds with nothing happening."""
    # A window that learns an earlier switch late (as the planted faults make it) may leave the tab again during the
    # quiet time; then it is clicked back and the quiet starts over.
    for _ in range(6):
        if shown(win) != index:
            click_tab(win, index)
            if time_to_show(win, index, time.monotonic(), limit=2.0) is None:
                continue
        time.sleep(QUIET)
        if shown(win) == index:
            return
    raise Fail(f"tab {index} does not stay shown")


def start(work, name, extra_env=None):
    win = SideWindow(
        work / name, APP, CONFIG, fault=FAULT, keep=KEEP, extra_env=extra_env
    )
    until(lambda: win.screen("main-window") is not None, "the window draws", 20)
    win.new_tab()
    name_tabs(win)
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
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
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
