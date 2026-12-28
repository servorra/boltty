#!/usr/bin/env python3
"""Gate for the side tabs as a tree with hierarchy lines, and the Ctrl+Tab switcher.

Marc approved the mockup on 2026-11-29: mockups/side-tabs-hierarchy.html
("Hierarchy lines"); its Rules section and its drawLines fix every expected value here. The maintainer fixed the
open points the same day, and Marc chose R6 A: which projects are open or folded survives a restart; the config key is side_tab_lines with the values graph, quiet, trace, cards and off, default graph (Y1 A); Ctrl+Shift+Tab
as the first press opens the switcher on the least recently used tab (R2 A). Ctrl+Tab was "next tab" before; it is
the switcher now. The line model and the pixel checks are scripts/side-tabs/tree_lines.py.

Usage: gate_hierarchy_side.py [--app PATH] [--only H1,H2,...] [--fault NAME] [--keep]

Windows (1600 x 800 logical): boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py), config {tab_style vertical, tab_groups project, tools_panel off, command_input
classic, theme dark (light for the light window), restore_layout false, new_window_panes 1,
animations false, cursor_blink off}. In ~/HIH the gate makes three git repositories: boltty (branch gpui-g3), lotus
(main) and fieldmarshal (main). Tabs, by workspace index: 0 cd boltty, then split with Ctrl+Shift+D and the new pane
cd'd to boltty too and titled "cargo-watch" (OSC 0); 1 lotus; 2 boltty; 3 lotus; 4 fieldmarshal; 5 lotus;
6 fieldmarshal. Projects come in the order of their first tab: boltty, lotus, fieldmarshal. The list order of the tabs
is then 0, 2 | 1, 3, 5 | 4, 6, so Ctrl+1..7 go to workspace indexes 0, 2, 1, 3, 5, 4, 6 (workspace order would give
0..6). The fixture ends with tab 0 focused and, by header clicks, boltty open and lotus and fieldmarshal folded (how
a project met for the first time is folded is the builder's choice). tools_panel is off, so split tab 0 keeps its 60
columns a pane without the side column giving way (Y27).

Record contract (to go into scripts/window-chrome/RECORD.md, "Hierarchy lines"):
  side-tree-node     one landmark per node drawn in the list, index in list order, written in every style but cards:
                     "id" (opaque, unique), "parent" (the parent's id, null for a project), "level" (0 project, 1 tab,
                     2 pane), "folder" (true for a project and for a tab with pane rows), "kind" ("project", "tab" or
                     "pane"), "project" (the project's label), "tab" (the workspace index, tabs and panes), "pane"
                     (the pane id, panes), "anchor" (the box a guide starts under or a line ends at: the header's
                     chevron, the tab's 28 px icon, the pane's 16 px icon) and "row" (the row's box). Nodes no longer
                     drawn are written absent.
  side-tab-lines     index 0: "style", the style drawn now.
  side-tab-group     (today's) gains "count": the words at the header's right end: the tab count ("3"), "N needs you"
                     while folded with tabs that need you, "M of N" while the filter has text.
  side-tab-row       (today's) box [0,0,0,0] for a tab not shown; a folded project's needs-you tabs are shown.
  side-pane-row      one landmark per pane row, index in list order: "tab", "pane" and "focused" (the focused pane of
                     the shown tab); the pane rows are list-row controls in group "side-panes" labelled with the
                     pane's title.
  tab-number         while Ctrl is held: one landmark per number shown, index the number (1..9), "tab" the workspace
                     index it goes to; absent otherwise.
  line-style picker  an icon-button "Line style" in the side column's head opens the popover screen "line-style":
                     one menu-item per style, labelled Git graph, Quiet, Trace, Cards, Off, checked on the style in
                     use, Git graph's with "detail" "default"; the screen line's field "list" is "side-tabs" (the
                     Files tree's "Files line style" button opens the same screen with "files").
  tab-switcher       while the switcher shows: the popover screen "tab-switcher", and one landmark "tab-switcher-row"
                     per tab, index in the switcher's order, with "tab" (workspace index), "project" and "selected".

Expected results, fixed before the run (seconds are the longest wait):
  H1 every-project    within 3 s the drawn side-tab-group projects are exactly ["boltty", "lotus", "fieldmarshal"],
                      and the side-tree-node projects (kind "project") the same, in that order.
  H2 fold-in-place    a click on lotus's header: within 2 s lotus's folded is false, and the workspace's active
                      index (0) and tab 0's focused pane have not changed; a second click folds it again, the same.
  H3 kept-open        lotus and fieldmarshal unfolded by their headers, then Ctrl+3 (tab 1) and a click on tab 6's
                      row: all three headers still have folded false.
  H4 folded-needs     fieldmarshal folded, `printf '\\a'` in tab 4: within 3 s fieldmarshal's header has folded true,
                      needs_you 1 and count "1 needs you"; tab 4's side-tab-row is drawn and tab 6's is not; boltty's
                      count is "2".
  H5 one-click        a click on tab 4's row while fieldmarshal is folded makes the active index 4 within 2 s; a click
                      on the side-pane-row of tab 0's first pane makes the active index 0 and that pane focused; a
                      click at the guide's x inside tab 2's row (a line takes no click) makes the active index 2.
  H6 pane-rows        with tab 0 shown: exactly two side-pane-rows are drawn, both of tab 0, with tab 0's two panes,
                      "focused" true on the workspace's focused pane only; no other tab has pane rows.
  H7 filter           a click in the "Filter tabs" field, then:
                      "marshal": the drawn headers are exactly ["fieldmarshal"], folded false, count "2 of 2", and the
                      drawn rows are tabs 4 and 6; Escape: the field is empty and fieldmarshal is folded again;
                      "cargo-watch" (a pane title): headers ["boltty"], count "1 of 2", rows tab 0 only; Escape;
                      "gpui-g3" (a branch): headers ["boltty"], count "2 of 2"; Escape;
                      "lotus" then Enter: the active index is 1 (lotus's first tab in list order), the field is empty,
                      lotus is open, and fieldmarshal is folded as before.
  H8 numbers          fieldmarshal folded. Ctrl held: within 1 s the drawn tab-number landmarks are exactly the drawn
                      rows' places in the list order 0, 2, 1, 3, 5, 4, 6 (1 tab 0, 2 tab 2, 3 tab 1, 4 tab 3, 5 tab 5,
                      and 6 tab 4 only while its row is drawn as needing you; a number sits on its row, as the mockup's
                      .num, so a folded tab without a row shows none), no number for a pane row, rows 0, 1, 2, 3, 5
                      drawn and 6 not; released: none within 1 s. Ctrl+6 makes the active index 4 and Ctrl+7 makes it
                      6, with fieldmarshal still folded; Ctrl+3 makes it 1.
  H9 l-key            a click on tab 0's row, then L: side-tab-lines style quiet within 1 s and the config file's
                      side_tab_lines "quiet"; L, L, L, L: trace, cards, off, graph; Shift+L: off; L: graph. A click in
                      the pane, then L: the pane's text ends with "$ l" and the style is still graph. A click in the
                      filter field, then L: the field holds "l" and the style is still graph; Escape.
  H10 picker          a click on "Line style": the screen line-style lists exactly the five labels, "Git graph"
                      checked with detail "default"; a click on "Trace": style trace and side_tab_lines "trace" within
                      1 s, and the screen is gone.
  H11 switcher        Ctrl+1, Ctrl+3, Ctrl+6, Ctrl+7 (recent use: 6, 4, 1, 0). Ctrl down, Tab: within 1 s the screen
                      tab-switcher shows, its rows begin with tabs [6, 4, 1, 0] and row 1 (tab 4) is selected, and the
                      active index is still 6; Tab: tab 1 selected; Shift+Tab: tab 4 selected; Ctrl up: the active
                      index is 4 within 1 s and the rows are gone. Ctrl down, Tab, Ctrl up: the active index is 6
                      (two quick presses flip back). Ctrl down, Tab, Escape, Ctrl up: still 6. Ctrl down,
                      Shift+Tab: the selected row is the last one (the least recently used tab); Escape, Ctrl up.
  H12 graph           style graph, dark, tab 0 shown, all three projects open: every guide, start dot, turn, leg and
                      split-tab dot as tree_lines.py's model says (level 0 lines ANSI 4 #5e9cf0, level 1 ANSI 5
                      #c586e8, opacity .78); the same window's light twin (theme light) with #526b7d and #805c53; and
                      a scale 2 window: each guide's two device columns 2 floor(x) and 2 floor(x) + 1 hold the full
                      line colour.
  H13 quiet           style quiet: guides and legs in the foreground at .18 (dark) and .30 (light), no dots.
  H14 trace           style trace, tab 0 shown: the route to its focused pane's row in ANSI 12 #82b4ff at .9
                      (light: ANSI 4 #526b7d) over the base at .14 (.24), the end dot at its row, other legs base
                      only. Then boltty folded while tab 0 is shown: no route pixel in the side column (at most 4
                      pixels near the route colour).
  H15 cards           style cards: no side-tree-node drawn, at most 4 pixels in the side column near a line colour;
                      boltty's tab rows are at least 56 px high and lotus's (open) exactly 28.
  H16 off             style off: the nodes are drawn and every guide and leg middle of the Git graph model is the
                      background beside it (within 4).
  H17 kept-across-restart  a first window with the fixture tabs: boltty and lotus unfolded, fieldmarshal folded, then
                      closed (server too). A second window on the same work folder (same config, restore_layout false),
                      the same tabs opened again: within 3 s boltty and lotus have folded false and fieldmarshal true.
                      Where the fold state is saved is the builder's choice (state folder or config), keyed so the same
                      repositories find it again.
  H18 needs-plural    in a window of its own: fieldmarshal folded, `printf '\\a'` in tabs 4 and 6: within 3 s its header
                      has needs_you 2 and count "2 need you" (one tab "needs you", two "need you"), folded true, and
                      both tabs' side-tab-rows are drawn.

Prints one "PASS Hn name" or "FAIL Hn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT, a boltty built with control-faults); each must make its check fail:
  folded-project-hidden H1   header-switches-project H2   refold-on-switch H3   folded-hides-waiting H4
  pane-row-click-dead H5     pane-rows-single H6          filter-current-project H7   numbers-skip-folded H8
  l-in-terminal H9           picker-no-write H10          switcher-in-list-order H11  switch-before-release H11
  lines-wrong-level-colour H12   guide-off-half-pixel H12   turn-radius-4 H12   lines-full-opacity H12 H13
  trace-route-missing H14    cards-draw-lines H15         off-draws-lines H16
  folds-forgotten-on-restart H17    count-needs-singular H18
"""

