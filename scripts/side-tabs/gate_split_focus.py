#!/usr/bin/env python3
"""Gate: a tab keeps its project while the keyboard moves between its splits.

A tab belongs to its focused pane's current project. When focus moves between two splits whose shells are in the
same project, the tab never leaves that project, not even for one frame: the title bar's project button keeps its
label, the tab's side-tab-row keeps its group and branch, the project's header stays drawn with its branch, and no
"Other" header appears. When focus moves to a split in another project, the tab goes straight from one project to the
other, never through Other or a blank.

Usage: gate_split_focus.py [--app PATH] [--only S1|S2|S3] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the side tabs
harness (side_window.py) at scale 1, config {tab_style vertical, tab_groups project, tools_panel off} (with the tools
panel on, two splits leave the side column folded to icons, which draws no headers). In ~/HIH the
gate makes the git repositories atlas-api (branch main) and billing (branch dev). One tab, split right with
Ctrl+Shift+D; each pane's shell is sent `cd` through the owner API. Focus moves with Ctrl+Alt+Left and
Ctrl+Alt+Right.

Every line of the control record is a change the window drew, so the gate replays the record from just before each
focus move to the end of that move's watch and checks each line; a state that lasted one frame is seen.

Expected results, fixed before the run (seconds are the longest wait):
  S1 same-project   both panes in ~/HIH/atlas-api. Before the moves, within 10 s and then unchanged for 2 s: the
                    project button's label is "atlas-api", tab 0's side-tab-row has group "atlas-api" and
                    branch_drawn "main", no "Other" group is drawn, and the "atlas-api" group, when drawn,
                    has branch "main". Then six focus moves, Left, Right, Left, Right, Left, Right. Each moves
                    the workspace's focus to the other pane within 1 s, and is watched for 2.5 s. In every record
                    line from the first move to the end of the last watch: the project button (when the main-window
                    screen is written) is there and labelled "atlas-api"; tab 0's drawn side-tab-row has group
                    "atlas-api" and branch_drawn "main"; no drawn side-tab-group is "Other"; the "atlas-api"
                    side-tab-group is never written absent and its branch is "main" whenever it is written.
  S2 other-project  the left pane in ~/HIH/atlas-api (main), the right one in ~/HIH/billing (dev). The same six
                    moves and watches. In every record line from the first move to the end of the last watch: the
                    project button is there and labelled "atlas-api" or "billing"; tab 0's drawn side-tab-row has
                    group "atlas-api" or "billing" and branch_drawn "main" or "dev"; no drawn side-tab-group is
                    "Other". After each move, within 2 s the label and tab 0's row group are the newly focused pane's
                    project and its row's branch_drawn that project's branch, and they stay so to the end of that
                    move's watch.
  S3 close-focus    a closed split gives the focus to the pane next to it in its sibling half: the pane it was
                    split from when it was the second half. Panes close by `exit` typed through the owner API; each
                    close is judged within 5 s and again 2 s later. Tab 0 as P0 | (P1 over P2), with Ctrl+Shift+D
                    on the focused pane each time; the focus moved with Ctrl+Alt+arrows to P0, then back to P2.
                    (a) P2 closes: tab 0 holds P0 and P1, focus P1 (not the first pane, not the one focused before).
                    Tab 1 (Ctrl+Shift+T) as Q0 | (Q1 over Q2), the focus moved to Q1. (b) Q1 closes: tab 1 holds Q0
                    and Q2, focus Q2. Q2 split again (Q3, focused). (d) Q0, which has no focus, closes: tab 1 holds
                    Q2 and Q3, focus still Q3.

Prints one "PASS Sn name" or "FAIL Sn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted fault
(BOLTTY_CONTROL_FAULT): split-look-focus-only, the status tick builds the side-tab look, tab title and folder only for
a split tab's focused pane, as 2.2.0 does, so a pane that has just taken the focus has no project or branch until the
next tick. It must fail S1 and S2. close-focus-first-leaf: a closed split gives its tab's focus to the tab's first
pane, as 2.5.0 does; it must fail S3.
"""

from __future__ import annotations

import base64
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = set(arg("--only", "").split(",")) - {""}
KEEP = "--keep" in ARGS

