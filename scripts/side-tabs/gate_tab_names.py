#!/usr/bin/env python3
"""Gates N1 to N12: renaming tabs (mockups/pane-diff-and-rename.html, "Rules: renaming tabs"; Y114 A, Y115 A).

Usage: gate_tab_names.py [--app PATH] [--only N1,N2,...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, side tabs grouped per project, tools panel off. ~/HIH/repo and
~/HIH/other are git repositories on branch main. Tab 0 is cd'd to ~/HIH/repo, tab 1 to ~/HIH/other. Each shell keeps
only Boltty's own prompt hooks in PROMPT_COMMAND, so a title the gate sets with OSC 0 stays until the next one.

Record contract (to go into scripts/window-chrome/RECORD.md):
  side-tab-row        gains "named" (true while the tab has a saved name), "auto_title" (the automatic title, escaped
                      as every drawn title is: C0, DEL, C1 and bidi embeddings, overrides and isolates as U+FFFD),
                      "title_box" (the title text's box, where two clicks start a rename) and "tooltip" (the row's
                      tooltip text, "" when it has none). "text" is the title drawn (the name when named) and "sub" the
                      second line's text.
  tab-rename-field    (index 0) the rename field's box while it shows, with "text" (the field's text) and
                      "selected" (true while all of it is selected); absent otherwise.
  menus               the side row's right-click menu and the palette are popover screens whose controls include a
                      menu-item "Rename tab" and, on a named tab only, "Use automatic name".
  switcher-row        one per row of the Ctrl+Tab switcher while it shows (index in its order): "tab" (the tab's
                      workspace index) and "text" (the tab's title as drawn there); absent otherwise.
  palette-row         one per row of the palette's list while it shows (index in list order): "text" (the row's
                      title as drawn) and "tab" (the workspace index for a row that goes to a tab, null for others).
  keyboard            a single click on a side row gives that row the keyboard; F2 then starts a rename. F2 in a pane
                      goes to the program. Ctrl+Shift+R starts a rename of the active tab wherever the keyboard is.
  API                 owner v3 "tab_rename" {tab_id: a pane id, name: string or null} names the window tab that holds
                      that pane, with the field's rules, and replies {"name": the saved name or null}; "" and null
                      clear it; an unknown pane is not_found. workspace_get's groups carry "name" (null while
                      automatic). The agent API (v4) has no tab_rename.

What is saved, the same from the field and the API: control characters (C0, DEL, C1) and the bidi embeddings,
overrides, isolates and marks (U+202A-202E, U+2066-2069, U+200E, U+200F, U+061C) are dropped, spaces at both ends are
cut, then at most 64 characters (Unicode scalar values) are kept. An empty result, or one equal to the automatic
title, clears the name.

Expected results, fixed before the run (a rename shows within 1 s):
  N1 start      (a) two clicks within 0.3 s on tab 0's title_box: the field shows with text = the row's text and
                selected true; Esc closes it. (b) a click on tab 1's title, then tab 0's within 0.3 s: no field, tab 0
                active. (c) press on tab 0's title, move 30 px down, release: no field. (d) top tabs (second window):
                two clicks on the title-bar tab open the field. (e) right-click on tab 0's row: a menu-item "Rename
                tab" and no "Use automatic name"; choosing it opens the field. (f) palette (Ctrl+Shift+P), "Rename tab",
                Enter: the field. (g) a single click on tab 0's row, F2: the field. With `cat -v` running in tab 0's
                pane and the pane holding the keyboard, F2: no field, and the pane shows ^[OQ. (h) Ctrl+Shift+R there:
                the field, and the pane shows nothing new.
  N2 field      tab 0, Ctrl+Shift+R, "abc", Enter: the row's text "abc", named true; cat -v never shows "abc"; then
                "x" typed shows in the pane. Ctrl+Shift+R, "zzz", Esc: still "abc". Tab 1: field opened, a click in the
                pane with nothing typed: named false; field opened, "moved" typed, a click in the pane: "moved".
  N3 rules      field: "  Build  " -> "Build"; pasted "x\\x1by\\tz\\n" -> "xyz"; 70 "a" -> 64 "a"; 70 "e-acute" -> 64;
                emptied -> named false and the text the auto title; the auto title typed -> named false.
                API: "  Build  " -> "Build"; "x\\x1by\\tz\\n" -> "xyz"; "a\\u0085b" -> "ab"; "\\u202eabc\\u200e" ->
                "abc"; 100 "a" -> 64; 70 "e-acute" -> 64; "" -> null; null -> null (each the reply and the group).
  N4 kept       tab 0 named "Build"; OSC 0 "osc-one": text "Build", auto_title "osc-one", sub "osc-one"; cd ~/HIH/other
                (then OSC 0 "osc-two"): still "Build", auto_title "osc-two". Tab 1 unnamed: OSC 0 "osc-three" makes its
                text "osc-three".
  N5 second     named "Build" (branch the header's): sub = auto_title. With tab_groups none (third window): sub is the
                branch "main" and tooltip "Automatic title: osc-one".
  N6 everywhere named "Build": the window's _NET_WM_NAME contains "Build"; in the side filter "Build" and "osc-one"
                each keep tab 0's row drawn and "nomatch" hides it; with top tabs the title-bar tab is labelled "Build";
                from tab 1, Ctrl held and Tab: the switcher-row of tab 0 reads "Build"; the palette with "Build"
                typed: a palette-row of tab 0 reads "Go to Build" (its tab rows are drawn "Go to <title>").
  N7 restore    named "Build", then moved (tab_move) to a second window on the same server: that window draws a row
                with text "Build" within 2 s (a window shows only its own tabs); moved back to the first window, the
                first window closed and the server stopped, a new window on the same folders (restore_layout on)
                draws the named tab's restored row with text "Build" within 10 s, and workspace_get's group says "Build".
  N8 API        tab_rename replies {"name": "Build"}; the window shows it within 1 s; "" and null clear (named false
                within 1 s); an unknown pane is not_found; the agent API's tab_rename is refused.
  N9 attack     API "\\u202eabc" saved "abc"; OSC 0 "a\\u202eb\\x07c" (BEL ends OSC, so "a\\u202eb"): auto_title
                "a\\ufffdb"; no record line written after it holds ESC, BEL or U+202E, and _NET_WM_NAME has none.
  N10 panes     tab 0 split (Ctrl+Shift+D), named "Build": both pane rows' titles (the labels of the side-panes
                list-row controls drawn at tab 0's side-pane-row landmarks) stay their automatic titles
                (neither "Build").
  N11 hidden    the active tab 0's row not drawn, Ctrl+Shift+R: within 1 s the rename field is drawn; "Hidden"
                typed shows in it; Enter names tab 0 "Hidden" (workspace_get) and tab 1 stays unnamed. Made twice:
                with tab 0's project header folded (a click on it), and with the side filter holding "nomatch".
  N12 folded    the side column folded to its rail of icons (no "Filter tabs" field, the side-tabs landmark under
                120 px wide), once by the title bar's "Side tabs" button and once by a window 640 px wide (Y27: the
                column gives way): Ctrl+Shift+R with the pane holding the keyboard, F2 after a click on tab 0's row,
                and the row's menu "Rename tab" each open no rename field within 1 s, make the notice read "Side
                tabs are too narrow to rename here; widen them." within 1 s, and name no tab; after Ctrl+Shift+R,
                "4242" typed ends tab 0's shell line (Y155 A).

Prints one "PASS Nn name" or "FAIL Nn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail exactly its check:
  rename-on-cross-click N1   field-keys-to-pane N2   no-trim N3   osc-overwrites-name N4   second-line-branch N5
  window-title-auto N6       api-no-clear N8         raw-bidi-name N9     rename-names-panes N10
  rename-row-not-drawn N11   rename-folded-opens-field N12   restored-window-not-reclaimed N7   tab-name-lost-on-move N7
"""