import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
import tree_lines
from chrome_harness import Fail, RealWindow, until
from side_window import SideWindow

# 1600 logical px wide: beside the 236 px side column, split tab 0's two panes keep 60 columns each (about 600 px a
# pane at the fixture font, so at least about 1440 in all), and the side column never gives way (Y27) to its rail.
chrome_harness.LOGICAL_W = 1600

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set(arg("--only", "").split(",")) - {""}
KEEP = "--keep" in ARGS
PROJECTS = ["boltty", "lotus", "fieldmarshal"]
BRANCHES = {"boltty": "gpui-g3", "lotus": "main", "fieldmarshal": "main"}
# Workspace index -> project folder; tab 0 is the first tab, split later.
TAB_FOLDERS = [
    "boltty",
    "lotus",
    "boltty",
    "lotus",
    "fieldmarshal",
    "lotus",
    "fieldmarshal",
]
LIST_ORDER = [0, 2, 1, 3, 5, 4, 6]
PANE_TITLE = "cargo-watch"
GIT_ENV = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Fixture Author",
    "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
    "GIT_COMMITTER_NAME": "Fixture Author",
    "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
}

NAMES = {
    "H1": "every-project",
    "H2": "fold-in-place",
    "H3": "kept-open",
    "H4": "folded-needs",
    "H5": "one-click",
    "H6": "pane-rows",
    "H7": "filter",
    "H8": "numbers",
    "H9": "l-key",
    "H10": "picker",
    "H11": "switcher",
    "H12": "graph",
    "H13": "quiet",
    "H14": "trace",
    "H15": "cards",
    "H16": "off",
    "H17": "kept-across-restart",
    "H18": "needs-plural",
}
FAULTS = {
    "folded-project-hidden": ["H1"],
    "header-switches-project": ["H2"],
    "refold-on-switch": ["H3"],
    "folded-hides-waiting": ["H4"],
    "pane-row-click-dead": ["H5"],
    "pane-rows-single": ["H6"],
    "filter-current-project": ["H7"],
    "numbers-skip-folded": ["H8"],
    "l-in-terminal": ["H9"],
    "picker-no-write": ["H10"],
    "switcher-in-list-order": ["H11"],
    "switch-before-release": ["H11"],
    "lines-wrong-level-colour": ["H12"],
    "guide-off-half-pixel": ["H12"],
    "turn-radius-4": ["H12"],
    "lines-full-opacity": ["H12", "H13"],
    "trace-route-missing": ["H14"],
    "cards-draw-lines": ["H15"],
    "off-draws-lines": ["H16"],
    "folds-forgotten-on-restart": ["H17"],
    "count-needs-singular": ["H18"],
}
results = {}