ATLAS, BILLING = "atlas-api", "billing"
BRANCHES = {ATLAS: "main", BILLING: "dev"}
OTHER = "Other"
ABSENT = [0, 0, 0, 0]
MOVES = ("ctrl+alt+Left", "ctrl+alt+Right") * 3
FOCUS_SECONDS = 1.0
WATCH_SECONDS = 2.5
SETTLE_SECONDS = 10
STEADY_SECONDS = 2.0
CHANGE_SECONDS = 2.0
NAMES = {"S1": "same-project", "S2": "other-project", "S3": "close-focus"}
FAULTS = {"split-look-focus-only": {"S1", "S2"}, "close-focus-first-leaf": {"S3"}}
CLOSE_SECONDS = 5.0
GIT_ENV = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Fixture Author",
    "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
    "GIT_COMMITTER_NAME": "Fixture Author",
    "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
}
results: dict[str, bool] = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def git(folder, *args):
    subprocess.run(["git", *args], cwd=folder, env={**os.environ, **GIT_ENV}, check=True, capture_output=True)


def make_repo(folder, branch):
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "README").write_text("readme\n")
    git(folder, "init", "-q", "-b", branch)
    git(folder, "add", "-A")
    git(folder, "commit", "-q", "-m", "start")


def drawn(line):
    return bool(line) and line.get("box") not in (None, ABSENT)


def leaves(layout):
    if "Leaf" in layout:
        return [layout["Leaf"]]
    split = layout["Split"]
    return leaves(split["first"]) + leaves(split["second"])


class Look:
    """The state the checks read, kept up to date line by line from the control record."""

    def __init__(self):
        self.label = None
        self.row = None
        self.groups = {}

    def take(self, line):
        """Applies one record line; returns True when it is one the checks read."""
        kind = line.get("record")
        if kind == "screen" and line.get("screen") == "main-window":
            button = next(
                (
                    c
                    for c in line.get("controls", [])
                    if c.get("group") == "project-switcher" and c.get("kind") == "button"
                ),
                None,
            )
            self.label = button.get("label") if button else None
            return True
        if kind == "landmark" and line.get("name") == "side-tab-row" and line.get("tab") == 0:
            self.row = line if drawn(line) else None
            return True
        if kind == "landmark" and line.get("name") == "side-tab-group":
            self.groups[line.get("index", 0)] = line
            return True
        return False

    def drawn_groups(self):
        return {g.get("project"): g for g in self.groups.values() if drawn(g)}

    def row_group(self):
        return self.row.get("group") if self.row else None

    def row_branch(self):
        return self.row.get("branch_drawn") if self.row else None


def replay(win, start):
    """(line number, Look after it) for each record line from `start` that the checks read, after a Look of every
    earlier line."""
    records = win.records()
    look = Look()
    for line in records[:start]:
        look.take(line)
    states = []
    for number, line in enumerate(records[start:], start):
        if look.take(line):
            snapshot = Look()
            snapshot.label, snapshot.row, snapshot.groups = look.label, look.row, dict(look.groups)
            states.append((number, line, snapshot))
    return states, look


def now_look(win):
    return replay(win, len(win.records()))[1]


def same_project_wrong(state, line):
    """Why one state of S1 is wrong, or None."""
    wrong = []
    if line.get("record") == "screen" and state.label != ATLAS:
        wrong.append(f"project button {state.label!r}")
    if (
        line.get("name") == "side-tab-row"
        and state.row is not None
        and (state.row_group() != ATLAS or state.row_branch() != BRANCHES[ATLAS])
    ):
        wrong.append(f"tab 0 row group {state.row_group()!r} branch {state.row_branch()!r}")
    if line.get("name") == "side-tab-group":
        if drawn(line) and line.get("project") == OTHER:
            wrong.append("an Other header")
        if line.get("project") == ATLAS and (not drawn(line) or line.get("branch") != BRANCHES[ATLAS]):
            wrong.append(f"the {ATLAS} header box {line.get('box')} branch {line.get('branch')!r}")
    return "; ".join(wrong) or None


def other_project_wrong(state, line):
    """Why one state of S2 is wrong (outside the two projects), or None."""
    wrong = []
    if line.get("record") == "screen" and state.label not in BRANCHES:
        wrong.append(f"project button {state.label!r}")
    if (
        line.get("name") == "side-tab-row"
        and state.row is not None
        and (state.row_group() not in BRANCHES or state.row_branch() not in BRANCHES.values())
    ):
        wrong.append(f"tab 0 row group {state.row_group()!r} branch {state.row_branch()!r}")
    if line.get("name") == "side-tab-group" and drawn(line) and line.get("project") == OTHER:
        wrong.append("an Other header")
    return "; ".join(wrong) or None


def settled(look, project):
    groups = look.drawn_groups()
    return (
        look.label == project
        and look.row_group() == project
        and look.row_branch() == BRANCHES[project]
        and (groups.get(project) or {}).get("branch", BRANCHES[project]) == BRANCHES[project]
        and OTHER not in groups
    )