import base64
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from boltty_gate_app import window_servers
from chrome_harness import Conn, Fail, until
from side_window import SideWindow, git

ARGS = sys.argv[1:]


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


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
BIDI = "\u202e"
HOOKS = "PROMPT_COMMAND=(__boltty_precmd __boltty_prompt)"

NAMES = {
    "N1": "start",
    "N2": "field",
    "N3": "rules",
    "N4": "kept",
    "N5": "second",
    "N6": "everywhere",
    "N7": "restore",
    "N8": "api",
    "N9": "attack",
    "N10": "panes",
    "N11": "hidden-row",
    "N12": "folded-column",
}
FAULTS = {
    "rename-on-cross-click": "N1",
    "field-keys-to-pane": "N2",
    "no-trim": "N3",
    "osc-overwrites-name": "N4",
    "second-line-branch": "N5",
    "window-title-auto": "N6",
    "restored-window-not-reclaimed": "N7",
    "tab-name-lost-on-move": "N7",
    "api-no-clear": "N8",
    "raw-bidi-name": "N9",
    "rename-names-panes": "N10",
    "rename-row-not-drawn": "N11",
    "rename-folded-opens-field": "N12",
}
results = {}
# What each check found wrong so far, across the windows it runs in; reported once by report().
found = {number: [] for number in NAMES}
ran = set()


# How long a closed window's server may take to exit before the gate gives up on the run (not a result).
SERVER_GONE_SECONDS = 60.0


class Harness(Exception):
    """The gate could not set up a check: reported as HARNESS, never as a pass or a product failure."""


def check(number, passed, why=""):
    """Records the outcome of one part of a check: a failure is kept, and report() prints one line per check."""
    ran.add(number)
    if not passed:
        found[number].append(why)


def report(number):
    if number in results:
        return
    results[number] = number in ran and not found[number]
    if results[number]:
        print(f"PASS {number} {NAMES[number]}", flush=True)
    else:
        print(
            f"FAIL {number} {NAMES[number]}: {'; '.join(found[number]) or 'not run'}",
            flush=True,
        )


def chosen():
    return [n for n in NAMES if not ONLY or n in ONLY]


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


# ---------------------------------------------------------------- the window


def config(style="vertical", groups="project", restore=False):
    return {
        "tab_style": style,
        "tab_groups": groups,
        "tools_panel": "off",
        "command_input": "classic",
        "restore_layout": restore,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
    }


def make_repos(hih):
    for name in ("repo", "other"):
        folder = hih / name
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "README").write_text(f"{name}\n")
        git(folder, "init", "-q", "-b", "main")
        git(folder, "add", "-A")
        git(folder, "commit", "-q", "-m", "start")