def chosen(number):
    return not ONLY or number in ONLY


def check(number, passed, why=""):
    if number in results or not chosen(number):
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def wait(test, seconds, step=0.15):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


# ---------------------------------------------------------------- fixtures and the window


def git(folder, *args):
    subprocess.run(
        ["git", *args],
        cwd=folder,
        env={**os.environ, **GIT_ENV},
        check=True,
        capture_output=True,
    )


def make_projects(hih):
    for name in PROJECTS:
        folder = hih / name
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "README").write_text(f"{name}\n")
        git(folder, "init", "-q", "-b", BRANCHES[name])
        git(folder, "add", "-A")
        git(folder, "commit", "-q", "-m", "start")


def config(theme):
    return {
        "theme": theme,
        "tab_style": "vertical",
        "tab_groups": "project",
        # Off: with it, split tab 0's two panes cannot keep 60 columns each and the side column gives way (Y27).
        "tools_panel": "off",
        "command_input": "classic",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
    }


class ScaledWindow(SideWindow):
    """A SideWindow at another scale than 1 (the side tabs harness fixes 1)."""

    def __init__(
        self, scale, work, app, settings, fault=None, extra_env=None, keep=False
    ):
        # SideWindow sets GPUI_X11_SCALE_FACTOR 1 and adds extra_env after it.
        self.extra_env = {**(extra_env or {}), "GPUI_X11_SCALE_FACTOR": f"{scale:g}"}
        self.config_file = None
        self.screen_size = None
        RealWindow.__init__(self, scale, work, app, settings, fault, keep)


def with_window(theme, step, scale=1):
    work = Path(tempfile.mkdtemp(prefix="boltty-hierarchy-"))
    try:
        env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
        if scale == 1:
            win = SideWindow(
                work, APP, config(theme), fault=FAULT, extra_env=env, keep=KEEP
            )
        else:
            win = ScaledWindow(
                scale, work, APP, config(theme), fault=FAULT, extra_env=env, keep=KEEP
            )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            make_projects(win.work / "home/HIH")
            open_fixture_tabs(win)
            step(win)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def open_fixture_tabs(win, fold=True):
    """Opens the docstring's tabs; with `fold`, ends with boltty open and lotus and fieldmarshal folded."""
    win.send(0, "cd ~/HIH/boltty\n")
    until(
        lambda: win.cwd(win.pane_of(0)).endswith("/HIH/boltty"), "tab 0 in boltty", 10
    )
    first = win.pane_of(0)
    win.key("ctrl+shift+d")
    until(lambda: win.pane_of(0) != first, "tab 0 split", 10)
    # The system bashrc's PROMPT_COMMAND sets the title back to user@host:path at every prompt. Only Boltty's own
    # prompt hooks (its OSC 7 folder report and prompt marks) are kept, so the pane keeps the title the gate sets.
    win.send(
        0,
        "cd ~/HIH/boltty; PROMPT_COMMAND=(__boltty_precmd __boltty_prompt); "
        f"printf '\\033]0;{PANE_TITLE}\\007'\n",
    )
    until(
        lambda: win.cwd(win.pane_of(0)).endswith("/HIH/boltty"),
        "tab 0's second pane in boltty",
        10,
    )
    for folder in TAB_FOLDERS[1:]:
        index = win.new_tab()
        win.send(index, f"cd ~/HIH/{folder}\n")
        until(
            lambda i=index, f=folder: win.cwd(win.pane_of(i)).endswith("/HIH/" + f),
            f"tab {index} in {folder}",
            10,
        )
    focus_tab(win, 0)
    if fold:
        # How a project met for the first time is folded is not fixed by the mockup; the checks start from one state.
        for project, want in (("boltty", False), ("lotus", True), ("fieldmarshal", True)):
            set_folded(win, project, want)
            if folded(win, project) is not want:
                raise Fail(f"the fixture could not set {project} folded {want}")


