#!/usr/bin/env python3
"""Gate for grouping per project (editor-plan.md 13.2, step J): projects keyed by their work tree's path, each
holding its terminals, editor tabs, Files root and agents, a switcher, folded groups with their counts, a tab that
follows its pane's `cd` (Y83 A), and grouping off giving one list.

Usage: gate_projects.py [--app PATH] [--only J1|J2|...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, config {tab_style vertical, tab_groups project (J5: none), tools_panel
on}. In ~/HIH the gate makes git repositories work/app, forks/app and tools (each with README and src/), a worktree
of tools at wt (`git worktree add ../wt`, so it belongs to the project tools), and a plain folder plain. Tabs are opened with Ctrl+Shift+T and moved with
`cd` typed through the owner API; a tab is focused by setting the workspace's active index (owner workspace_set, on a connection that names
the window's client id, so it moves this window's view).
The core part is crates/boltty-state/tests/project_gate.rs (cargo test, run by this gate; its comment holds the
contract of boltty_state::project).

Record contract (to go into scripts/window-chrome/RECORD.md):
  side-tab-group   (today's group header) gains the fields "project" (the project's label, "Other" outside any),
                   "folded" (bool), "terminals" and "editors" (the project's tab and editor tab counts) and
                   "needs_you" (how many of its panes need you). Written for every project, folded or not.
  side-tab-row     (today's) is drawn only for the active project's tabs (and for every tab with grouping off);
                   rows of folded projects are written with box [0,0,0,0]. An editor tab of the active project gets a
                   row too, 32 high, with "kind": "editor" and "text" its file name.
  project switcher a "button" control in group "project-switcher" in the title bar, labelled with the active
                   project's label; absent with grouping off. Ctrl+Alt+P or a click opens the popover screen
                   "project-switcher": a "field" (the filter) and one "menu-item" per project, labelled with its
                   label, in group order; landmark "project-switcher-row" (index in that order) with fields
                   "project", "tabs", "needs_you" and "detail" (the words at the row's right end: the tab count,
                   followed by " \u00b7 N needs you" for one and " \u00b7 N need you" for more). Choosing a project
                   focuses its last-focused tab.
  files-root       landmark on the tools panel's Files tab, "text" the tree's root as shown (~/...): the active
                   project's top folder, or with grouping off (or in Other) the focused pane's folder.
  editor-tab       (W's) only the active project's files' tabs are drawn; others are written with box [0,0,0,0].

Group order is today's: projects in the order of their first tab, Other last.

Expected results, fixed before the run (seconds are the longest wait):
  J1 found       core: project_gate.rs. window: tabs 0 (~/HIH), 1 (cd work/app), 2 (cd forks/app), 3 (cd tools),
                 4 (cd wt), 5 (cd plain): within 5 s the side-tab-group projects are exactly ["work/app",
                 "forks/app", "tools", "Other"] in that order, one header each: the worktree wt is under
                 tools (Marc, Y123 A).
  J2 belongs     J1's window, tab 3 focused, its shell in tools/src: within 3 s files-root's text is "~/HIH/tools".
                 Headers clicked where they differ from "tools open, every other project folded" (each within 2 s):
                 the workspace's active index is still 3, every folded header has needs_you 0, and the drawn
                 side-tab-rows are exactly tabs 3's and 4's. A click on Other's header: within 2 s Other has folded
                 false, the drawn rows are exactly tabs 0, 3, 4 and 5, and the active index is still 3 (a header folds in place
                 and never switches project). README clicked in Files opens an editor whose editor-tab "README" is
                 drawn. Tab 1 focused: within 3 s files-root is "~/HIH/work/app" and the README tab is not drawn (box
                 [0,0,0,0] or absent). Tab 3 focused again: it is drawn again.
  J3 switch      J1's window plus tab 6 (cd work/app/src): tab 6 focused, then tab 3. Ctrl+Alt+P: within 2 s the
                 screen project-switcher lists menu-items exactly ["work/app", "forks/app", "tools", "Other"];
                 a click on "work/app" makes the workspace's active index 6 (the project's last-focused tab, not its
                 first) within 2 s, and the switcher button's label is "work/app". Choosing a project in the
                 switcher opens its header (Marc, 2026-11-30, Y110 A): work/app is folded by a click on its header
                 before Ctrl+Alt+P (when it is open), every header's folded is noted, and after the click on the
                 item work/app has folded false within 2 s while every other header's folded is as noted.
  J4 folded      J1's window, tab 3 focused, Other folded by a click on its header when it is open: within 2 s
                 side-tab-group Other has folded true, terminals 2, editors 0, needs_you 0, and the active index is
                 still 3. `printf '\\a'` in tab 5 (Other): within 3 s Other's needs_you is 1, Other is still folded and
                 tab 5's side-tab-row is drawn (a folded project still lists the tabs that need you), and with the
                 switcher open its project-switcher-row for Other has needs_you 1.

Folding follows the side tabs hierarchy design Marc approved on 2026-11-29 (mockups/side-tabs-hierarchy.html, gate
scripts/side-tabs/gate_hierarchy_side.py): a header folds or opens its project in place, any number can be open, and
a tab change folds or opens nothing. How a project met for the first time is folded is the builder's choice, so the
gate sets the folds it checks by clicking headers.
  J5 off         a window with tab_groups none, tabs 0 (~/HIH), 1 (cd work/app), 2 (cd tools/src), tab 2 focused:
                 no side-tab-group is drawn, every tab's side-tab-row is drawn, no project-switcher button, Ctrl+Alt+P
                 opens no project-switcher screen within 1 s, and files-root is "~/HIH/tools/src".
  J6 escaped     a repository folder named "esc" + ESC + BEL + U+202E + "-repo", a tab in it: its side-tab-group
                 project and its switcher menu-item label each hold exactly 3 U+FFFD and no character below U+0020.
  J7 follows-cd  J1's window: `cd ~/HIH/tools` in tab 1: within 3 s tab 1's side-tab-row has group "tools" and
                 side-tab-group tools has terminals 3, and work/app counts only the tabs still in it (tab 6, opened
                 by J3; none when J7 runs alone).
  J8 needs-plural  J1's window, tab 3 focused: `printf '\\a'` in tab 5 (Other), then Ctrl+Alt+P: Other's
                 project-switcher-row detail is "2 \u00b7 1 needs you"; Esc, the same bell in tab 0 (Other), Ctrl+Alt+P:
                 "2 \u00b7 2 need you".

Prints one "PASS Jn name" or "FAIL Jn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail exactly its check:
  group-by-name J1   tree-ignores-project J2   header-switches-project J2   switch-first-tab J3
  switcher-keeps-fold J3   folded-hides-needs J4   off-still-filters J5   label-raw J6   tab-stuck-in-group J7
  switcher-needs-singular J8
"""