class Names:
    """One window with tab 0 in ~/HIH/repo and tab 1 in ~/HIH/other."""

    def __init__(self, settings, work=None, fresh=True, trace=None):
        """`trace`, when given, is the window's frame trace file: a window started again in the same work folder
        needs one of its own, since the trace is created new and the first window's file is still there."""
        self.own_work = work is None
        self.work = work or Path(tempfile.mkdtemp(prefix="boltty-names-"))
        env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
        if trace:
            env["BOLTTY_FRAME_TRACE"] = str(trace)
        self.win = SideWindow(
            self.work, APP, settings, fault=FAULT, extra_env=env, keep=KEEP
        )
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.hih = self.win.work / "home/HIH"
        if fresh:
            make_repos(self.hih)
            self.cd(0, "repo")
            index = self.win.new_tab()
            self.cd(index, "other")
            self.focus(0)
        self.unfold_all()

    def unfold_all(self, seconds=5.0):
        """Opens every folded project header until every tab's row is drawn, for up to `seconds`: a project met for
        the first time may start folded, and its header may only appear with the window's next status look (about
        once a second) after a tab changed folder."""
        deadline = time.monotonic() + seconds
        while True:
            lines = self.win.landmark_lines("side-tab-group")
            folded = [
                line
                for line in lines.values()
                if drawn(line) and line.get("folded") is True
            ]
            if folded:
                self.win.click_box(folded[0]["box"])
                time.sleep(0.4)
                continue
            tabs = len(self.win.workspace()["groups"])
            rows = self.win.rows_by_tab()
            if time.monotonic() >= deadline:
                return
            if all(drawn(rows.get(tab)) for tab in range(tabs)):
                # A tab can still move from Other to a project of its own (folded) on the next status look, about
                # a second later: only rows that stay drawn that long count.
                time.sleep(1.5)
                rows = self.win.rows_by_tab()
                lines = self.win.landmark_lines("side-tab-group")
                still_folded = any(
                    drawn(line) and line.get("folded") is True
                    for line in lines.values()
                )
                if not still_folded and all(
                    drawn(rows.get(tab)) for tab in range(tabs)
                ):
                    return
                continue
            time.sleep(0.2)

    def close(self, remove=True):
        """Closes the window and its server and waits, up to SERVER_GONE_SECONDS, until every server on the
        window's socket has exited, so a window started again in the same folder never reaches a dying one. A
        server still running then raises Harness."""
        sock = self.win.work / "window.sock"
        servers = set(window_servers(sock))
        if self.win.server:
            servers.add(self.win.server)
        try:
            self.win.close()
        finally:
            if remove and self.own_work and not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)
        if not wait(
            lambda: not any(Path(f"/proc/{pid}").exists() for pid in servers),
            SERVER_GONE_SECONDS,
            0.2,
        ):
            left = sorted(pid for pid in servers if Path(f"/proc/{pid}").exists())
            raise Harness(
                f"the server {left} was still running {SERVER_GONE_SECONDS:g} s after the window closed"
            )

    # shells

    def cd(self, tab, folder):
        self.win.send(tab, f"cd ~/HIH/{folder}; {HOOKS}; clear\n")
        pane = self.win.pane_of(tab)
        until(
            lambda: self.win.cwd(pane).endswith(f"/HIH/{folder}"),
            f"tab {tab} in {folder}",
            10,
        )

    def osc(self, tab, title):
        data = f"\x1b]0;{title}\x07"
        encoded = base64.b64encode(
            f"printf '%s' '{base64.b64encode(data.encode()).decode()}' | base64 -d\n".encode()
        )
        self.win.owner.call(
            3, "input", tab_id=self.win.pane_of(tab), data=encoded.decode()
        )

    def focus(self, index):
        own_view(self.win)
        space = self.win.workspace()
        self.win.owner.call(
            3,
            "workspace_set",
            revision=space["revision"],
            groups=space["groups"],
            active=index,
        )
        until(lambda: self.win.workspace()["active"] == index, f"tab {index} active", 5)
        time.sleep(0.5)

    def pane_screen(self, tab):
        return self.win.pane_text(self.win.pane_of(tab))

    def click_pane(self):
        """A click inside the active tab's pane, which gives it the keyboard."""
        box = self.win.landmark_box("pane", 0)
        if not box:
            raise Fail("no pane landmark")
        x, y, w, h = box
        self.win.move(x + w / 2, y + h / 2)
        time.sleep(0.1)
        self.win.x("click", "1")
        time.sleep(0.3)

    # the record

    def row(self, tab):
        return self.win.rows_by_tab().get(tab) or {}

    def field(self):
        line = self.win.landmark_lines("tab-rename-field").get(0)
        return line if drawn(line) else None

    def group_name(self, tab):
        return self.win.workspace()["groups"][tab].get("name")

    def latest_screens(self):
        found = {}
        for line in self.win.records():
            if line.get("record") == "screen":
                found[line.get("screen")] = line
        return found

    def menu_items(self):
        return [
            c.get("label")
            for screen in self.latest_screens().values()
            for c in screen.get("controls", [])
            if c.get("kind") == "menu-item"
        ]

    def menu_item(self, label):
        for screen in self.latest_screens().values():
            for c in screen.get("controls", []):
                if c.get("kind") == "menu-item" and c.get("label") == label:
                    return c
        return None

    def title_point(self, tab):
        box = self.row(tab).get("title_box")
        if not box or box == [0, 0, 0, 0]:
            raise Fail(f"tab {tab}'s side-tab-row has no title_box: {self.row(tab)}")
        x, y, w, h = box
        return x + min(w / 2, 20), y + h / 2

    def double_click_title(self, tab):
        x, y = self.title_point(tab)
        self.win.move(x, y)
        time.sleep(0.15)
        self.win.x("click", "--repeat", "2", "--delay", "100", "1")
        time.sleep(0.3)

    def rename_key(self):
        self.win.x("windowfocus", "--sync", self.win.wid)
        self.win.key("ctrl+shift+r")
        return wait(self.field, 1)

    def type(self, text):
        self.win.type(text)
        time.sleep(0.2)

    def saved(self, tab, text, seconds=1):
        return wait(lambda: self.row(tab).get("text") == text, seconds)

    def api(self, tab, name):
        return self.win.owner.call(
            3, "tab_rename", tab_id=self.win.pane_of(tab), name=name
        )

    def clear(self, tab):
        """Gives tab `tab` its automatic name back between checks. A failing API is left to the checks that call it
        on purpose (N3, N8), so that the field's own checks still run without it."""
        try:
            self.api(tab, None)
        except Fail:
            return
        wait(lambda: self.row(tab).get("named") is False, 1)

    def escape_field(self):
        self.win.key("Escape")
        wait(lambda: self.field() is None, 1)


def with_names(numbers, settings, run):
    names = None
    try:
        names = Names(settings)
        run(names)
    except (
        Fail,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        OSError,
        subprocess.CalledProcessError,
    ) as error:
        for number in numbers:
            check(number, False, f"stopped: {stopped(error)}")
    finally:
        if names is not None:
            names.close()


def wm_name(win):
    out = subprocess.run(
        ["xprop", "-id", str(win.wid), "-notype", "_NET_WM_NAME"],
        env=win.env,
        capture_output=True,
        check=False,
    ).stdout.decode("utf-8", errors="replace")
    return out.split("=", 1)[1].strip().strip('"') if "=" in out else ""


# ---------------------------------------------------------------- checks in the main window