def own_view(win):
    """Makes the window's owner connection speak for the window: a hello naming the client id the window gave the
    server (its record's session-client line). Since window groups, a workspace_set from a connection that names no
    window moves only the shared view, not what this window shows, and workspace_get answers with that view."""
    if getattr(win, "_named_conn", None) is win.owner:
        return
    client = until(lambda: (win.landmark_lines("session-client").get(0) or {}).get("client"),
                   "the window's session-client line", 5)
    win.owner.call(3, "hello", client=client)
    win._named_conn = win.owner


def focus_tab(win, index):
    own_view(win)
    space = win.workspace()
    win.owner.call(
        3,
        "workspace_set",
        revision=space["revision"],
        groups=space["groups"],
        active=index,
    )
    until(lambda: win.workspace()["active"] == index, f"tab {index} active", 5)
    time.sleep(0.6)


def active(win):
    return win.workspace()["active"]


def tab_panes(win, index):
    def leaves(layout):
        if "Leaf" in layout:
            return [layout["Leaf"]]
        split = layout["Split"]
        return leaves(split["first"]) + leaves(split["second"])

    return leaves(win.workspace()["groups"][index]["layout"])


# ---------------------------------------------------------------- reading the record


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def headers(win):
    lines = win.landmark_lines("side-tab-group")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def header(win, project):
    return next((h for h in headers(win) if h.get("project") == project), None)


def folded(win, project):
    found = header(win, project)
    return None if found is None else found.get("folded")


def shown_rows(win):
    """The workspace indexes of the side-tab-rows drawn now."""
    return sorted(tab for tab, line in win.rows_by_tab().items() if drawn(line))


def pane_rows(win):
    lines = win.landmark_lines("side-pane-row")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def numbers(win):
    lines = win.landmark_lines("tab-number")
    return {i: lines[i].get("tab") for i in sorted(lines) if drawn(lines[i])}


def style(win):
    return (win.landmark_lines("side-tab-lines").get(0) or {}).get("style")


def stored(win, key):
    try:
        return json.loads(Path(win.config_path).read_text(encoding="utf-8")).get(key)
    except (OSError, ValueError):
        return None


def nodes(win):
    return tree_lines.nodes_from(win.landmark_lines("side-tree-node"))


def node_lines(win):
    lines = win.landmark_lines("side-tree-node")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def filter_field(win):
    return next(
        (
            c
            for c in win.controls()
            if c.get("kind") == "field" and c.get("label") == "Filter tabs"
        ),
        None,
    )


def click_header(win, project):
    found = header(win, project)
    if found is None:
        raise Fail(f"no header for {project}")
    win.click_box(found["box"])
    win.away()


def set_folded(win, project, want):
    if folded(win, project) != want:
        click_header(win, project)
        wait(lambda: folded(win, project) == want, 2)


def click_row(win, tab):
    line = win.rows_by_tab().get(tab)
    if not drawn(line):
        raise Fail(f"tab {tab}'s row is not drawn")
    win.click_box(line["box"])
    win.away()


def ctrl_number(win, number):
    win.key(f"ctrl+{number}")
    time.sleep(0.5)


def set_style(win, name):
    """Writes side_tab_lines to the config file and waits for the window to draw it (live reload)."""
    path = Path(win.config_path)
    data = json.loads(path.read_text(encoding="utf-8"))
    data["side_tab_lines"] = name
    path.write_text(json.dumps(data), encoding="utf-8")
    if not wait(lambda: style(win) == name, 4):
        raise Fail(
            f"the window did not draw style {name} within 4 s of the file saying so (drawn: {style(win)})"
        )
    time.sleep(0.6)


def side_box(win):
    return win.landmark_box("side-tabs", 0)


# ---------------------------------------------------------------- the checks


def h1(win):
    want = PROJECTS
    ok = wait(lambda: [h.get("project") for h in headers(win)] == want, 3)
    tree = [
        line.get("project") for line in node_lines(win) if line.get("kind") == "project"
    ]
    check(
        "H1",
        ok and tree == want,
        f"headers {[h.get('project') for h in headers(win)]}, project nodes {tree}, want {want}",
    )


def h2(win):
    before = (active(win), win.pane_of(0))
    wrong = []
    for want in (False, True):
        click_header(win, "lotus")
        if not wait(lambda w=want: folded(win, "lotus") == w, 2):
            wrong.append(f"lotus folded {folded(win, 'lotus')}, want {want}")
        now = (active(win), win.pane_of(0))
        if now != before:
            wrong.append(f"active and tab 0's pane went from {before} to {now}")
    check("H2", not wrong, "; ".join(wrong))