def describe(look):
    return (
        f"label {look.label!r}, row group {look.row_group()!r} branch {look.row_branch()!r}, "
        f"headers {sorted(look.drawn_groups())}"
    )


def config():
    return {"tab_style": "vertical", "tab_groups": "project", "tools_panel": "off"}


def split_window(win, hih, right_folder):
    """Tab 0 split right; the left pane cd'd to atlas-api and the right one to `right_folder`. Returns the panes
    (left, right)."""
    make_repo(hih / ATLAS, BRANCHES[ATLAS])
    make_repo(hih / BILLING, BRANCHES[BILLING])
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+d")
    until(lambda: len(leaves(win.workspace()["groups"][0]["layout"])) == 2, "the split opens", 10)
    left, right = leaves(win.workspace()["groups"][0]["layout"])
    for pane, folder in ((left, ATLAS), (right, right_folder)):
        until(lambda p=pane: win.cwd(p).endswith("/HIH"), f"pane {pane} shell", 20)
        data = base64.b64encode(f"cd ~/HIH/{folder}\n".encode()).decode()
        win.owner.call(3, "input", tab_id=pane, data=data)
        until(lambda p=pane, f=folder: win.cwd(p).endswith("/HIH/" + f), f"pane {pane} in {folder}", 10)
    return left, right


def focused(win):
    return win.workspace()["groups"][0]["focus"]


def wait_steady(win, project):
    """Waits until the window shows `project` settled and then unchanged for STEADY_SECONDS; returns why not."""
    deadline = time.monotonic() + SETTLE_SECONDS
    while not settled(now_look(win), project):
        if time.monotonic() > deadline:
            return f"before the moves, within {SETTLE_SECONDS} s: {describe(now_look(win))}, want {project} settled"
        time.sleep(0.2)
    start = len(win.records())
    time.sleep(STEADY_SECONDS)
    for _, _, state in replay(win, start)[0]:
        if not settled(state, project):
            return f"before the moves, not steady for {STEADY_SECONDS} s: {describe(state)}"
    return None


def moves(win, panes, folders, judge, follow):
    """Makes the six moves, each watched; returns the problems found."""
    problems = []
    first = len(win.records())
    for number, key in enumerate(MOVES, 1):
        before = focused(win)
        mark = len(win.records())
        win.x("windowfocus", "--sync", win.wid)
        win.key(key)
        pressed = time.monotonic()
        while focused(win) == before and time.monotonic() - pressed < FOCUS_SECONDS:
            time.sleep(0.05)
        target = focused(win)
        if target == before:
            problems.append(f"move {number} ({key}) left the focus on {before} for {FOCUS_SECONDS} s")
            continue
        project = folders[panes.index(target)]
        reached = None
        while time.monotonic() - pressed < WATCH_SECONDS:
            if follow and reached is None and settled_row(now_look(win), project):
                reached = time.monotonic() - pressed
            time.sleep(0.05)
        if follow:
            states = replay(win, mark)[0]
            first_shown = next((i for i, (_, _, st) in enumerate(states) if settled_row(st, project)), None)
            last = now_look(win)
            if reached is None or first_shown is None or not settled_row(last, project):
                problems.append(f"move {number} ({key}) to {project}: {describe(last)} after {WATCH_SECONDS} s")
            elif reached > CHANGE_SECONDS:
                problems.append(
                    f"move {number} ({key}) to {project}: shown after {reached:.2f} s, want {CHANGE_SECONDS}"
                )
            elif any(
                not settled_row(st, project)
                for _, line, st in states[first_shown:]
                if line.get("record") == "screen" or line.get("name") == "side-tab-row"
            ):
                problems.append(f"move {number} ({key}) to {project}: it showed {project}, then left it")
    for _, line, state in replay(win, first)[0]:
        why = judge(state, line)
        if why:
            problems.append(f"a drawn change showed {why} ({describe(state)})")
            break
    return problems


def settled_row(look, project):
    return look.label == project and look.row_group() == project and look.row_branch() == BRANCHES[project]


def window(step):
    work = Path(tempfile.mkdtemp(prefix="boltty-split-focus-"))
    try:
        win = SideWindow(
            work, APP, config(), fault=FAULT, extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}, keep=KEEP
        )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            step(win, win.work / "home/HIH")
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def s1(win, hih):
    panes = split_window(win, hih, ATLAS)
    why = wait_steady(win, ATLAS)
    if why:
        check("S1", False, why)
        return
    problems = moves(win, list(panes), [ATLAS, ATLAS], same_project_wrong, follow=False)
    check("S1", not problems, "; ".join(problems[:3]))