import os
import re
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
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"
GROUPS = ["work/app", "forks/app", "tools", "Other"]
WEIRD = "esc\x1b\x07\u202e-repo"
GIT_ENV = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Fixture Author",
    "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
    "GIT_COMMITTER_NAME": "Fixture Author",
    "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
}

NAMES = {
    "J1": "found",
    "J2": "belongs",
    "J3": "switch",
    "J4": "folded",
    "J5": "off",
    "J6": "escaped",
    "J7": "follows-cd",
    "J8": "needs-plural",
}
FAULTS = {
    "group-by-name": "J1",
    "tree-ignores-project": "J2",
    "header-switches-project": "J2",
    "switch-first-tab": "J3",
    "switcher-keeps-fold": "J3",
    "folded-hides-needs": "J4",
    "off-still-filters": "J5",
    "label-raw": "J6",
    "tab-stuck-in-group": "J7",
    "switcher-needs-singular": "J8",
}
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wait(test, seconds, step=0.15):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def git(folder, *args):
    subprocess.run(["git", *args], cwd=folder, env={**os.environ, **GIT_ENV}, check=True, capture_output=True)


def make_repo(folder):
    (folder / "src").mkdir(parents=True, exist_ok=True)
    (folder / "README").write_text("readme\n")
    (folder / "src/main.txt").write_text("main\n")
    git(folder, "init", "-q")
    git(folder, "add", "-A")
    git(folder, "commit", "-q", "-m", "start")


def make_projects(hih):
    for relative in ("work/app", "forks/app", "tools"):
        make_repo(hih / relative)
    git(hih / "tools", "worktree", "add", "-q", "../wt")
    (hih / "plain").mkdir(exist_ok=True)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def headers(win):
    """The side-tab-group lines drawn now, in index order."""
    lines = win.landmark_lines("side-tab-group")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def header(win, project):
    return next((h for h in headers(win) if h.get("project") == project), None)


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
    win.owner.call(3, "workspace_set", revision=space["revision"], groups=space["groups"], active=index)
    until(lambda: win.workspace()["active"] == index, f"tab {index} active", 5)
    time.sleep(0.6)


def set_fold(win, project, folded):
    """Clicks `project`'s header when its fold state is not `folded`; returns why it failed, or None."""
    line = header(win, project)
    if line is None:
        return f"no {project} header"
    if line.get("folded") is folded:
        return None
    win.click_box(line["box"])
    if not wait(lambda: (header(win, project) or {}).get("folded") is folded, 2):
        return f"{project} header {header(win, project)} after a click, want folded {folded}"
    return None