def h3(win):
    set_folded(win, "lotus", False)
    set_folded(win, "fieldmarshal", False)
    ctrl_number(win, 3)
    click_row(win, 6)
    states = {p: folded(win, p) for p in PROJECTS}
    check(
        "H3",
        all(v is False for v in states.values()),
        f"folded after Ctrl+3 and a click on tab 6: {states}",
    )


def h4(win):
    focus_tab(win, 0)
    set_folded(win, "lotus", True)
    set_folded(win, "fieldmarshal", True)
    win.send(4, "printf '\\a'\n")
    ok = wait(
        lambda: (
            (header(win, "fieldmarshal") or {}).get("needs_you") == 1
            and (header(win, "fieldmarshal") or {}).get("count") == "1 needs you"
        ),
        3,
    )
    fm = header(win, "fieldmarshal") or {}
    rows = shown_rows(win)
    boltty = (header(win, "boltty") or {}).get("count")
    check(
        "H4",
        ok
        and fm.get("folded") is True
        and 4 in rows
        and 6 not in rows
        and boltty == "2",
        f"fieldmarshal { {k: fm.get(k) for k in ('folded', 'needs_you', 'count')} }, rows drawn {rows}, boltty count {boltty!r}",
    )


def h5(win):
    wrong = []
    set_folded(win, "fieldmarshal", True)
    try:
        click_row(win, 4)
        if not wait(lambda: active(win) == 4, 2):
            wrong.append(f"a click on tab 4's row: active {active(win)}")
    except Fail as error:
        wrong.append(str(error))
    focus_tab(win, 0)
    first = tab_panes(win, 0)[0]
    row = next((r for r in pane_rows(win) if r.get("pane") == first), None)
    if row is None:
        wrong.append("no pane row for tab 0's first pane")
    else:
        win.click_box(row["box"])
        win.away()
        if not wait(lambda: active(win) == 0 and win.pane_of(0) == first, 2):
            wrong.append(
                f"a click on the first pane's row: active {active(win)}, focus {win.pane_of(0)}, want {first}"
            )
    graph_nodes = nodes(win)
    guides, _ = tree_lines.model(graph_nodes, "graph", 1)
    tab2 = win.rows_by_tab().get(2)
    boltty = next(
        (
            n
            for n in graph_nodes.values()
            if n.line.get("kind") == "project" and n.line.get("project") == "boltty"
        ),
        None,
    )
    guide = next((g for g in guides if boltty and g.parent == boltty.id), None)
    if drawn(tab2) and guide is not None:
        x, y = math.floor(guide.x), tab2["box"][1] + tab2["box"][3] // 2
        win.move(x, y)
        time.sleep(0.15)
        win.x("click", "1")
        win.away()
        if not wait(lambda: active(win) == 2, 2):
            wrong.append(
                f"a click on the guide inside tab 2's row ({x}, {y}): active {active(win)}"
            )
    else:
        wrong.append("no boltty guide or tab 2 row to click through")
    check("H5", not wrong, "; ".join(wrong))


def h6(win):
    focus_tab(win, 0)
    panes = tab_panes(win, 0)
    focus = win.pane_of(0)
    rows = pane_rows(win)
    got = [(r.get("tab"), r.get("pane"), r.get("focused")) for r in rows]
    want = [(0, pane, pane == focus) for pane in panes]
    check("H6", got == want, f"pane rows {got}, want {want}")


def h7(win):
    wrong = []
    set_folded(win, "fieldmarshal", True)
    set_folded(win, "lotus", True)
    field = filter_field(win)
    if field is None:
        check("H7", False, "no field 'Filter tabs'")
        return

    def typed(text):
        win.click_box(field["box"])
        win.type(text)
        time.sleep(0.8)

    def clear():
        win.key("Escape")
        time.sleep(0.5)

    def state():
        return [
            (h.get("project"), h.get("folded"), h.get("count")) for h in headers(win)
        ], shown_rows(win)

    for text, want_headers, want_rows in (
        ("marshal", [("fieldmarshal", False, "2 of 2")], [4, 6]),
        (PANE_TITLE, [("boltty", False, "1 of 2")], [0]),
        ("gpui-g3", [("boltty", False, "2 of 2")], [0, 2]),
    ):
        typed(text)
        got = state()
        if got != (want_headers, want_rows):
            wrong.append(
                f"{text!r}: headers and rows {got}, want {(want_headers, want_rows)}"
            )
        clear()
        text_now = (filter_field(win) or {}).get("field_text")
        if text_now:
            wrong.append(f"Escape after {text!r} left {text_now!r} in the field")
        if text == "marshal" and folded(win, "fieldmarshal") is not True:
            wrong.append("fieldmarshal did not fold again when the filter was cleared")
    typed("lotus")
    win.key("Return")
    time.sleep(0.8)
    if active(win) != 1:
        wrong.append(f"Enter on 'lotus': active {active(win)}, want 1")
    if (filter_field(win) or {}).get("field_text"):
        wrong.append("Enter left text in the field")
    if folded(win, "lotus") is not False or folded(win, "fieldmarshal") is not True:
        wrong.append(
            f"after Enter lotus folded {folded(win, 'lotus')}, fieldmarshal {folded(win, 'fieldmarshal')}"
        )
    check("H7", not wrong, "; ".join(wrong))