def s2(win, hih):
    panes = split_window(win, hih, BILLING)
    project = BILLING if focused(win) == panes[1] else ATLAS
    why = wait_steady(win, project)
    if why:
        check("S2", False, why)
        return
    problems = moves(win, list(panes), [ATLAS, BILLING], other_project_wrong, follow=True)
    check("S2", not problems, "; ".join(problems[:3]))


def group_of(win, g):
    return win.workspace()["groups"][g]


def split_focused(win, g, count):
    """Ctrl+Shift+D on tab `g`'s focused pane; returns the new pane, which has the focus."""
    before = leaves(group_of(win, g)["layout"])
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+d")
    until(lambda: len(leaves(group_of(win, g)["layout"])) == count, f"split {count - 1} opens", 10)
    (new,) = [pane for pane in leaves(group_of(win, g)["layout"]) if pane not in before]
    until(lambda: group_of(win, g)["focus"] == new, "the new split has the focus", 2)
    until(lambda: win.cwd(new).endswith("/HIH"), f"pane {new}'s shell", 20)
    return new


def focus_pane(win, g, target):
    """Moves tab `g`'s focus with Ctrl+Alt+arrows until `target` has it."""
    keys = [key for key in ("ctrl+alt+Left", "ctrl+alt+Right", "ctrl+alt+Up", "ctrl+alt+Down") for _ in range(3)]
    for key in keys + keys:
        if group_of(win, g)["focus"] == target:
            return
        win.x("windowfocus", "--sync", win.wid)
        win.key(key)
        time.sleep(0.3)
    until(lambda: group_of(win, g)["focus"] == target, f"the focus reaches {target}", 1)


def close_pane(win, g, closed, left, want, names, case):
    """`exit` into `closed`; returns why tab `g` does not have the panes `left` with `want` focused within
    CLOSE_SECONDS and still 2 s later, or None."""
    win.owner.call(3, "input", tab_id=closed, data=base64.b64encode(b"exit\n").decode())

    def done():
        group = group_of(win, g)
        return sorted(leaves(group["layout"])) == sorted(left) and group["focus"] == want

    deadline = time.monotonic() + CLOSE_SECONDS
    while time.monotonic() < deadline and not done():
        time.sleep(0.05)
    if done():
        time.sleep(2.0)
    group = group_of(win, g)
    if not done():
        return (f"({case}) after {names[closed]} closed: panes {[names.get(p, p) for p in leaves(group['layout'])]}, "
                f"focus {names.get(group['focus'], group['focus'])}, want {names[want]}")
    return None


def s3(win, hih):
    problems = []
    # Tab 0 as P0 | (P1 over P2).
    p0 = group_of(win, 0)["focus"]
    until(lambda: win.cwd(p0).endswith("/HIH"), "tab 0's shell", 20)
    p1 = split_focused(win, 0, 2)
    p2 = split_focused(win, 0, 3)
    names = {p0: "P0", p1: "P1", p2: "P2"}
    # (a) the second half of a split, after P0 had the focus: back to P1, which it was split from.
    focus_pane(win, 0, p0)
    focus_pane(win, 0, p2)
    why = close_pane(win, 0, p2, [p0, p1], p1, names, "a")
    if why:
        problems.append(why)
    # A second tab, Q0 | (Q1 over Q2) again.
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+t")
    until(lambda: len(win.workspace()["groups"]) == 2, "a second tab opens", 10)
    q0 = group_of(win, 1)["focus"]
    until(lambda: win.cwd(q0).endswith("/HIH"), "tab 1's shell", 20)
    q1 = split_focused(win, 1, 2)
    q2 = split_focused(win, 1, 3)
    # (b) the first half of a split, with the focus: to its sibling half's nearest pane Q2, not the first pane.
    names.update({q0: "Q0", q1: "Q1", q2: "Q2"})
    focus_pane(win, 1, q1)
    why = close_pane(win, 1, q1, [q0, q2], q2, names, "b")
    if why:
        problems.append(why)
    else:
        # (d) a pane without the focus: Q2 split again (Q3, focused); Q0 closes; the focus stays on Q3.
        q3 = split_focused(win, 1, 3)
        names[q3] = "Q3"
        why = close_pane(win, 1, q0, [q2, q3], q3, names, "d")
        if why:
            problems.append(why)
    check("S3", not problems, "; ".join(problems))


def main():
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        raise SystemExit(f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
    for number, step in (("S1", s1), ("S2", s2), ("S3", s3)):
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