def n1(s):
    wrong = []
    auto = s.row(0).get("text")
    # (a) two clicks on one title
    s.double_click_title(0)
    field = wait(s.field, 1)
    if not field:
        wrong.append("(a) two clicks on tab 0's title opened no field")
    elif field.get("text") != auto or field.get("selected") is not True:
        wrong.append(
            f"(a) field {field.get('text')!r} selected {field.get('selected')}, want {auto!r} selected"
        )
    s.escape_field()
    # (b) quick clicks on two different tabs
    x1, y1 = s.title_point(1)
    x0, y0 = s.title_point(0)
    s.win.move(x1, y1)
    time.sleep(0.1)
    s.win.x("click", "1")
    s.win.move(x0, y0)
    s.win.x("click", "1")
    time.sleep(0.8)
    if s.field():
        wrong.append("(b) clicks on two different tabs opened the field")
        s.escape_field()
    if s.win.workspace()["active"] != 0:
        wrong.append(f"(b) active tab {s.win.workspace()['active']}, want 0")
    # (c) a drag
    time.sleep(0.6)
    s.win.move(x0, y0)
    time.sleep(0.1)
    s.win.x("mousedown", "1")
    for step in range(1, 7):
        s.win.move(x0, y0 + step * 5)
        time.sleep(0.03)
    s.win.x("mouseup", "1")
    time.sleep(0.8)
    if s.field():
        wrong.append("(c) a drag opened the field")
        s.escape_field()
    s.focus(0)
    # (e) the row's menu
    box = s.row(0).get("box")
    s.win.move(box[0] + box[2] / 2, box[1] + box[3] / 2)
    time.sleep(0.1)
    s.win.x("click", "3")
    item = wait(lambda: s.menu_item("Rename tab"), 1)
    if not item:
        wrong.append(
            f"(e) no menu-item 'Rename tab' after a right-click (menu items {s.menu_items()})"
        )
        s.win.key("Escape")
    else:
        if "Use automatic name" in s.menu_items():
            wrong.append("(e) an unnamed tab's menu offers 'Use automatic name'")
        s.win.click_box(item["box"])
        if not wait(s.field, 1):
            wrong.append("(e) 'Rename tab' in the menu opened no field")
        s.escape_field()
    # (f) the palette
    s.win.x("windowfocus", "--sync", s.win.wid)
    s.win.key("ctrl+shift+p")
    time.sleep(0.5)
    s.type("Rename tab")
    time.sleep(0.3)
    s.win.key("Return")
    if not wait(s.field, 1):
        wrong.append("(f) the palette's 'Rename tab' opened no field")
    s.escape_field()
    # (g) F2 on a side row, then in a pane
    box = s.row(0).get("box")
    s.win.click_box(box)
    s.win.key("F2")
    if not wait(s.field, 1):
        wrong.append("(g) F2 after a click on tab 0's row opened no field")
    s.escape_field()
    s.win.send(0, "cat -v\n")
    time.sleep(0.5)
    s.click_pane()
    s.win.key("F2")
    time.sleep(0.8)
    if s.field():
        wrong.append("(g) F2 in the pane opened the field")
        s.escape_field()
    if not wait(lambda: "^[OQ" in s.pane_screen(0), 1):
        wrong.append("(g) F2 in the pane did not reach cat -v (no ^[OQ)")
    # (h) Ctrl+Shift+R from the pane
    before = s.pane_screen(0)
    if not s.rename_key():
        wrong.append("(h) Ctrl+Shift+R from the pane opened no field")
    time.sleep(0.4)
    if s.pane_screen(0).rstrip() != before.rstrip():
        wrong.append("(h) Ctrl+Shift+R reached the pane")
    s.escape_field()
    s.win.send(0, "\x03")
    check("N1", not wrong, "; ".join(wrong))


def n2(s):
    wrong = []
    s.focus(0)
    s.win.send(0, "cat -v\n")
    time.sleep(0.5)
    s.click_pane()
    if not s.rename_key():
        check("N2", False, "Ctrl+Shift+R opened no field")
        return
    s.type("abc")
    s.win.key("Return")
    if not s.saved(0, "abc") or s.row(0).get("named") is not True:
        wrong.append(
            f"after 'abc' Enter: row {s.row(0).get('text')!r} named {s.row(0).get('named')}"
        )
    if wait(lambda: s.field() is not None, 0.3):
        wrong.append("the field stays after Enter")
    if "abc" in s.pane_screen(0):
        wrong.append("'abc' typed in the field reached the pane")
    # Two characters: the screen read masks a lone trailing letter until the next one arrives.
    s.type("xy")
    if not wait(lambda: "xy" in s.pane_screen(0).replace("cat -v", ""), 1):
        wrong.append("after Enter, 'xy' did not reach the pane")
    if s.rename_key():
        s.type("zzz")
        s.win.key("Escape")
        time.sleep(0.5)
        if s.row(0).get("text") != "abc":
            wrong.append(f"after 'zzz' Esc: row {s.row(0).get('text')!r}, want 'abc'")
    else:
        wrong.append("Ctrl+Shift+R opened no field the second time")
    s.win.send(0, "\x03")
    s.focus(1)
    if s.rename_key():
        s.click_pane()
        time.sleep(0.5)
        if s.row(1).get("named") is not False:
            wrong.append(
                f"a click away with nothing typed named tab 1 {s.row(1).get('text')!r}"
            )
    if s.rename_key():
        s.type("moved")
        s.click_pane()
        if not s.saved(1, "moved"):
            wrong.append(
                f"a click away after typing 'moved': row {s.row(1).get('text')!r}"
            )
    s.clear(0)
    s.clear(1)
    check("N2", not wrong, "; ".join(wrong))


def set_clipboard(win, text):
    subprocess.run(
        ["xclip", "-selection", "clipboard"],
        input=text.encode(),
        env=win.env,
        check=True,
        timeout=5,
    )