def h8(win):
    wrong = []
    focus_tab(win, 0)
    set_folded(win, "fieldmarshal", True)
    win.x("keydown", "ctrl")
    try:
        # Numbers sit on rows (the mockup's .num), so a folded tab without a row shows none, but its place still
        # counts: every drawn row carries its list position, folded tabs included.
        def want():
            shown = shown_rows(win)
            return {n: tab for n, tab in enumerate(LIST_ORDER, 1) if tab in shown}

        if not wait(lambda: numbers(win) == want(), 1):
            wrong.append(
                f"with Ctrl held the numbers are {numbers(win)}, want {want()}"
            )
        rows = set(shown_rows(win))
        if not {0, 1, 2, 3, 5} <= rows or 6 in rows:
            wrong.append(
                f"rows drawn {sorted(rows)}: want 0, 1, 2, 3, 5 and not 6 (fieldmarshal folded)"
            )
    finally:
        win.x("keyup", "ctrl")
    if not wait(lambda: not numbers(win), 1):
        wrong.append(f"numbers still shown after Ctrl was released: {numbers(win)}")
    for number, want in ((6, 4), (7, 6), (3, 1)):
        ctrl_number(win, number)
        if active(win) != want:
            wrong.append(f"Ctrl+{number}: active {active(win)}, want {want}")
    if folded(win, "fieldmarshal") is not True:
        wrong.append("fieldmarshal unfolded on Ctrl+6/7")
    check("H8", not wrong, "; ".join(wrong))


def h9(win):
    wrong = []
    focus_tab(win, 0)
    click_row(win, 0)
    steps = [
        ("l", "quiet"),
        ("l", "trace"),
        ("l", "cards"),
        ("l", "off"),
        ("l", "graph"),
        ("shift+l", "off"),
        ("l", "graph"),
    ]
    for key, want in steps:
        win.key(key)
        if not wait(lambda w=want: style(win) == w, 1):
            wrong.append(f"{key}: style {style(win)}, want {want}")
            break
        if not wait(lambda w=want: stored(win, "side_tab_lines") == w, 1):
            wrong.append(
                f"{key}: side_tab_lines {stored(win, 'side_tab_lines')!r}, want {want!r}"
            )
            break
    pane = win.landmark_box("pane", 0)
    if pane:
        win.click_box(pane)
        win.key("l")
        time.sleep(0.6)
        text = win.pane_text(win.pane_of(active(win))).rstrip()
        if not text.endswith("$ l") or style(win) != "graph":
            wrong.append(f"L in the pane: text ends {text[-20:]!r}, style {style(win)}")
        win.key("ctrl+u")
    field = filter_field(win)
    if field:
        win.click_box(field["box"])
        win.key("l")
        time.sleep(0.6)
        if (filter_field(win) or {}).get("field_text") != "l" or style(win) != "graph":
            wrong.append(
                f"L in the filter: field {(filter_field(win) or {}).get('field_text')!r}, style {style(win)}"
            )
        win.key("Escape")
    check("H9", not wrong, "; ".join(wrong))


def h10(win):
    wrong = []
    button = next(
        (
            c
            for c in win.controls()
            if c.get("kind") == "icon-button" and c.get("label") == "Line style"
        ),
        None,
    )
    if button is None:
        check("H10", False, "no icon-button 'Line style'")
        return
    win.click_box(button["box"])

    def items():
        screen = win.screen("line-style") or {}
        return [c for c in screen.get("controls", []) if c.get("kind") == "menu-item"]

    wait(lambda: items(), 2)
    got = [(c.get("label"), c.get("checked"), c.get("detail")) for c in items()]
    want = [
        (label, label == "Git graph", "default" if label == "Git graph" else None)
        for label in tree_lines.SIDE_STYLE_LABELS
    ]
    if [(g[0], g[1]) for g in got] != [(w[0], w[1]) for w in want] or got[0][
        2
    ] != "default":
        wrong.append(f"menu items {got}, want {want}")
    # The Files tree's picker opens the same screen with "list" "files".
    if (win.screen("line-style") or {}).get("list") != "side-tabs":
        wrong.append(
            f"the line-style screen's list is {(win.screen('line-style') or {}).get('list')!r}, want 'side-tabs'"
        )
    trace = next((c for c in items() if c.get("label") == "Trace"), None)
    if trace:
        win.click_box(trace["box"])
        win.away()
        if not wait(
            lambda: style(win) == "trace" and stored(win, "side_tab_lines") == "trace",
            1,
        ):
            wrong.append(
                f"after Trace: style {style(win)}, side_tab_lines {stored(win, 'side_tab_lines')!r}"
            )
        if items():
            wrong.append("the line-style screen is still listed after the pick")
    check("H10", not wrong, "; ".join(wrong))


def switcher_rows(win):
    lines = win.landmark_lines("tab-switcher-row")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def selected(win):
    return next((r.get("tab") for r in switcher_rows(win) if r.get("selected")), None)