def drawn_rows(win):
    """The workspace indexes of the terminal tabs whose side-tab-row is drawn."""
    return sorted(tab for tab, line in win.rows_by_tab().items() if drawn(line) and line.get("kind") != "editor")


def files_root(win):
    return (win.landmark_lines("files-root").get(0) or {}).get("text")


def switcher_items(win):
    screen = win.screen("project-switcher") or {}
    return [c["label"] for c in screen.get("controls", []) if c.get("kind") == "menu-item"]


def switcher_button(win):
    return next((c for c in win.controls() if c.get("group") == "project-switcher" and c.get("kind") == "button"), None)


def config(groups):
    return {"tab_style": "vertical", "tab_groups": groups, "tools_panel": "on"}


def window(groups, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-projects-"))
    try:
        win = SideWindow(work, APP, config(groups), fault=FAULT,
                         extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}, keep=KEEP)
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            hih = win.work / "home/HIH"
            make_projects(hih)
            step(win, hih)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def back_at_prompt(win, pane, command):
    """Whether `command` has ended in `pane`, the active tab's, and the window shows its prompt again."""
    blocks = win.owner.call(1, "list_blocks", tab_id=pane, after=None, limit=64).get("blocks", [])
    ended = any((b.get("command") or "").strip() == command and b.get("exit_code") == 0 for b in blocks)
    line = win.landmark_lines("command-input").get(0) or {}
    return ended and line.get("takes_keys") is True and line.get("aside") is None


def open_tabs(win, folders):
    """Opens one tab per folder (relative to ~/HIH) after tab 0, each cd'd there; returns their indexes. Each tab's
    prompt is back before the next tab opens: a command that ends in a tab out of sight makes that tab need you."""
    indexes = []
    for folder in folders:
        index = win.new_tab()
        win.send(index, f"cd ~/HIH/{folder}\n")
        pane = win.pane_of(index)
        until(lambda p=pane, f=folder: win.cwd(p).endswith("/HIH/" + f), f"tab {index} in {folder}", 10)
        until(lambda p=pane, f=folder: back_at_prompt(win, p, f"cd ~/HIH/{f}"), f"tab {index}'s prompt after cd", 10)
        # Long enough for the window to have told the server that it showed the prompt.
        time.sleep(0.4)
        indexes.append(index)
    return indexes


# ---------------------------------------------------------------- core


def core_j1():
    ran = subprocess.run(
        ["flock", LOCK, "cargo", "test", "--release", "-q", "-p", "boltty-state", "--test", "project_gate", "-j", "4"],
        cwd=REPO, env={**os.environ, "CARGO_TARGET_DIR": str(TARGET)}, capture_output=True, text=True,
    )
    output = ran.stdout + ran.stderr
    if ran.returncode == 0 and "test result: ok. 1 passed" in output:
        return True, ""
    panic = re.search(r"panicked at [^\n]*\n(.*)", output)
    first = next((line for line in output.splitlines() if line.startswith("error")), output.strip()[-200:])
    return False, "core: " + (panic.group(1).strip() if panic else first)[:300]


# ---------------------------------------------------------------- the main window's checks


def main_window(win, hih):
    open_tabs(win, ["work/app", "forks/app", "tools", "wt", "plain"])
    if "J1" in chosen():
        ok = wait(lambda: [h.get("project") for h in headers(win)] == GROUPS, 5)
        core_ok, core_why = core_j1()
        check("J1", ok and core_ok, "; ".join(w for w in (
            "" if ok else f"window: headers {[h.get('project') for h in headers(win)]}, want {GROUPS}", core_why) if w))
    if "J2" in chosen():
        j2(win)
    if "J4" in chosen():
        j4(win)
    if "J3" in chosen():
        j3(win)
    if "J7" in chosen():
        j7(win)