def n3(s):
    wrong = []
    s.focus(0)
    auto = s.row(0).get("text")

    def by_field(label, action, want_text, want_named=True):
        s.clear(0)
        if not s.rename_key():
            wrong.append(f"{label}: no field")
            return
        action()
        s.win.key("Return")
        time.sleep(0.6)
        row = s.row(0)
        if row.get("text") != want_text or row.get("named") is not want_named:
            wrong.append(
                f"{label}: row {row.get('text')!r} named {row.get('named')}, want {want_text!r} {want_named}"
            )

    by_field("'  Build  '", lambda: s.type("  Build  "), "Build")

    def paste():
        set_clipboard(s.win, "x\x1by\tz\n")
        s.win.key("ctrl+v")

    by_field("pasted controls", paste, "xyz")
    by_field("70 a", lambda: s.type("a" * 70), "a" * 64)
    by_field("70 e-acute", lambda: s.type("é" * 70), "é" * 64)
    by_field("emptied", lambda: s.win.key("BackSpace"), auto, False)
    by_field("the auto title typed", lambda: s.type(auto), auto, False)
    for given, want in (
        ("  Build  ", "Build"),
        ("x\x1by\tz\n", "xyz"),
        ("a\u0085b", "ab"),
        ("\u202eabc\u200e", "abc"),
        ("a" * 100, "a" * 64),
        ("é" * 70, "é" * 64),
        ("", None),
        (None, None),
    ):
        try:
            reply = s.api(0, given)
        except Fail as error:
            wrong.append(f"API {given!r}: {error}")
            continue
        if reply.get("name") != want or s.group_name(0) != want:
            wrong.append(
                f"API {given!r}: reply {reply.get('name')!r} group {s.group_name(0)!r}, want {want!r}"
            )
    s.clear(0)
    check("N3", not wrong, "; ".join(wrong))


def n4(s):
    wrong = []
    # A title no earlier check set first (N5 leaves osc-one), so the wait below sees this check's own OSC.
    s.osc(0, "osc-zero")
    wait(lambda: s.row(0).get("auto_title") == "osc-zero", 2)
    s.api(0, "Build")
    s.osc(0, "osc-one")
    # The name and the new title each arrive with the next status look: wait for all of it, not the title alone.
    ok = wait(
        lambda: (
            s.row(0).get("auto_title") == "osc-one"
            and s.row(0).get("named") is True
            and s.row(0).get("text") == "Build"
        ),
        2,
    )
    row = s.row(0)
    if not ok or row.get("text") != "Build" or row.get("sub") != "osc-one":
        wrong.append(
            f"after OSC osc-one: text {row.get('text')!r} auto {row.get('auto_title')!r} sub {row.get('sub')!r}"
        )
    s.cd(0, "other")
    s.osc(0, "osc-two")
    ok = wait(lambda: s.row(0).get("auto_title") == "osc-two", 2)
    if not ok or s.row(0).get("text") != "Build":
        wrong.append(
            f"after cd and OSC osc-two: text {s.row(0).get('text')!r} auto {s.row(0).get('auto_title')!r}"
        )
    s.cd(0, "repo")
    s.osc(1, "osc-three")
    if not wait(lambda: s.row(1).get("text") == "osc-three", 2):
        wrong.append(
            f"unnamed tab 1 after OSC osc-three: text {s.row(1).get('text')!r}"
        )
    check("N4", not wrong, "; ".join(wrong))


def n5(s):
    """N5 grouped: a named tab whose branch is the header's shows its automatic title on the second line."""
    s.api(0, "Build")
    s.osc(0, "osc-one")
    wait(lambda: s.row(0).get("auto_title") == "osc-one", 2)
    row = s.row(0)
    check(
        "N5",
        row.get("sub") == "osc-one",
        f"grouped: sub {row.get('sub')!r}, want the auto title 'osc-one'",
    )


def n6(s):
    wrong = []
    s.api(0, "Build")
    s.osc(0, "osc-one")
    s.focus(0)
    if not wait(lambda: "Build" in wm_name(s.win), 1.5):
        wrong.append(f"_NET_WM_NAME {wm_name(s.win)!r} has no 'Build'")
    field = next(
        (
            c
            for c in s.win.controls()
            if c.get("kind") == "field" and c.get("label") == "Filter tabs"
        ),
        None,
    )
    if not field:
        wrong.append("no 'Filter tabs' field")
    else:
        for text, shown in (("Build", True), ("osc-one", True), ("nomatch", False)):
            s.win.click_box(field["box"])
            s.win.key("ctrl+a", "BackSpace")
            s.type(text)
            ok = wait(lambda shown=shown: drawn(s.row(0)) is shown, 1.5)
            if not ok:
                wrong.append(
                    f"filter {text!r}: tab 0's row drawn {drawn(s.row(0))}, want {shown}"
                )
        s.win.click_box(field["box"])
        s.win.key("ctrl+a", "BackSpace", "Escape")
    # The Ctrl+Tab switcher, read while Ctrl is still held; releasing Ctrl then switches, so tab 0 is made active
    # again afterwards.
    s.focus(1)
    s.win.x("windowfocus", "--sync", s.win.wid)
    s.win.x("keydown", "ctrl")
    s.win.x("key", "Tab")
    row = wait(lambda: tab_line(s, "switcher-row", 0), 1.5)
    s.win.x("keyup", "ctrl")
    if not row or row.get("text") != "Build":
        wrong.append(f"Ctrl+Tab switcher row for tab 0: {row}, want text 'Build'")
    # The palette lists a "Go to" row for every tab but the active one, so tab 1 is the active tab here.
    s.focus(1)
    s.win.key("ctrl+shift+p")
    time.sleep(0.4)
    s.type("Build")
    row = wait(lambda: tab_line(s, "palette-row", 0), 1.5)
    if not row or row.get("text") != "Go to Build":
        wrong.append(
            f"palette row for tab 0 after typing 'Build': {row}, want text 'Go to Build'"
        )
    s.win.key("Escape")
    check("N6", not wrong, "; ".join(wrong))


def tab_line(s, name, tab):
    """The drawn `name` landmark line whose "tab" field is `tab`, or None."""
    return next(
        (
            line
            for line in s.win.landmark_lines(name).values()
            if drawn(line) and line.get("tab") == tab
        ),
        None,
    )