def h11(win):
    wrong = []
    for number in (1, 3, 6, 7):
        ctrl_number(win, number)
    win.x("keydown", "ctrl")
    try:
        win.x("key", "Tab")
        if not wait(lambda: switcher_rows(win), 1):
            wrong.append("Ctrl+Tab held: no tab-switcher-row within 1 s")
        tabs = [r.get("tab") for r in switcher_rows(win)]
        if tabs[:4] != [6, 4, 1, 0] or selected(win) != 4 or active(win) != 6:
            wrong.append(
                f"first press: rows {tabs}, selected {selected(win)}, active {active(win)}; want [6, 4, 1, 0, ...], 4, 6"
            )
        win.x("key", "Tab")
        time.sleep(0.3)
        if selected(win) != 1:
            wrong.append(f"Tab: selected {selected(win)}, want 1")
        win.x("key", "shift+Tab")
        time.sleep(0.3)
        if selected(win) != 4:
            wrong.append(f"Shift+Tab: selected {selected(win)}, want 4")
        if active(win) != 6:
            wrong.append(f"the active tab changed while Ctrl was held: {active(win)}")
    finally:
        win.x("keyup", "ctrl")
    if not wait(lambda: active(win) == 4 and not switcher_rows(win), 1):
        wrong.append(
            f"Ctrl released: active {active(win)}, rows {len(switcher_rows(win))}; want 4 and none"
        )
    win.x("keydown", "ctrl")
    win.x("key", "Tab")
    win.x("keyup", "ctrl")
    if not wait(lambda: active(win) == 6, 1):
        wrong.append(f"a quick Ctrl+Tab did not flip back to 6: {active(win)}")
    win.x("keydown", "ctrl")
    try:
        win.x("key", "Tab")
        time.sleep(0.3)
        win.x("key", "Escape")
    finally:
        win.x("keyup", "ctrl")
    time.sleep(0.5)
    if active(win) != 6:
        wrong.append(f"Escape: active {active(win)}, want 6 (stays)")
    win.x("keydown", "ctrl")
    try:
        win.x("key", "shift+Tab")
        time.sleep(0.5)
        rows = switcher_rows(win)
        if not rows or selected(win) != rows[-1].get("tab"):
            wrong.append(
                f"Ctrl+Shift+Tab first: selected {selected(win)}, want the last row {rows[-1].get('tab') if rows else None}"
            )
        win.x("key", "Escape")
    finally:
        win.x("keyup", "ctrl")
    check("H11", not wrong, "; ".join(wrong))


def pixel_checks(win, theme_mode, numbers_wanted):
    """H12-H16 in one window: tab 0 shown, every project open."""
    theme = tree_lines.graphite(theme_mode)
    focus_tab(win, 0)
    for project in PROJECTS:
        set_folded(win, project, False)
    for name, number in (
        ("graph", "H12"),
        ("quiet", "H13"),
        ("trace", "H14"),
        ("off", "H16"),
    ):
        if number not in numbers_wanted:
            continue
        set_style(win, name)
        found = nodes(win)
        if not found:
            check(number, False, f"{theme_mode}: no side-tree-node drawn")
            continue
        guides, legs = tree_lines.model(found, "graph" if name == "off" else name, 1)
        image = win.shot(f"{name}-{theme_mode}")
        # Trace's route ends at the focused pane's row of the shown tab (tab 0 is split).
        current = next(
            (
                n.id
                for n in found.values()
                if n.line.get("kind") == "pane" and n.line.get("pane") == win.pane_of(0)
            ),
            None,
        )
        problems = tree_lines.draw(image, guides, legs, found, theme, name, current)
        if name == "trace" and not problems:
            set_folded(win, "boltty", True)
            image = win.shot(f"trace-folded-{theme_mode}")
            look = tree_lines.Look(image, theme, "trace", 1, problems, "trace folded")
            box = side_box(win)
            bg = tree_lines.at(image, box[0] + box[2] - 3, box[1] + box[3] - 3)
            count = look.chromatic(box, bg) if box else 99
            if count > 4:
                problems.append(
                    f"trace with boltty folded: {count} pixels near the route colour, want at most 4"
                )
            set_folded(win, "boltty", False)
        results_for(number, theme_mode, problems)
    if "H15" in numbers_wanted:
        set_style(win, "cards")
        image = win.shot(f"cards-{theme_mode}")
        problems = []
        if node_lines(win):
            problems.append(f"{len(node_lines(win))} side-tree-nodes drawn in cards")
        box = side_box(win)
        look = tree_lines.Look(image, theme, "cards", 1, problems, "cards")
        bg = tree_lines.at(image, box[0] + box[2] - 3, box[1] + box[3] - 3)
        count = look.chromatic(box, bg)
        if count > 4:
            problems.append(f"{count} pixels near a line colour")
        rows = win.rows_by_tab()
        boltty_h = [rows[t]["box"][3] for t in (0, 2) if drawn(rows.get(t))]
        lotus_h = [rows[t]["box"][3] for t in (1, 3, 5) if drawn(rows.get(t))]
        if len(boltty_h) != 2 or min(boltty_h) < 56 or lotus_h != [28, 28, 28]:
            problems.append(
                f"row heights: boltty {boltty_h} (want two, at least 56), lotus {lotus_h} (want [28, 28, 28])"
            )
        results_for("H15", theme_mode, problems)
        set_style(win, "graph")


pending = {}


def results_for(number, label, problems):
    """Collects each pixel check's problems per window; the check is decided once every window has run."""
    pending.setdefault(number, []).extend(f"{label}: {p}" for p in problems)