def j2(win):
    wrong = []
    focus_tab(win, 3)
    win.send(3, "cd src\n")
    if not wait(lambda: files_root(win) == "~/HIH/tools", 3):
        wrong.append(f"files-root {files_root(win)!r} with tools active, want '~/HIH/tools'")
    for project in GROUPS:
        why = set_fold(win, project, project != "tools")
        if why:
            wrong.append(why)
    time.sleep(0.6)
    if win.workspace()["active"] != 3:
        wrong.append(f"active tab {win.workspace()['active']} after header clicks, want 3")
    waiting = {h.get("project"): h.get("needs_you") for h in headers(win) if h.get("folded") and h.get("needs_you")}
    if waiting:
        wrong.append(f"folded headers with tabs that need you: {waiting}, want none")
    if drawn_rows(win) != [3, 4]:
        wrong.append(f"drawn rows for tabs {drawn_rows(win)} with only tools open, want [3, 4]")
    why = set_fold(win, "Other", False)
    if why:
        wrong.append(why)
    elif not wait(lambda: drawn_rows(win) == [0, 3, 4, 5], 2):
        wrong.append(f"drawn rows for tabs {drawn_rows(win)} with tools and Other open, want [0, 3, 4, 5]")
    if win.workspace()["active"] != 3:
        wrong.append(f"active tab {win.workspace()['active']} after opening Other's header, want 3")
    row = wait(lambda: next((c for c in win.controls() if c.get("label") == "README" and c.get("kind") == "list-row"
                             and c.get("group") != "side-tabs"), None), 6)
    if row is None:
        wrong.append("no README row in Files")
    else:
        win.click_box(row["box"])

        def readme_tab():
            return next((line for line in win.landmark_lines("editor-tab").values()
                         if line.get("text") == "README" and drawn(line)), None)

        if not wait(readme_tab, 4):
            wrong.append("README's editor tab not drawn with tools active")
        focus_tab(win, 1)
        if not wait(lambda: files_root(win) == "~/HIH/work/app", 3):
            wrong.append(f"files-root {files_root(win)!r} with work/app active, want '~/HIH/work/app'")
        if readme_tab():
            wrong.append("README's editor tab drawn with work/app active")
        focus_tab(win, 3)
        if not wait(readme_tab, 3):
            wrong.append("README's editor tab not drawn again with tools active")
    check("J2", not wrong, "; ".join(wrong))


def j3(win):
    wrong = []
    six = open_tabs(win, ["work/app/src"])[0]
    focus_tab(win, six)
    focus_tab(win, 3)
    why = set_fold(win, "work/app", True)
    if why:
        wrong.append(why)
    before = {h.get("project"): h.get("folded") for h in headers(win)}
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+alt+p")
    if not wait(lambda: switcher_items(win) == GROUPS, 2):
        wrong.append(f"switcher items {switcher_items(win)}, want {GROUPS}")
    item = next((c for c in (win.screen("project-switcher") or {}).get("controls", [])
                 if c.get("label") == "work/app"), None)
    if item is None:
        check("J3", False, "; ".join(wrong + ["no work/app item to click"]))
        return
    win.click_box(item["box"])
    if not wait(lambda: win.workspace()["active"] == six, 2):
        wrong.append(f"active tab {win.workspace()['active']}, want {six} (work/app's last-focused)")
    if not wait(lambda: (header(win, "work/app") or {}).get("folded") is False, 2):
        wrong.append(f"work/app header {header(win, 'work/app')} after choosing it in the switcher, want folded false")
    after = {h.get("project"): h.get("folded") for h in headers(win)}
    changed = {p: (before.get(p), after.get(p)) for p in set(before) | set(after)
               if p != "work/app" and before.get(p) != after.get(p)}
    if changed:
        wrong.append(f"other headers' folded changed by the switcher (before, after): {changed}, want none")
    time.sleep(0.6)
    button = switcher_button(win)
    if not button or button.get("label") != "work/app":
        wrong.append(f"switcher button {button}, want label 'work/app'")
    check("J3", not wrong, "; ".join(wrong))


def j4(win):
    wrong = []
    focus_tab(win, 3)
    wait(lambda: header(win, "Other"), 3)
    why = set_fold(win, "Other", True)
    if why:
        wrong.append(why)
    other = header(win, "Other")
    want = {"folded": True, "terminals": 2, "editors": 0, "needs_you": 0}
    got = {k: (other or {}).get(k) for k in want}
    if got != want:
        wrong.append(f"Other header {got}, want {want}")
    if win.workspace()["active"] != 3:
        wrong.append(f"active tab {win.workspace()['active']} after folding Other, want 3")
    win.send(5, "printf '\\a'\n")

    def rang():
        other = header(win, "Other") or {}
        return other.get("needs_you") == 1 and other.get("folded") is True and 5 in drawn_rows(win)

    if not wait(rang, 3):
        wrong.append(f"after a bell in tab 5: Other header {header(win, 'Other')}, drawn rows {drawn_rows(win)}; "
                     "want needs_you 1, folded true and tab 5's row drawn")
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+alt+p")
    rows = wait(lambda: {line.get("project"): line for line in win.landmark_lines("project-switcher-row").values()
                         if drawn(line)}, 2) or {}
    if (rows.get("Other") or {}).get("needs_you") != 1:
        wrong.append(f"switcher row Other {rows.get('Other')}, want needs_you 1")
    win.key("Escape")
    check("J4", not wrong, "; ".join(wrong))