def n8(s):
    wrong = []
    reply = s.api(0, "Build")
    if reply != {"name": "Build"}:
        wrong.append(f"reply {reply}, want {{'name': 'Build'}}")
    if not s.saved(0, "Build"):
        wrong.append(
            f"the window shows {s.row(0).get('text')!r} 1 s after the API set 'Build'"
        )
    for empty in ("", None):
        s.api(0, "Build")
        s.saved(0, "Build")
        s.api(0, empty)
        if not wait(lambda: s.row(0).get("named") is False, 1):
            wrong.append(
                f"name {empty!r} did not clear it within 1 s (row {s.row(0).get('text')!r})"
            )
    try:
        s.win.owner.call(3, "tab_rename", tab_id="no-such-pane", name="x")
        wrong.append("an unknown pane was accepted")
    except Fail as error:
        if "not_found" not in str(error):
            wrong.append(f"unknown pane: {error}, want not_found")
    agent = Conn(s.win.work / "window.sock")
    try:
        agent.call(4, "tab_rename", tab_id=s.win.pane_of(0), name="agent")
        wrong.append("the agent API renamed a tab")
    except Fail:
        pass
    if s.group_name(0) is not None:
        wrong.append(f"after the agent's call the group's name is {s.group_name(0)!r}")
    check("N8", not wrong, "; ".join(wrong))


def n9(s):
    wrong = []
    reply = s.api(0, BIDI + "abc")
    if reply.get("name") != "abc":
        wrong.append(f"API '\\u202eabc' saved {reply.get('name')!r}, want 'abc'")
    s.clear(0)
    mark = len(s.win.records())
    s.osc(0, "a" + BIDI + "b\x07c")
    if not wait(lambda: s.row(0).get("auto_title") == "a�b", 2):
        wrong.append(
            f"OSC title with U+202E: auto_title {s.row(0).get('auto_title')!r}, want 'a\\ufffdb'"
        )
    raw = [
        line
        for line in s.win.records()[mark:]
        if any(c in str(line) for c in ("\x1b", "\x07", BIDI))
    ]
    if raw:
        wrong.append(
            f"{len(raw)} record lines hold a raw ESC, BEL or U+202E (first {str(raw[0])[:160]!r})"
        )
    title = wm_name(s.win)
    if any(c in title for c in ("\x1b", "\x07", BIDI)):
        wrong.append(f"_NET_WM_NAME {title!r} holds a raw control or bidi character")
    check("N9", not wrong, "; ".join(wrong))


def n10(s):
    wrong = []
    s.focus(0)
    first = s.win.pane_of(0)
    s.win.x("windowfocus", "--sync", s.win.wid)
    s.win.key("ctrl+shift+d")
    until(lambda: s.win.pane_of(0) != first, "tab 0 split", 10)
    time.sleep(1)
    s.api(0, "Build")
    s.saved(0, "Build")
    time.sleep(0.5)
    titles = pane_row_titles(s, 0)
    if len(titles) != 2:
        wrong.append(f"{len(titles)} side-pane-rows drawn for tab 0, want 2")
    if any(not title for title in titles):
        wrong.append(f"pane rows {titles}: a row without a drawn title")
    if "Build" in titles:
        wrong.append(f"pane rows {titles}: a pane took the tab's name")
    check("N10", not wrong, "; ".join(wrong))


def pane_row_titles(s, tab):
    """The titles drawn in tab `tab`'s pane rows, in list order. The side-pane-row landmark says which tab and pane
    a row belongs to but not its text; the title is the label of the side-panes list-row control drawn there."""
    rows = [line for _, line in sorted(s.win.landmark_lines("side-pane-row").items())
            if drawn(line) and line.get("tab") == tab]
    controls = [c for c in s.win.controls() if c.get("kind") == "list-row" and c.get("group") == "side-panes"]

    def inside(control, box):
        x = control["box"][0] + control["box"][2] / 2
        y = control["box"][1] + control["box"][3] / 2
        return box[0] <= x <= box[0] + box[2] and box[1] <= y <= box[1] + box[3]

    return [next((c.get("label") for c in controls if inside(c, row["box"])), None) for row in rows]


def filter_field(s):
    return next(
        (
            c
            for c in s.win.controls()
            if c.get("kind") == "field" and c.get("label") == "Filter tabs"
        ),
        None,
    )


def rename_hidden(s, how, name, wrong):
    """Ctrl+Shift+R on the active tab 0 while its row is not drawn (`how`), `name` typed, Enter."""
    if drawn(s.row(0)):
        wrong.append(f"{how}: tab 0's row is still drawn, so the case cannot be made")
        return
    if not s.rename_key():
        wrong.append(f"{how}: Ctrl+Shift+R drew no rename field within 1 s")
        s.escape_field()
        return
    s.type(name)
    field = s.field()
    if not field or field.get("text") != name:
        wrong.append(
            f"{how}: the field after typing: {field}, want drawn with text {name!r}"
        )
    s.win.key("Return")
    if not wait(lambda: s.group_name(0) == name, 1):
        wrong.append(f"{how}: Enter did not name tab 0 {name!r}: {s.group_name(0)!r}")
    if s.group_name(1):
        wrong.append(f"{how}: tab 1 was named {s.group_name(1)!r}")


def n11(s):
    """Runs first in the main window: a folded project still draws the tabs that need you, and N9's title rings
    tab 0's bell; N10 leaves tab 0 split."""
    wrong = []
    s.focus(0)
    s.unfold_all()
    row = s.row(0)
    # Tab 0's header is the nearest project header above its row.
    above = [
        line
        for line in s.win.landmark_lines("side-tab-group").values()
        if drawn(line) and drawn(row) and line["box"][1] < row["box"][1]
    ]
    header = max(above, key=lambda line: line["box"][1], default=None)
    if not header:
        wrong.append(f"no drawn project header above tab 0's row {row.get('box')}")
    else:
        s.win.click_box(header["box"])
        wait(lambda: not drawn(s.row(0)), 1.5)
        rename_hidden(s, "tab 0's project folded", "Hidden", wrong)
        s.unfold_all()
    s.clear(0)
    s.focus(0)
    field = filter_field(s)
    if not field:
        labels = [c.get("label") for c in s.win.controls() if c.get("kind") == "field"]
        wrong.append(f"no 'Filter tabs' field (fields drawn: {labels})")
    else:
        s.win.click_box(field["box"])
        s.win.key("ctrl+a", "BackSpace")
        s.type("nomatch")
        wait(lambda: not drawn(s.row(0)), 1.5)
        rename_hidden(s, "a filter that hides tab 0", "Filtered", wrong)
        field = filter_field(s)
        if field:
            s.win.click_box(field["box"])
            s.win.key("ctrl+a", "BackSpace", "Escape")
    check("N11", not wrong, "; ".join(wrong))


