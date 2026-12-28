#!/usr/bin/env python3
"""Gate for the hierarchy lines in the tools panel's Files tree, and the two Settings rows for the line styles.

Marc approved the mockup (side-tabs-hierarchy.html) on 2026-11-29
The Files tree has its own setting (R4 C), files_tree_lines, with the values graph,
quiet, trace and off (no cards: cards is a way of listing tabs), default graph (the maintainer, Y1 A); rows indent 18 px a
level (12 px before) to make room for the 8 px turn; a folder's line ends at its chevron and a file's runs on to its
name. The line model and the pixel checks are scripts/side-tabs/tree_lines.py.

Usage: gate_hierarchy_files.py [--app PATH] [--only F1,F2,...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py), config {theme dark (light for the light window), tab_style vertical, tab_groups
project, tools_panel on, command_input classic, restore_layout false, new_window_panes 1,
animations false, cursor_blink off}. ~/HIH/boltty is a git repository holding the mockup's tree:
  assets/boltty.svg; crates/boltty-core/Cargo.toml; crates/boltty/{Cargo.toml, src/{main.rs, tokens.rs,
  main_window/{agent_tabs.rs, side_tabs.rs, status.rs, status_tests.rs, parts/a.rs}}}; scripts/{gate-menu.sh,
  side-tabs/side_window.py}; CHANGELOG.md; Cargo.toml; README.md
committed, then status.rs changed (M) and status_tests.rs untracked (U). parts/ adds a fifth level so the colours
come round again. Tab 0 is cd'd into ~/HIH/boltty; Files shows that project. The gate opens crates, boltty, src,
main_window and parts by clicking their rows (top to bottom) and selects status.rs by clicking it.

Record contract (to go into scripts/window-chrome/RECORD.md, "Hierarchy lines"):
  files-tree-node   one landmark per row of the Files tree, index in list order: "id" and "path" (the path below the
                    root, "/"-joined), "parent" (the parent folder's path, null at the top), "level" (the depth, 0 at
                    the top), "folder" (bool), "open" (folders), "anchor" (a folder's chevron box, a file's name box)
                    and "row" (the row's box). Rows no longer drawn are written absent.
  files-tree-lines  index 0: "style", the style drawn now.
  The tree's rows stay list-row controls in group "files" labelled with the name; a click on a folder's row opens or
  closes it and gives the tree the keyboard.
  Settings > Appearance: the rows' controls are segments in group row:side_tab_lines and row:files_tree_lines; the
  rows' descriptions are the text of their settings-row-description landmarks (RECORD.md, Settings).

Expected results, fixed before the run (seconds are the longest wait):
  F1 own-setting      a click on the assets folder's row (twice: open, close) gives the tree the keyboard; L: within
                      1 s files-tree-lines style quiet and the file's files_tree_lines "quiet", while side-tab-lines
                      stays graph and side_tab_lines is not in the file; L, L, L: trace, off, graph (never cards);
                      Shift+L: off; L: graph. A click on tab 0's side row, then L: side_tab_lines "quiet" and
                      files-tree-lines still graph; Shift+L puts the side tabs back to graph.
  F2 indent           the open folders crates, boltty, src, main_window and parts (levels 0-4): each one's anchor
                      x is exactly 18 px right of its parent's (36 device px in a scale 2 window).
  F3 line-ends        Git graph: the leg into each file of main_window ends at its name - 5: on the leg's row mid, the
                      last column right of the turn with at least .3 of the leg's ink is name x - 6 (±1). Quiet: the
                      leg into each folder (parts, the child of main_window) ends at its chevron - 2: the last inked
                      column is chevron x - 3 (±1).
  F4 level-colours    Git graph, dark: the guides under crates, boltty, src, main_window and parts (levels
                      0, 1, 2, 3, 4) in ANSI 4 #5e9cf0, 5 #c586e8, 6 #3fc4c0, 3 #e2b64f and 4 #5e9cf0 again, at .78.
  F5 trace            Trace: the route runs to status.rs (its end dot at status.rs's row); after a click on src's row
                      (src closed) the route ends at src: its end dot at src's row and no route pixel below src's row
                      in the tree.
  F6 pixels           graph, quiet, trace and off as tree_lines.py's model says, in dark and in light (quiet .18/.30,
                      trace base .14/.24, route ANSI 12 #82b4ff dark and ANSI 4 #526b7d light).
  F7 settings-rows    Settings (Ctrl+,) > Appearance: row:side_tab_lines has exactly the segments Git graph, Quiet,
                      Trace, Cards, Off and the description "How the side tabs draw projects, tabs and panes. L steps
                      through them while the side tabs have the keyboard."; row:files_tree_lines exactly Git graph,
                      Quiet, Trace, Off and "How the tools panel's Files tree draws its folders. L steps through them
                      while the tree has the keyboard."; Git graph checked on both. A click on the files row's Quiet:
                      files_tree_lines "quiet" within 1 s and a button-small "Reset to default" in its group with the
                      tooltip "Reset to default: Git graph"; a click on it: the key is gone from the file within 1 s,
                      Git graph is checked and the button is gone. Side Trace and files Off, then "Reset page to
                      defaults", then "Reset page": neither key is in the file within 1 s.
  F8 bad-value        a window started with side_tab_lines "zigzag": its error output names side_tab_lines and each of
                      graph, quiet, trace, cards, off; one started with files_tree_lines "cards": its error output names
                      files_tree_lines and each of graph, quiet, trace, off (Y33: config errors say how to fix them).
  F9 picker           style graph; a click on the icon-button "Files line style" (at the right of the Files title):
                      within 2 s the popover screen "line-style" with the screen field "list" "files" and exactly the
                      menu-items Git graph, Quiet, Trace, Off, Git graph alone checked and alone with detail
                      "default"; Escape: no menu-item within 1 s and the style still graph; opened again, a click on
                      Quiet: within 1 s files-tree-lines style quiet and files_tree_lines "quiet", side_tab_lines not
                      in the file, the side tabs' style graph (or none drawn), and the screen gone.

Prints one "PASS Fn name" or "FAIL Fn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT, a boltty built with control-faults); each must make its check fail:
  files-follow-side F1   indent-12 F2   line-under-name F3   colour-by-depth-off F4   trace-through-closed F5
  files-lines-full-opacity F6   reset-keeps-key F7   files-row-offers-cards F7   bad-lines-value-silent F8
  files-picker-writes-side F9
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
sys.path.insert(0, str(REPO / "scripts/ai-help"))
import itertools

import gate_ai_settings as settings_page
import tree_lines
from chrome_harness import Fail, RealWindow, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set(arg("--only", "").split(",")) - {""}
KEEP = "--keep" in ARGS
FILES = [
    "assets/boltty.svg",
    "crates/boltty-core/Cargo.toml",
    "crates/boltty/Cargo.toml",
    "crates/boltty/src/main.rs",
    "crates/boltty/src/tokens.rs",
    "crates/boltty/src/main_window/agent_tabs.rs",
    "crates/boltty/src/main_window/side_tabs.rs",
    "crates/boltty/src/main_window/status.rs",
    "crates/boltty/src/main_window/parts/a.rs",
    "scripts/gate-menu.sh",
    "scripts/side-tabs/side_window.py",
    "CHANGELOG.md",
    "Cargo.toml",
    "README.md",
]
UNTRACKED = "crates/boltty/src/main_window/status_tests.rs"
CHANGED = "crates/boltty/src/main_window/status.rs"
OPEN_CHAIN = [
    "crates",
    "crates/boltty",
    "crates/boltty/src",
    "crates/boltty/src/main_window",
    "crates/boltty/src/main_window/parts",
]
SIDE_DESCRIPTION = "How the side tabs draw projects, tabs and panes. L steps through them while the side tabs have the keyboard."
FILES_DESCRIPTION = "How the tools panel's Files tree draws its folders. L steps through them while the tree has the keyboard."
GIT_ENV = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Fixture Author",
    "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
    "GIT_COMMITTER_NAME": "Fixture Author",
    "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
}

NAMES = {
    "F1": "own-setting",
    "F2": "indent",
    "F3": "line-ends",
    "F4": "level-colours",
    "F5": "trace",
    "F6": "pixels",
    "F7": "settings-rows",
    "F8": "bad-value",
    "F9": "picker",
}
FAULTS = {
    "files-follow-side": ["F1"],
    "indent-12": ["F2"],
    "line-under-name": ["F3"],
    "colour-by-depth-off": ["F4"],
    "trace-through-closed": ["F5"],
    "files-lines-full-opacity": ["F6"],
    "reset-keeps-key": ["F7"],
    "files-row-offers-cards": ["F7"],
    "bad-lines-value-silent": ["F8"],
    "files-picker-writes-side": ["F9"],
}
results = {}
pending = {}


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


def note(number, label, problems):
    pending.setdefault(number, []).extend(f"{label}: {p}" for p in problems)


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


def make_tree(root):
    for relative in FILES:
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(f"{relative}\n")
    git(root, "init", "-q", "-b", "gpui-g3")
    git(root, "add", "-A")
    git(root, "commit", "-q", "-m", "start")
    (root / CHANGED).write_text("changed\n")
    (root / UNTRACKED).write_text("new\n")


def config(theme, extra=None):
    return {
        "theme": theme,
        "tab_style": "vertical",
        "tab_groups": "project",
        "tools_panel": "on",
        "command_input": "classic",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        **(extra or {}),
    }


class ScaledWindow(SideWindow):
    """A SideWindow at another scale than 1 (the side tabs harness fixes 1)."""

    def __init__(
        self, scale, work, app, settings, fault=None, extra_env=None, keep=False
    ):
        self.extra_env = {**(extra_env or {}), "GPUI_X11_SCALE_FACTOR": f"{scale:g}"}
        self.config_file = None
        self.screen_size = None
        RealWindow.__init__(self, scale, work, app, settings, fault, keep)


def with_window(theme, step, scale=1, extra=None, prepare=True):
    work = Path(tempfile.mkdtemp(prefix="boltty-files-lines-"))
    try:
        env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
        settings = config(theme, extra)
        if scale == 1:
            win = SideWindow(work, APP, settings, fault=FAULT, extra_env=env, keep=KEEP)
        else:
            win = ScaledWindow(
                scale, work, APP, settings, fault=FAULT, extra_env=env, keep=KEEP
            )
        try:
            if prepare:
                until(lambda: win.screen("main-window"), "the window draws", 20)
                make_tree(win.work / "home/HIH/boltty")
                win.send(0, "cd ~/HIH/boltty\n")
                until(
                    lambda: win.cwd(win.pane_of(0)).endswith("/HIH/boltty"),
                    "tab 0 in boltty",
                    10,
                )
                # The tree follows the pane's folder on its next look (up to a second): until then it still lists
                # ~/HIH (the harness's scripts/ only), so wait for the project's own root and its first folder.
                until(
                    lambda: (
                        (win.landmark_lines("files-root").get(0) or {}).get("text")
                        == "~/HIH/boltty"
                        and node_line(win, "crates")
                    ),
                    "the Files tree lists the project (files-root ~/HIH/boltty and its crates folder)",
                    10,
                )
                open_chain(win)
            step(win)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


# ---------------------------------------------------------------- reading the record


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def tree_lines_drawn(win):
    lines = win.landmark_lines("files-tree-node")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def tree_rows(win):
    return [
        c
        for c in win.controls()
        if c.get("kind") == "list-row" and c.get("group") == "files"
    ]


def node_line(win, path):
    return next(
        (line for line in tree_lines_drawn(win) if line.get("path") == path), None
    )


def click_node(win, path):
    line = node_line(win, path)
    if line is None:
        raise Fail(f"no files-tree-node for {path}")
    win.click_box(line["row"])
    win.away()


def open_chain(win):
    for path in OPEN_CHAIN:
        line = node_line(win, path)
        if line is not None and not line.get("open"):
            click_node(win, path)
            wait(lambda p=path: (node_line(win, p) or {}).get("open") is True, 2)
    click_node(win, CHANGED)
    time.sleep(0.6)


def files_style(win):
    return (win.landmark_lines("files-tree-lines").get(0) or {}).get("style")


def side_style(win):
    return (win.landmark_lines("side-tab-lines").get(0) or {}).get("style")


def stored(win):
    try:
        return json.loads(Path(win.config_path).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def set_style(win, name):
    path = Path(win.config_path)
    data = json.loads(path.read_text(encoding="utf-8"))
    data["files_tree_lines"] = name
    path.write_text(json.dumps(data), encoding="utf-8")
    if not wait(lambda: files_style(win) == name, 4):
        raise Fail(
            f"the tree did not draw style {name} within 4 s of the file saying so (drawn: {files_style(win)})"
        )
    time.sleep(0.6)


def nodes(win):
    return tree_lines.nodes_from(win.landmark_lines("files-tree-node"))


def by_path(found, path):
    return next((n for n in found.values() if n.line.get("path") == path), None)


# ---------------------------------------------------------------- the checks


def f1(win):
    wrong = []
    for _ in range(2):
        click_node(win, "assets")
        time.sleep(0.4)
    for key, want in (
        ("l", "quiet"),
        ("l", "trace"),
        ("l", "off"),
        ("l", "graph"),
        ("shift+l", "off"),
        ("l", "graph"),
    ):
        win.key(key)
        if not wait(
            lambda w=want: (
                files_style(win) == w and stored(win).get("files_tree_lines") == w
            ),
            1,
        ):
            wrong.append(
                f"{key}: files style {files_style(win)}, files_tree_lines {stored(win).get('files_tree_lines')!r}, want {want}"
            )
            break
        if side_style(win) != "graph" or "side_tab_lines" in stored(win):
            wrong.append(
                f"{key} in the tree changed the side tabs: style {side_style(win)}, side_tab_lines {stored(win).get('side_tab_lines')!r}"
            )
            break
    rows = win.rows_by_tab()
    row = rows.get(0)
    if drawn(row):
        win.click_box(row["box"])
        win.away()
        win.key("l")
        if (
            not wait(lambda: stored(win).get("side_tab_lines") == "quiet", 1)
            or files_style(win) != "graph"
        ):
            wrong.append(
                f"L in the side tabs: side_tab_lines {stored(win).get('side_tab_lines')!r}, files style {files_style(win)}"
            )
        win.key("shift+l")
        time.sleep(0.5)
    else:
        wrong.append("tab 0's side row is not drawn")
    check("F1", not wrong, "; ".join(wrong))


def f2(win, scale, label):
    found = nodes(win)
    step = 18 * scale
    wrong = []
    for parent, child in itertools.pairwise(OPEN_CHAIN):
        a, b = by_path(found, parent), by_path(found, child)
        if a is None or b is None:
            wrong.append(f"{label}: {parent} or {child} not drawn")
            continue
        diff = b.anchor[0] - a.anchor[0]
        if diff != step:
            wrong.append(
                f"{label}: {child} is {diff} px right of {parent}, want {step:g}"
            )
    note("F2", label, wrong)


def last_inked(image, y, x_from, x_to, bg, full, threshold=0.3):
    last = None
    for x in range(x_from, x_to):
        if tree_lines.ink(tree_lines.at(image, x, y), bg, full) >= threshold:
            last = x
    return last


def f3(win, theme):
    wrong = []
    folder = "crates/boltty/src/main_window"
    for name, cut, kinds in (("graph", 5, (False,)), ("quiet", 2, (True,))):
        set_style(win, name)
        found = nodes(win)
        _, legs = tree_lines.model(found, name, 1)
        image = win.shot(f"ends-{name}")
        look = tree_lines.Look(image, theme, name, 1, [], name)
        parent = by_path(found, folder)
        if parent is None:
            wrong.append(f"{name}: {folder} is not drawn")
            continue
        for leg in legs:
            node = found[leg.node]
            if leg.parent != parent.id or node.folder not in kinds:
                continue
            y = math.floor(leg.mid)
            bg = tree_lines.at(image, math.floor(leg.x + tree_lines.TURN + 1), y - 4)
            full = tree_lines.mix(
                bg,
                look.colour(leg.level),
                look.opacity() * (0.75 if name == "graph" else 0.5),
            )
            # The scan stops short of the anchor: past it, the name's or the chevron's own ink would count as line.
            last = last_inked(
                image,
                y,
                math.floor(leg.x + tree_lines.TURN),
                node.anchor[0] - 1,
                bg,
                full,
            )
            want = node.anchor[0] - cut - 1
            if last is None or abs(last - want) > 1:
                wrong.append(
                    f"{name}: the leg into {node.line.get('path')} ends at column {last}, want {want} ±1 (anchor x {node.anchor[0]} - {cut})"
                )
    check("F3", not wrong, "; ".join(wrong))


def f4(win, theme):
    set_style(win, "graph")
    found = nodes(win)
    guides, _ = tree_lines.model(found, "graph", 1)
    image = win.shot("colours")
    problems = []
    look = tree_lines.Look(image, theme, "graph", 1, problems, "graph")
    wanted = {
        by_path(found, p).id: level
        for level, p in enumerate(OPEN_CHAIN)
        if by_path(found, p)
    }
    for g in guides:
        if g.parent in wanted:
            if g.level != wanted[g.parent]:
                problems.append(
                    f"{g.parent} has level {g.level}, want {wanted[g.parent]}"
                )
            look.guide(g)
    if len(wanted) != len(OPEN_CHAIN):
        problems.append(
            f"only {len(wanted)} of the {len(OPEN_CHAIN)} open folders are drawn"
        )
    check("F4", not problems, "; ".join(problems[:6]))


def f5(win, theme):
    problems = []
    set_style(win, "trace")
    found = nodes(win)
    guides, legs = tree_lines.model(found, "trace", 1)
    target = by_path(found, CHANGED)
    image = win.shot("trace-file")
    problems += tree_lines.draw(
        image, guides, legs, found, theme, "trace", target.id if target else None
    )
    src = "crates/boltty/src"
    click_node(win, src)
    wait(lambda: (node_line(win, src) or {}).get("open") is False, 2)
    time.sleep(0.6)
    found = nodes(win)
    guides, legs = tree_lines.model(found, "trace", 1)
    node = by_path(found, src)
    image = win.shot("trace-closed")
    problems += [
        f"src closed: {p}"
        for p in tree_lines.draw(
            image, guides, legs, found, theme, "trace", node.id if node else None
        )
    ]
    if node is not None:
        look = tree_lines.Look(image, theme, "trace", 1, problems, "src closed")
        tree_box = win.landmark_box("tools-panel", 0)
        if tree_box:
            below_y = node.row[1] + node.row[3]
            box = [
                tree_box[0],
                below_y,
                tree_box[2],
                max(0, tree_box[1] + tree_box[3] - below_y),
            ]
            bg = tree_lines.at(
                image, tree_box[0] + tree_box[2] - 3, tree_box[1] + tree_box[3] - 3
            )
            count = look.chromatic(box, bg)
            if count > 4:
                problems.append(
                    f"src closed: {count} route-coloured pixels below src's row, want at most 4"
                )
    click_node(win, src)
    wait(lambda: (node_line(win, src) or {}).get("open") is True, 2)
    check("F5", not problems, "; ".join(problems[:6]))


def f6(win, theme, label):
    for name in tree_lines.FILES_STYLES:
        set_style(win, name)
        found = nodes(win)
        guides, legs = tree_lines.model(found, "graph" if name == "off" else name, 1)
        target = by_path(found, CHANGED)
        image = win.shot(f"files-{name}-{label}")
        note(
            "F6",
            f"{label} {name}",
            tree_lines.draw(
                image, guides, legs, found, theme, name, target.id if target else None
            ),
        )
    set_style(win, "graph")


def settings_controls(win):
    line = win.screen("settings") or {}
    return line.get("controls", [])


def f7(win):
    wrong = []
    win.key("ctrl+comma")
    if not wait(lambda: settings_controls(win), 2):
        check("F7", False, "Ctrl+, did not open Settings")
        return
    page = next(
        (
            c
            for c in settings_controls(win)
            if c.get("kind") == "list-row" and c.get("label") == "Appearance"
        ),
        None,
    )
    if page:
        win.click_box(page["box"])
        time.sleep(0.8)

    def group(key):
        return [c for c in settings_controls(win) if c.get("group") == f"row:{key}"]

    def segments(key):
        return [
            (c.get("label"), c.get("checked"))
            for c in group(key)
            if c.get("kind") == "segment"
        ]

    def description(key):
        rows = win.landmark_lines("settings-row")
        index = next(
            (i for i, line in rows.items() if line.get("key") == key and drawn(line)),
            None,
        )
        return (
            None
            if index is None
            else (win.landmark_lines("settings-row-description").get(index) or {}).get(
                "text"
            )
        )

    for key, labels, text in (
        ("side_tab_lines", tree_lines.SIDE_STYLE_LABELS, SIDE_DESCRIPTION),
        ("files_tree_lines", tree_lines.FILES_STYLE_LABELS, FILES_DESCRIPTION),
    ):
        want = [(label, label == "Git graph") for label in labels]
        if segments(key) != want:
            wrong.append(f"row:{key} segments {segments(key)}, want {want}")
        if description(key) != text:
            wrong.append(f"row:{key} description {description(key)!r}, want {text!r}")

    def click(key, label):
        # The page is longer than the panel: the row is scrolled into view first.
        control = settings_page.scroll_to(win, lambda: settings_page.find(win, f"row:{key}", label))
        win.click_box(control["box"])
        time.sleep(0.5)

    try:
        click("files_tree_lines", "Quiet")
        if not wait(lambda: stored(win).get("files_tree_lines") == "quiet", 1):
            wrong.append(
                f"Quiet: files_tree_lines {stored(win).get('files_tree_lines')!r}"
            )
        reset = next(
            (
                c
                for c in group("files_tree_lines")
                if c.get("label") == "Reset to default"
            ),
            None,
        )
        if reset is None or reset.get("tooltip") != "Reset to default: Git graph":
            wrong.append(f"the changed files row's reset button: {reset}")
        else:
            win.click_box(reset["box"])
            if not wait(lambda: "files_tree_lines" not in stored(win), 1):
                wrong.append(
                    f"after Reset to default the file still holds files_tree_lines {stored(win).get('files_tree_lines')!r}"
                )
            time.sleep(0.5)
            if ("Git graph", True) not in segments("files_tree_lines") or any(
                c.get("label") == "Reset to default" for c in group("files_tree_lines")
            ):
                wrong.append(
                    f"after the reset: segments {segments('files_tree_lines')}, buttons {[c.get('label') for c in group('files_tree_lines')]}"
                )
        click("side_tab_lines", "Trace")
        click("files_tree_lines", "Off")
        page_reset = next(
            (
                c
                for c in settings_controls(win)
                if c.get("group") == "settings-page"
                and c.get("label") == "Reset page to defaults"
            ),
            None,
        )
        if page_reset is None:
            wrong.append("no 'Reset page to defaults' with two changed rows")
        else:
            win.click_box(page_reset["box"])
            time.sleep(0.6)
            confirm = next(
                (
                    c
                    for c in (win.screen("reset-confirm") or {}).get("controls", [])
                    if c.get("label") == "Reset page"
                ),
                None,
            )
            if confirm is None:
                wrong.append("no 'Reset page' in the reset-confirm screen")
            else:
                win.click_box(confirm["box"])
                if not wait(
                    lambda: (
                        not ({"side_tab_lines", "files_tree_lines"} & set(stored(win)))
                    ),
                    1,
                ):
                    wrong.append(
                        f"after Reset page the file holds {sorted({'side_tab_lines', 'files_tree_lines'} & set(stored(win)))}"
                    )
    except Fail as error:
        wrong.append(str(error))
    win.key("Escape")
    check("F7", not wrong, "; ".join(wrong))


def f8():
    wrong = []
    for key, value, words in (
        ("side_tab_lines", "zigzag", tree_lines.SIDE_STYLES),
        ("files_tree_lines", "cards", tree_lines.FILES_STYLES),
    ):
        said = {}

        def step(win, said=said):
            wait(lambda: win.errors(), 6)
            time.sleep(1)
            said["text"] = win.errors()

        try:
            with_window("dark", step, extra={key: value}, prepare=False)
        except Fail as error:
            said.setdefault("text", str(error))
        text = said.get("text", "")
        missing = [w for w in [key, *words] if w not in text]
        if missing:
            wrong.append(
                f"{key} {value!r}: the error output lacks {missing}: {text.strip()[-200:]!r}"
            )
    check("F8", not wrong, "; ".join(wrong))


def f9(win):
    wrong = []
    set_style(win, "graph")
    button = next(
        (
            c
            for c in win.controls()
            if c.get("kind") == "icon-button" and c.get("label") == "Files line style"
        ),
        None,
    )
    if button is None:
        check("F9", False, "no icon-button 'Files line style'")
        return

    def items():
        screen = win.screen("line-style") or {}
        return [c for c in screen.get("controls", []) if c.get("kind") == "menu-item"]

    win.click_box(button["box"])
    wait(items, 2)
    screen = win.screen("line-style") or {}
    got = [(c.get("label"), c.get("checked"), c.get("detail")) for c in items()]
    want = [
        (label, label == "Git graph", "default" if label == "Git graph" else None)
        for label in tree_lines.FILES_STYLE_LABELS
    ]
    if screen.get("list") != "files" or got != want:
        wrong.append(f"list {screen.get('list')!r}, items {got}, want 'files', {want}")
    win.key("Escape")
    if not wait(lambda: not items(), 1) or files_style(win) != "graph":
        wrong.append(
            f"Escape: menu items {len(items())}, files style {files_style(win)}; want none and graph"
        )
    win.click_box(button["box"])
    wait(items, 2)
    quiet = next((c for c in items() if c.get("label") == "Quiet"), None)
    if quiet is None:
        wrong.append("the reopened menu has no Quiet")
    else:
        win.click_box(quiet["box"])
        win.away()
        if not wait(
            lambda: (
                files_style(win) == "quiet"
                and stored(win).get("files_tree_lines") == "quiet"
            ),
            1,
        ):
            wrong.append(
                f"after Quiet: files style {files_style(win)}, files_tree_lines {stored(win).get('files_tree_lines')!r}"
            )
        if "side_tab_lines" in stored(win) or side_style(win) not in (None, "graph"):
            wrong.append(
                f"after Quiet the side tabs changed: side_tab_lines {stored(win).get('side_tab_lines')!r}, style {side_style(win)}"
            )
        if items():
            wrong.append("the line-style screen is still listed after the pick")
    check("F9", not wrong, "; ".join(wrong))


def dark_window(win):
    theme = tree_lines.graphite("dark")
    for number, step in (
        ("F1", lambda: f1(win)),
        ("F2", lambda: f2(win, 1, "scale 1")),
        ("F3", lambda: f3(win, theme)),
        ("F4", lambda: f4(win, theme)),
        ("F5", lambda: f5(win, theme)),
        ("F6", lambda: f6(win, theme, "dark")),
        ("F7", lambda: f7(win)),
        ("F9", lambda: f9(win)),
    ):
        if chosen(number):
            try:
                step()
            except (
                Fail,
                KeyError,
                IndexError,
                TypeError,
                ValueError,
                AttributeError,
            ) as error:
                if number in ("F2", "F6"):
                    note(number, "dark", [f"stopped: {error!r}"])
                else:
                    check(number, False, f"stopped: {error!r}")


def light_window(win):
    try:
        f6(win, tree_lines.graphite("light"), "light")
    except (Fail, KeyError, IndexError, TypeError, ValueError, AttributeError) as error:
        note("F6", "light", [f"stopped: {error!r}"])


def scaled_window(win):
    try:
        f2(win, 2, "scale 2")
    except (Fail, KeyError, IndexError, TypeError, ValueError, AttributeError) as error:
        note("F2", "scale 2", [f"stopped: {error!r}"])


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT is not None and FAULT not in FAULTS:
        print(f"unknown fault {FAULT!r}; known: {sorted(FAULTS)}")
        return 2
    runs = [("dark", dark_window, 1)]
    if chosen("F6"):
        runs.append(("light", light_window, 1))
    if chosen("F2"):
        runs.append(("dark", scaled_window, 2))
    for theme, step, scale in runs:
        try:
            with_window(theme, step, scale)
        except Fail as error:
            for number in NAMES:
                if number in ("F2", "F6"):
                    note(
                        number,
                        f"{theme} scale {scale}",
                        [f"the window failed: {error}"],
                    )
                elif number != "F8":
                    check(number, False, f"the window failed: {error}")
    if chosen("F8"):
        f8()
    for number in ("F2", "F6"):
        if chosen(number):
            # Each window that ran the check noted its problems (none, when all was right); no note means it never ran.
            problems = pending.get(number, ["not run"])
            check(number, not problems, "; ".join(problems[:6]))
    wanted = [n for n in NAMES if chosen(n)]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