def j7(win):
    wrong = []
    win.send(1, "cd ~/HIH/tools\n")

    def moved():
        row = win.rows_by_tab().get(1) or {}
        tools = header(win, "tools") or {}
        return row.get("group") == "tools" and tools.get("terminals") == 3

    if not wait(moved, 3):
        wrong.append(f"tab 1 row {win.rows_by_tab().get(1)}, tools header {header(win, 'tools')}; want group tools, "
                     "terminals 3")
    # work/app keeps only the tabs still in it: tab 6 when J3 ran (it opened one there), else none.
    remaining = 1 if "J3" in chosen() else 0
    work = header(win, "work/app")
    counted = (work or {}).get("terminals", 0)
    if counted != remaining:
        wrong.append(f"work/app header counts {counted} terminals, want {remaining}")
    check("J7", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- the other windows


def off_window(win, hih):
    open_tabs(win, ["work/app", "tools/src"])
    focus_tab(win, 2)
    wrong = []
    time.sleep(1)
    if headers(win):
        wrong.append(f"group headers drawn: {[h.get('project') or h.get('text') for h in headers(win)]}")
    rows = {tab for tab, line in win.rows_by_tab().items() if drawn(line)}
    if rows != {0, 1, 2}:
        wrong.append(f"rows drawn for tabs {sorted(rows)}, want [0, 1, 2]")
    if switcher_button(win):
        wrong.append("a project switcher button shows")
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+alt+p")
    time.sleep(1)
    if win.screen("project-switcher") and (win.screen("project-switcher") or {}).get("controls"):
        wrong.append("Ctrl+Alt+P opened a project switcher")
    if files_root(win) != "~/HIH/tools/src":
        wrong.append(f"files-root {files_root(win)!r}, want '~/HIH/tools/src'")
    check("J5", not wrong, "; ".join(wrong))


def weird_window(win, hih):
    make_repo(hih / WEIRD)
    index = win.new_tab()
    win.send(index, "cd ~/HIH/esc*-repo\n")
    wrong = []

    def weird_header():
        return next((h for h in headers(win) if "-repo" in (h.get("project") or "")), None)

    found = wait(weird_header, 5)
    if not found:
        check("J6", False, f"no header for the weird repository: {[h.get('project') for h in headers(win)]}")
        return

    def bad(text):
        return text.count("\ufffd") != 3 or any(ord(c) < 0x20 for c in text)

    if bad(found.get("project", "")):
        wrong.append(f"header project {found.get('project')!r}: want 3 U+FFFD and no control character")
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+alt+p")
    label = wait(lambda: next((item for item in switcher_items(win) if "-repo" in item), None), 2)
    if label is None or bad(label):
        wrong.append(f"switcher label {label!r}: want 3 U+FFFD and no control character")
    check("J6", not wrong, "; ".join(wrong))


def plural_window(win, hih):
    """One tab, then two, of one project need you: the switcher's row words them as singular, then plural."""
    open_tabs(win, ["work/app", "forks/app", "tools", "wt", "plain"])
    focus_tab(win, 3)
    wrong = []

    def row():
        return next((line for line in win.landmark_lines("project-switcher-row").values()
                     if drawn(line) and line.get("project") == "Other"), {})

    for tab, want in ((5, "2 \u00b7 1 needs you"), (0, "2 \u00b7 2 need you")):
        win.send(tab, "printf '\\a'\n")
        time.sleep(1.5)
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+alt+p")
        if not wait(lambda w=want: row().get("detail") == w, 3):
            wrong.append(f"switcher row Other after the bell in tab {tab}: detail {row().get('detail')!r}, "
                         f"needs_you {row().get('needs_you')}; want {want!r}")
        win.key("Escape")
        time.sleep(0.8)
    check("J8", not wrong, "; ".join(wrong))


def chosen():
    return [ONLY] if ONLY else list(NAMES)


def guarded(numbers, run):
    try:
        run()
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        for number in numbers:
            check(number, False, f"stopped: {error}")


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    main_checks = [n for n in ("J1", "J2", "J3", "J4", "J7") if n in chosen()]
    if main_checks:
        guarded(main_checks, lambda: window("project", main_window))
    if "J5" in chosen():
        guarded(["J5"], lambda: window("none", off_window))
    if "J6" in chosen():
        guarded(["J6"], lambda: window("project", weird_window))
    if "J8" in chosen():
        guarded(["J8"], lambda: window("project", plural_window))
    for number in chosen():
        check(number, False, "not run")
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