TOO_NARROW = "Side tabs are too narrow to rename here; widen them."
NARROW_WIDTH = 640


def column_folded(s):
    """The side column drawn as its rail of icons: no filter field, and the column narrower than 120 px."""
    box = s.win.landmark_box("side-tabs")
    return filter_field(s) is None and bool(box) and 0 < box[2] < 120


def notice_text(s):
    line = s.win.landmark_lines("notice").get(0)
    return (line or {}).get("text") if drawn(line) else None


def refused(s, how, act, wrong, typed_check=False):
    """`act` asks for a rename while the column is folded: no field, the notice, no tab named; with `typed_check`,
    digits typed afterwards land in tab 0's shell line, where the keyboard was."""
    act()
    if wait(lambda: s.field() is not None, 1):
        wrong.append(f"{how}: a rename field opened")
        s.escape_field()
    if not wait(lambda: notice_text(s) == TOO_NARROW, 1):
        wrong.append(f"{how}: the notice reads {notice_text(s)!r}, want {TOO_NARROW!r}")
    if typed_check:
        s.win.type("4242")
        line = wait(
            lambda: next(
                (row for row in reversed(s.pane_screen(0).splitlines()) if row.strip()),
                "",
            ).endswith("4242"),
            2,
        )
        if not line:
            wrong.append(
                f"{how}: 4242 typed afterwards did not reach tab 0's shell line"
            )
        s.win.key("ctrl+u")
    named = [g.get("name") for g in s.win.workspace()["groups"] if g.get("name")]
    if named:
        wrong.append(f"{how}: a tab was named {named}")


def folded_cases(s, mode, wrong):
    """The three ways to ask for a rename, with the column folded `mode`."""
    s.focus(0)
    s.click_pane()
    refused(s, f"{mode}, Ctrl+Shift+R", s.rename_key, wrong, typed_check=True)
    box = s.row(0).get("box")
    if not drawn(s.row(0)):
        wrong.append(f"{mode}: tab 0 has no drawn row (icon) in the rail")
        return

    def f2():
        s.win.click_box(box)
        time.sleep(0.3)
        s.win.key("F2")

    refused(s, f"{mode}, F2 on tab 0's row", f2, wrong)

    def menu():
        s.win.move(box[0] + box[2] / 2, box[1] + box[3] / 2)
        time.sleep(0.1)
        s.win.x("click", "3")
        item = wait(lambda: s.menu_item("Rename tab"), 1)
        if not item:
            wrong.append(
                f"{mode}: no menu-item 'Rename tab' (menu items {s.menu_items()})"
            )
            s.win.key("Escape")
            return
        s.win.click_box(item["box"])

    refused(s, f"{mode}, the tab menu's Rename tab", menu, wrong)


def n12(s):
    wrong = []
    button = next(
        (
            c
            for c in s.win.controls()
            if c.get("kind") == "icon-button" and c.get("label") == "Side tabs"
        ),
        None,
    )
    if not button:
        wrong.append("no title-bar button 'Side tabs'")
    else:
        s.win.click_box(button["box"])
        if not wait(lambda: column_folded(s), 2):
            wrong.append("the 'Side tabs' button did not fold the column")
        else:
            folded_cases(s, "folded by its button", wrong)
        s.win.click_box(button["box"])
        if not wait(lambda: not column_folded(s), 2):
            wrong.append("the 'Side tabs' button did not unfold the column")
    s.win.x("windowsize", "--sync", s.win.wid, str(NARROW_WIDTH), str(s.win.ph))
    if not wait(lambda: column_folded(s), 3):
        wrong.append(f"a window {NARROW_WIDTH} px wide did not fold the column")
    else:
        folded_cases(s, f"folded in a window {NARROW_WIDTH} px wide", wrong)
    s.win.x("windowsize", "--sync", s.win.wid, str(s.win.pw), str(s.win.ph))
    check("N12", not wrong, "; ".join(wrong))


def main_window(s):
    for number, run in (
        ("N11", n11),
        ("N8", n8),
        ("N3", n3),
        ("N1", n1),
        ("N2", n2),
        ("N4", n4),
        ("N6", n6),
        ("N9", n9),
        ("N10", n10),
    ):
        if number in chosen():
            try:
                s.clear(0)
                s.clear(1)
                run(s)
            except (
                Fail,
                KeyError,
                IndexError,
                TypeError,
                ValueError,
                OSError,
                subprocess.CalledProcessError,
            ) as error:
                check(number, False, f"stopped: {stopped(error)}")


# ---------------------------------------------------------------- other windows


def top_tabs(s):
    """N1 (d) and N6's title-bar part, in a window with top tabs: the field first, which needs no API."""
    tab = wait(
        lambda: next((c for c in s.win.controls() if c.get("kind") == "tab"), None), 5
    )
    if not tab:
        check("N1", False, "(d) no title-bar tab")
    else:
        x, y, w, h = tab["box"]
        s.win.move(x + w / 2, y + h / 2)
        time.sleep(0.15)
        s.win.x("click", "--repeat", "2", "--delay", "100", "1")
        check(
            "N1",
            wait(s.field, 1),
            "(d) two clicks on the title-bar tab opened no field",
        )
        s.escape_field()
    try:
        s.api(0, "Build")
    except Fail as error:
        check("N6", False, f"top tabs: {error}")
        return
    tab = wait(
        lambda: next(
            (
                c
                for c in s.win.controls()
                if c.get("kind") == "tab" and c.get("label") == "Build"
            ),
            None,
        ),
        1.5,
    )
    labels = [c.get("label") for c in s.win.controls() if c.get("kind") == "tab"]
    check(
        "N6", bool(tab), f"top tabs: no title-bar tab labelled 'Build' (tabs {labels})"
    )
    s.clear(0)