def scale_two(win):
    theme = tree_lines.graphite("dark")
    focus_tab(win, 0)
    for project in PROJECTS:
        set_folded(win, project, False)
    set_style(win, "graph")
    found = nodes(win)
    guides, _ = tree_lines.model(found, "graph", 2)
    image = win.shot("graph-scale-2")
    problems = []
    look = tree_lines.Look(image, theme, "graph", 2, problems, "scale 2")
    for g in guides:
        look.guide(g)
    if not found:
        problems.append("no side-tree-node drawn")
    results_for("H12", "scale 2", problems)


def restart_check():
    """H17: the open and folded projects survive a restart (Marc, R6 A). Two windows one after the other on one work
    folder: the second starts fresh (restore_layout false) and the gate opens the same tabs again, so what it finds
    folded comes from the saved fold state, not from a restored layout."""
    work = Path(tempfile.mkdtemp(prefix="boltty-hierarchy-"))
    env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
    try:
        first = SideWindow(
            work, APP, config("dark"), fault=FAULT, extra_env=env, keep=KEEP
        )
        try:
            until(lambda: first.screen("main-window"), "the first window draws", 20)
            make_projects(first.work / "home/HIH")
            open_fixture_tabs(first)
            set_folded(first, "boltty", False)
            set_folded(first, "lotus", False)
            set_folded(first, "fieldmarshal", True)
            before = {p: folded(first, p) for p in PROJECTS}
            time.sleep(1)
        finally:
            first.close()
        if before != {"boltty": False, "lotus": False, "fieldmarshal": True}:
            check("H17", False, f"before the restart the folds were {before}")
            return
        # The second window must not read the first one's socket or record, and opens its frame trace only new.
        scale = work / "scale-1"
        stale_files = [scale / "controls.jsonl", scale / "frames.csv"]
        for stale in [*stale_files, *scale.glob("window.sock*")]:
            stale.unlink(missing_ok=True)
        second = SideWindow(
            work, APP, config("dark"), fault=FAULT, extra_env=env, keep=KEEP
        )
        try:
            until(lambda: second.screen("main-window"), "the second window draws", 20)
            # No folding here: what is folded must come from the first window's kept state.
            open_fixture_tabs(second, fold=False)
            want = {"boltty": False, "lotus": False, "fieldmarshal": True}
            wait(lambda: {p: folded(second, p) for p in PROJECTS} == want, 3)
            after = {p: folded(second, p) for p in PROJECTS}
            check("H17", after == want, f"after the restart {after}, want {want}")
        finally:
            second.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def h18(win):
    """Two tabs of one folded project need you: its header counts them in the plural."""
    focus_tab(win, 0)
    set_folded(win, "fieldmarshal", True)
    win.send(4, "printf '\\a'\n")
    win.send(6, "printf '\\a'\n")

    def counted():
        fm = header(win, "fieldmarshal") or {}
        return fm.get("needs_you") == 2 and fm.get("count") == "2 need you"

    ok = wait(counted, 3)
    fm = header(win, "fieldmarshal") or {}
    rows = shown_rows(win)
    check(
        "H18",
        ok and fm.get("folded") is True and 4 in rows and 6 in rows,
        f"fieldmarshal needs_you {fm.get('needs_you')}, count {fm.get('count')!r}, folded {fm.get('folded')}, "
        f"rows {rows}; want 2, '2 need you', folded, tabs 4 and 6 drawn",
    )


def main_window(win):
    for number, step in (
        ("H1", h1),
        ("H2", h2),
        ("H3", h3),
        ("H4", h4),
        ("H5", h5),
        ("H6", h6),
        ("H7", h7),
        ("H8", h8),
        ("H9", h9),
        ("H10", h10),
        ("H11", h11),
    ):
        if chosen(number):
            try:
                step(win)
            except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
                check(number, False, f"stopped: {error!r}")
    wanted = {n for n in ("H12", "H13", "H14", "H15", "H16") if chosen(n)}
    if wanted:
        try:
            pixel_checks(win, "dark", wanted)
        except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
            for number in wanted:
                results_for(number, "dark", [f"stopped: {error!r}"])


def light_window(win):
    wanted = {n for n in ("H12", "H13", "H14") if chosen(n)}
    try:
        pixel_checks(win, "light", wanted)
    except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
        for number in wanted:
            results_for(number, "light", [f"stopped: {error!r}"])


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT is not None and FAULT not in FAULTS:
        print(f"unknown fault {FAULT!r}; known: {sorted(FAULTS)}")
        return 2
    runs = [("dark", main_window, 1)]
    if any(chosen(n) for n in ("H12", "H13", "H14")):
        runs.append(("light", light_window, 1))
    if chosen("H12"):
        runs.append(("dark", scale_two, 2))
    for theme, step, scale in runs:
        try:
            with_window(theme, step, scale)
        except Fail as error:
            for number in NAMES:
                if number in ("H12", "H13", "H14", "H15", "H16"):
                    results_for(
                        number,
                        f"{theme} scale {scale}",
                        [f"the window failed: {error}"],
                    )
                else:
                    check(number, False, f"the window failed: {error}")
    if chosen("H18"):
        # A window of its own: the bells would change what the other checks' windows draw.
        try:
            with_window("dark", h18)
        except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
            check("H18", False, f"stopped: {error!r}")
    if chosen("H17"):
        try:
            restart_check()
        except Fail as error:
            check("H17", False, f"stopped: {error}")
    for number in ("H12", "H13", "H14", "H15", "H16"):
        if chosen(number):
            problems = pending.get(number, ["not run"])
            check(number, not problems, "; ".join(problems[:6]))
    wanted = [n for n in NAMES if chosen(n)]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