def second_line_off(s):
    """N5 with tab_groups none: the branch stays on the second line and the automatic title is in the tooltip."""
    s.api(0, "Build")
    s.osc(0, "osc-one")
    wait(lambda: s.row(0).get("auto_title") == "osc-one", 2)
    row = s.row(0)
    check(
        "N5",
        row.get("sub") == "main" and row.get("tooltip") == "Automatic title: osc-one",
        f"tab_groups none: sub {row.get('sub')!r} tooltip {row.get('tooltip')!r}, want 'main' and "
        "'Automatic title: osc-one'",
    )


def stopped(error):
    """An exception as a check reports it: its type and value, and the file and line it was raised at."""
    frame = (
        traceback.extract_tb(error.__traceback__)[-1] if error.__traceback__ else None
    )
    where = (
        f" at {Path(frame.filename).name}:{frame.lineno} ({frame.line})"
        if frame
        else ""
    )
    return f"{error!r}{where}"


def second_window_row(s):
    """Starts a second window on the first window's server and moves tab 0 to it; returns whether the second window
    draws a "Build" row within 2 s of the move, and the texts of its side-tab-rows. Tab 0 is moved back to the first
    window before the second one closes, so the layout saved for the restart is the first window's own."""
    win = s.win
    record = win.work / "record2.jsonl"
    # Its own record and frame trace: the first window created its trace file, and a second instance refuses to
    # open one that exists.
    env = dict(
        win.env,
        BOLTTY_CONTROL_RECORD=str(record),
        BOLTTY_FRAME_TRACE=str(record.with_suffix(".frames.csv")),
    )
    proc = subprocess.Popen(
        [
            str(APP),
            "--socket",
            str(win.work / "window.sock"),
            "--config",
            str(win.config_path),
            "--size",
            f"{chrome_harness.LOGICAL_W}x{chrome_harness.LOGICAL_H}",
        ],
        env=env,
        cwd=str(win.work / "home"),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    win.procs.append(proc)

    def texts():
        found = {}
        try:
            for raw in record.read_text(
                encoding="utf-8", errors="replace"
            ).splitlines():
                if '"side-tab-row"' in raw:
                    line = json.loads(raw)
                    found[line.get("tab")] = line
        except (OSError, ValueError):
            return []
        return [line.get("text") for line in found.values() if drawn(line)]

    def window_of(path):
        """The window id in the latest session-client line of the record at `path`."""
        found = None
        try:
            for raw in path.read_text(encoding="utf-8", errors="replace").splitlines():
                if '"session-client"' in raw:
                    found = json.loads(raw).get("window") or found
        except (OSError, ValueError):
            return None
        return found

    deadline = time.monotonic() + 15
    while time.monotonic() < deadline and not (texts() and window_of(record)):
        time.sleep(0.2)
    second, home = window_of(record), window_of(win.record_path)
    if not second or not home:
        proc.terminate()
        raise Fail(f"window ids: first {home!r}, second {second!r}")
    tab = win.pane_of(0)
    win.owner.call(3, "tab_move", tab_id=tab, window=second)
    got = wait(lambda: "Build" in texts(), 2)
    shown = texts()
    win.owner.call(3, "tab_move", tab_id=tab, window=home)
    proc.terminate()
    return bool(got), shown


def restore():
    """N7: the name in a second window on the same server, and after the server and the window start again."""
    wrong = []
    work = Path(tempfile.mkdtemp(prefix="boltty-names-"))
    try:
        first = Names(config(restore=True), work=work)
        try:
            first.api(0, "Build")
            if not first.saved(0, "Build"):
                wrong.append("the API name did not show")
            ok, texts = second_window_row(first)
            if not ok:
                wrong.append(
                    f"a second window's rows {texts} after the move, want one 'Build' within 2 s"
                )
            time.sleep(2)  # the layout file is written when the workspace changes
        finally:
            first.close(remove=False)
        # The restarted window gets a record of its own: in the first window's, a line of a tab index the new window
        # never draws again would still read as drawn.
        record = first.win.record_path
        if record.exists():
            record.rename(record.with_name("controls-first.jsonl"))
        again = Names(
            config(restore=True),
            work=work,
            fresh=False,
            trace=first.win.work / "frames-restart.csv",
        )
        try:
            row = wait(
                lambda: next(
                    (
                        line
                        for line in again.win.rows_by_tab().values()
                        if drawn(line) and line.get("text") == "Build"
                    ),
                    None,
                ),
                10,
            )
            if not row:
                texts = [
                    line.get("text")
                    for line in again.win.rows_by_tab().values()
                    if drawn(line)
                ]
                wrong.append(
                    f"after a server restart the rows are {texts}, want one 'Build' within 10 s"
                )
            names = [g.get("name") for g in again.win.workspace()["groups"]]
            if "Build" not in names:
                wrong.append(
                    f"after a server restart workspace_get's names are {names}"
                )
        finally:
            again.close(remove=False)
    except (
        Fail,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        OSError,
        subprocess.CalledProcessError,
    ) as error:
        wrong.append(f"stopped: {stopped(error)}")
    except Harness as error:
        print(f"HARNESS N7: {error}")
        results["N7"] = False
        return
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    check("N7", not wrong, "; ".join(wrong))


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    main_checks = [
        n
        for n in ("N1", "N2", "N3", "N4", "N5", "N6", "N8", "N9", "N10", "N11")
        if n in chosen()
    ]
    if main_checks:

        def run(s):
            if "N5" in chosen():
                try:
                    n5(s)
                except (
                    Fail,
                    KeyError,
                    IndexError,
                    TypeError,
                    ValueError,
                    OSError,
                ) as error:
                    check("N5", False, f"stopped: {stopped(error)}")
            main_window(s)

        with_names(main_checks, config(), run)
    top = [n for n in ("N1", "N6") if n in chosen()]
    if top:
        with_names(top, config(style="horizontal"), top_tabs)
    if "N5" in chosen():
        with_names(["N5"], config(groups="none"), second_line_off)
    if "N7" in chosen():
        restore()
    if "N12" in chosen():
        with_names(["N12"], config(), n12)
    for number in chosen():
        report(number)
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
