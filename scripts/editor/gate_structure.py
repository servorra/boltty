#!/usr/bin/env python3
"""Gate for the editor's code folding, breadcrumb and Go to symbol, judged from the control record and the clipboard.

Usage: gate_structure.py [--app PATH] [--reference-app PATH] [--docs FOLDER] [--fault NAME] [--only F1] [--keep]

Runs boltty (a control-faults build) on a private Xvfb with the editor gates' harness (chrome_harness.RealWindow: a
scratch HOME and XDG folders), the editor gates' project `proj/` in ~/HIH and the shell in proj/src; files are opened by
clicking them in the Files tree. `proj/src/lib.rs` (editor_fixture.LIB_RS) has the fold ranges 2-5, 7-9, 10-15 and
11-14 and the symbols alpha_one, alpha_two, Beta, impl Beta and new. Read from the record: editor-folds (ranges,
folded, visible), editor-text (lines as drawn, first, cursors, 0-based), editor-breadcrumb (text), outline-menu (rows,
chosen, filter) and editor-bar (notice). The plan's S6 and S8 stay in gate_syntax.py.

Checks (expected values fixed before the build; the agreed contract, tmp/editor-structure/contract.md):
  F1  ranges [[2,5],[7,9],[10,15],[11,14]], none folded
  F2  Ctrl+Shift+[ on line 2: folded [[2,5]], visible 1, 2, 6, 7, ...; line 2 drawn as `pub fn alpha_one() -> u8 {⋯}`
  F3  Down from 2 lands on 6, Up on 2
  F4  Go to line 4 and a find of `let one` unfold first: the cursor on line 4, then on line 3
  F5  Ctrl+K Ctrl+0 folds all four; Ctrl+K Ctrl+J none
  F6  Enter at the end of line 1 moves the fold to [[3,6]]
  F7  a click on line 2's chevron folds, a second unfolds
  F8  a 9 MiB Rust file and a .txt file: no ranges, and the four fold keys change nothing
  F9  copying lines 1-6 across the fold copies them whole
  F10 a letter typed on a fold's first line drops the fold
  F11 the tab closed and opened again: no fold
  K1  the three chords do only their own action in the editor; in a terminal pane a program reads the same bytes as
      in the reference window (--reference-app); docs/shortcuts.md (--docs) lists each chord once
  O1  breadcrumb `~ › HIH › proj › src › lib.rs › impl Beta › fn new` with the caret in new (today's path parts)
  O2  the outline menu's rows, chosen row, placeholder and footer
  O3  ALPHA filters to alpha_one and alpha_two (case ignored); Down, Enter puts the caret at alpha_two
  O4  choosing new inside a folded impl opens the fold
  O5  a click on `impl Beta` in the breadcrumb opens the menu with it chosen
  O6  the 9 MiB file and the .txt file: the breadcrumb the path only, no menu, the note `No outline for this file`

Planted faults (BOLTTY_CONTROL_FAULT) and the checks each must fail are in FAULTS below.

Prints "PASS Xn name" or "FAIL Xn name: why" per check, then "PASS" (exit 0) or "FAIL" (exit 1).
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
sys.path.insert(0, str(REPO / "scripts"))
sys.path.insert(0, str(REPO / "scripts/terminal-pane"))
sys.path.insert(0, str(HERE))
import chrome_harness
import editor_fixture
import make_corpora
from gate_extended_keys import Driver
from gate_work import work_folder
from pane_gate_kit import take_lock

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
REFERENCE = Path(arg("--reference-app")).resolve() if arg("--reference-app") else None
DOCS = Path(arg("--docs", REPO / "docs")).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
WORK = Path()  # the run's folder, made in main() once the gate lock is held
WIDE, TALL = 2000, 1000
LIB = editor_fixture.LIB_RS.splitlines()
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
    "tab_groups": "none",
}
FOLD, UNFOLD, MENU = "ctrl+shift+bracketleft", "ctrl+shift+bracketright", "ctrl+shift+period"
CHORDS = {FOLD: "Ctrl+Shift+[", UNFOLD: "Ctrl+Shift+]", MENU: "Ctrl+Shift+."}
ROWS = [
    ["m", "alpha_one", 2, 0],
    ["m", "alpha_two", 7, 0],
    ["s", "Beta", 10, 0],
    ["i", "impl Beta", 10, 0],
    ["m", "new", 11, 1],
]
NAMES = {
    "F1": "ranges",
    "F2": "fold-one",
    "F3": "cursor-steps-over",
    "F4": "reveal",
    "F5": "fold-all",
    "F6": "fold-moves",
    "F7": "chevron-click",
    "F8": "no-tree",
    "F9": "copy-across",
    "F10": "edit-drops-fold",
    "F11": "per-tab",
    "K1": "key-clash",
    "O1": "breadcrumb",
    "O2": "menu-rows",
    "O3": "menu-filter",
    "O4": "menu-unfolds",
    "O5": "breadcrumb-click",
    "O6": "no-outline",
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "fold-cursor-enters": ["F3"],
    "fold-not-moved": ["F6"],
    "fold-reveal-missing": ["F4"],
    "fold-key-clash": ["K1"],
    "crumbs-outer-only": ["O1"],
    "outline-filter-case": ["O3"],
    "menu-enter-no-unfold": ["O4"],
    "editor-size-waits": ["F8"],
}
results: dict[str, bool] = {}
WINDOWS = iter(range(1, 1000))


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def shown(line):
    return bool(line) and any(line.get("box") or [0, 0, 0, 0])


def wait(condition, timeout=4.0, step=0.05):
    deadline = time.monotonic() + timeout
    while True:
        value = condition()
        if value:
            return value
        if time.monotonic() >= deadline:
            return None
        time.sleep(step)


class Reader:
    """The control record read incrementally: the latest line of each landmark and screen."""

    def __init__(self, path):
        self.path, self.offset, self.partial = path, 0, b""
        self.landmarks, self.screens = {}, {}

    def update(self):
        try:
            with self.path.open("rb") as stream:
                stream.seek(self.offset)
                data = stream.read()
        except OSError:
            return self
        self.offset += len(data)
        lines = (self.partial + data).split(b"\n")
        self.partial = lines.pop()
        for raw in lines:
            try:
                line = json.loads(raw)
            except ValueError:
                continue
            if line.get("record") == "landmark":
                self.landmarks[(line.get("name"), line.get("index", 0))] = line
            elif line.get("record") == "screen":
                self.screens[line.get("screen")] = line
        return self


class Story:
    """One window with proj/ in ~/HIH and the shell in proj/src."""

    def __init__(self, app=APP, fault=FAULT):
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = WIDE, TALL
        self.folder = WORK / f"window-{next(WINDOWS)}"
        self.folder.mkdir(parents=True)
        self.win = chrome_harness.RealWindow(1, self.folder, app, dict(CONFIG), fault, KEEP)
        self.reader = Reader(self.win.record_path)
        self.home = self.win.work / "home"
        self.proj = self.home / "HIH/proj"
        subprocess.run(["cp", "-a", str(make_corpora.corpora() / "proj"), str(self.proj)], check=True)
        self.win.type("cd proj/src")
        self.win.key("Return")
        time.sleep(0.8)

    def close(self):
        self.win.close()

    def lines_of(self, name):
        return {index: line for (each, index), line in self.reader.update().landmarks.items() if each == name}

    def present(self, name):
        return next((line for _, line in sorted(self.lines_of(name).items()) if shown(line)), None)

    def text(self):
        return self.present("editor-text") or {}

    def folds(self):
        return self.present("editor-folds") or {}

    def folded(self):
        return [list(r) for r in self.folds().get("folded") or []]

    def controls(self):
        return (self.reader.update().screens.get("main-window") or {}).get("controls", [])

    def control(self, label, kind=None):
        return next((c for c in self.controls() if c["label"] == label and (kind is None or c["kind"] == kind)), None)

    def click(self, box):
        x, y, w, h = box
        self.win.move(x + w // 2, y + h // 2)
        self.win.x("click", "1")
        time.sleep(0.4)

    def open(self, name):
        row = wait(lambda: self.control(name, "list-row"), 8)
        if row is None:
            raise Fail(f"no Files row {name!r} within 8 s")
        self.win.away()
        self.click(row["box"])
        if not wait(
            lambda: any(t.get("text") == name and t.get("active") for t in self.lines_of("editor-tab").values()), 4
        ):
            raise Fail(f"{name} clicked: no active editor tab within 4 s")
        time.sleep(0.5)

    def line(self, number):
        area = self.text()
        index = number - 1 - area.get("first", 0)
        lines = area.get("lines") or []
        return lines[index] if 0 <= index < len(lines) else None

    def cursor(self):
        return (self.text().get("cursors") or [None])[-1]

    def go_to(self, line, column=1):
        self.win.key("ctrl+g")
        time.sleep(0.3)
        self.win.type(str(line))
        self.win.key("Return")
        time.sleep(0.2)
        self.win.key("Home")
        if self.cursor() and self.cursor()[1] != 0:
            self.win.key("Home")
        for _ in range(column - 1):
            self.win.x("key", "Right")
        time.sleep(0.3)

    def key(self, *names):
        for name in names:
            self.win.key(name)
            time.sleep(0.3)

    def says(self, text):
        """Whether any landmark or screen of the record holds `text`."""
        reader = self.reader.update()
        return any(
            text in json.dumps(line, ensure_ascii=False)
            for line in [*reader.landmarks.values(), *reader.screens.values()]
        )

    def clipboard(self):
        return subprocess.run(
            ["xclip", "-o", "-selection", "clipboard"], env=self.win.env, capture_output=True, text=True, check=False
        ).stdout


def run(number, body, **story):
    wrong = []
    s = None
    try:
        s = Story(**story)
        s.open("lib.rs")
        body(s, wrong)
    except (
        Fail,
        chrome_harness.Fail,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        OSError,
        subprocess.CalledProcessError,
        make_corpora.CorporaError,
    ) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    finally:
        if s is not None:
            s.close()
    check(number, not wrong, "; ".join(wrong))


def equal(wrong, label, got, want):
    if got != want:
        wrong.append(f"{label}: got {got!r}, want {want!r}")


# ---------------------------------------------------------------- the checks


def f1(s, wrong):
    folds = wait(lambda: s.folds().get("ranges"), 4)
    equal(wrong, "ranges", folds, [[2, 5], [7, 9], [10, 15], [11, 14]])
    equal(wrong, "folded", s.folded(), [])


def fold_two(s):
    s.go_to(2)
    s.key(FOLD)
    wait(lambda: s.folded() == [[2, 5]], 3)


def f2(s, wrong):
    fold_two(s)
    equal(wrong, "folded", s.folded(), [[2, 5]])
    equal(wrong, "visible", (s.folds().get("visible") or [])[:5], [1, 2, 6, 7, 8])
    equal(wrong, "line 2 as drawn", s.line(2), "pub fn alpha_one() -> u8 {⋯}")


def f3(s, wrong):
    fold_two(s)
    s.key("Down")
    equal(wrong, "Down from 2", s.cursor()[0] + 1 if s.cursor() else None, 6)
    s.key("Up")
    equal(wrong, "Up again", s.cursor()[0] + 1 if s.cursor() else None, 2)


def f4(s, wrong):
    fold_two(s)
    s.go_to(4)
    equal(wrong, "Go to line 4: folded", s.folded(), [])
    equal(wrong, "Go to line 4: the cursor's line", s.cursor()[0] + 1 if s.cursor() else None, 4)
    fold_two(s)
    s.key("ctrl+f")
    s.win.type("let one")
    s.key("Return", "Escape")
    equal(wrong, "find: folded", s.folded(), [])
    equal(wrong, "find: the cursor's line", s.cursor()[0] + 1 if s.cursor() else None, 3)


def f5(s, wrong):
    s.key("ctrl+k", "ctrl+0")
    equal(wrong, "Ctrl+K Ctrl+0", sorted(s.folded()), [[2, 5], [7, 9], [10, 15], [11, 14]])
    s.key("ctrl+k", "ctrl+j")
    equal(wrong, "Ctrl+K Ctrl+J", s.folded(), [])


def f6(s, wrong):
    fold_two(s)
    s.go_to(1)
    s.key("End", "Return")
    equal(wrong, "after Enter on line 1", s.folded(), [[3, 6]])


def chevron(s, line):
    gutter = s.present("editor-gutter") or {}
    area = s.text()
    index = line - 1 - area.get("first", 0)
    tops = area.get("row_tops") or []
    if not gutter or index >= len(tops):
        raise Fail("no gutter or row to click")
    x = gutter["box"][0] + gutter.get("git_bar", 0) + gutter.get("numbers", 0) + gutter.get("fold", 18) // 2
    y = area["box"][1] + tops[index] + area.get("line_height", 20) // 2
    return [x, y, 1, 1]


def f7(s, wrong):
    s.click(chevron(s, 2))
    equal(wrong, "first click", s.folded(), [[2, 5]])
    s.click(chevron(s, 2))
    equal(wrong, "second click", s.folded(), [])


def big_and_txt(s):
    """A 9 MiB Rust file and a .txt file in proj/src."""
    big = s.proj / "src/big.rs"
    block = "pub fn filler() -> u8 {\n    1\n}\n"
    with big.open("w", encoding="utf-8") as out:
        for _ in range(9 * 1024 * 1024 // len(block) + 1):
            out.write(block)
    (s.proj / "src/notes.txt").write_text("plain {\n  words\n}\n", encoding="utf-8")
    time.sleep(1.5)


def f8(s, wrong):
    big_and_txt(s)
    for name in ("big.rs", "notes.txt"):
        s.open(name)
        time.sleep(1)
        equal(wrong, f"{name}: ranges", s.folds().get("ranges") or [], [])
        before = list(s.text().get("lines") or [])
        s.go_to(1)
        s.key(FOLD, UNFOLD, "ctrl+k", "ctrl+0", "ctrl+k", "ctrl+j")
        equal(wrong, f"{name}: folded after the fold keys", s.folded(), [])
        equal(wrong, f"{name}: text after the fold keys", list(s.text().get("lines") or []), before)


def f9(s, wrong):
    fold_two(s)
    s.go_to(1)
    s.key("shift+Down", "shift+Down", "shift+Down", "ctrl+c")
    equal(wrong, "the clipboard", s.clipboard(), "\n".join(LIB[:6]) + "\n")


def f10(s, wrong):
    fold_two(s)
    s.go_to(2)
    s.win.type("x")
    time.sleep(0.3)
    equal(wrong, "folded after typing on line 2", s.folded(), [])
    equal(wrong, "line 2", s.line(2), "x" + LIB[1])
    equal(wrong, "line 3", s.line(3), LIB[2])


def f11(s, wrong):
    fold_two(s)
    s.key("ctrl+w")
    time.sleep(0.5)
    s.open("lib.rs")
    equal(wrong, "folded after closing and opening the tab", s.folded(), [])


def k1(s, wrong):
    docs = (DOCS / "shortcuts.md").read_text(encoding="utf-8")
    for chord in CHORDS.values():
        equal(wrong, f"docs/shortcuts.md lists {chord}", docs.count(chord), 1)
    tabs = len(s.lines_of("editor-tab"))
    lines = list(s.text().get("lines") or [])
    # On line 3, which is indented, so an outdent riding along with the fold would show; it lies in the range 2-5.
    s.go_to(3, 5)
    s.key(FOLD)
    equal(wrong, "Ctrl+Shift+[ folds", s.folded(), [[2, 5]])
    s.key(UNFOLD)
    equal(wrong, "Ctrl+Shift+] unfolds", s.folded(), [])
    equal(wrong, "the text after both", list(s.text().get("lines") or []), lines)
    s.key(MENU)
    equal(wrong, "Ctrl+Shift+. opens the menu", bool(s.present("outline-menu")), True)
    s.key("Escape")
    equal(wrong, "editor tabs", len(s.lines_of("editor-tab")), tabs)
    unsaved = s.present("editor-unsaved") or {}
    equal(wrong, "unsaved", bool(unsaved.get("box") and unsaved["box"][2] > 0), False)
    if REFERENCE is None:
        wrong.append("no --reference-app for the terminal pane's bytes")
        return
    read = {}
    for label, app in (("under test", APP), ("reference", REFERENCE)):
        story = s if label == "under test" else Story(app=app, fault=None)
        try:
            driver = Driver(story.home, f"k1-{label.replace(' ', '-')}")
            panes = [line for line in story.lines_of("pane").values() if shown(line)]
            if not panes:
                raise Fail("no terminal pane")
            story.click(panes[0]["box"])
            story.win.type(driver.line().rstrip("\r"))
            story.win.key("Return")
            driver.ready()
            driver.take()
            got = []
            for name in (FOLD, UNFOLD, MENU):
                story.win.key(name)
                time.sleep(0.4)
                got.append(driver.take())
            read[label] = got
        finally:
            if story is not s:
                story.close()
    equal(wrong, "the terminal pane's bytes for the three chords", read.get("under test"), read.get("reference"))


def menu(s):
    s.key(MENU)
    return wait(lambda: s.present("outline-menu"), 3) or {}


def o1(s, wrong):
    s.go_to(11, 12)
    text = (s.present("editor-breadcrumb") or {}).get("text")
    equal(wrong, "breadcrumb", text, "~ › HIH › proj › src › lib.rs › impl Beta › fn new")


def o2(s, wrong):
    s.go_to(11, 12)
    shown_menu = menu(s)
    equal(wrong, "rows", shown_menu.get("rows"), ROWS)
    equal(wrong, "chosen", shown_menu.get("chosen"), 4)
    for text in ("Filter symbols", "Ctrl+Shift+. opens this from the keyboard"):
        if not s.says(text):
            wrong.append(f"the record never shows {text!r}")
    s.key("Escape")


def o3(s, wrong):
    s.go_to(1)
    menu(s)
    s.win.type("ALPHA")
    time.sleep(0.5)
    rows = (s.present("outline-menu") or {}).get("rows") or []
    equal(wrong, "filtered rows", [r[1] for r in rows], ["alpha_one", "alpha_two"])
    s.key("Down", "Return")
    equal(wrong, "the caret", s.cursor(), [6, 7])
    equal(wrong, "the menu closed", s.present("outline-menu"), None)


def o4(s, wrong):
    s.go_to(10)
    s.key(FOLD)
    wait(lambda: [10, 15] in s.folded(), 3)
    menu(s)
    s.win.type("new")
    time.sleep(0.4)
    s.key("Return")
    equal(wrong, "folded after Enter on new", s.folded(), [])
    equal(wrong, "the caret", s.cursor(), [10, 11])


def o5(s, wrong):
    s.go_to(11, 12)
    part = wait(lambda: s.control("impl Beta"), 3)
    if not part:
        raise Fail("the breadcrumb's `impl Beta` is not a control the gate can click")
    s.click(part["box"])
    shown_menu = wait(lambda: s.present("outline-menu"), 3) or {}
    equal(wrong, "chosen", shown_menu.get("chosen"), 3)
    s.key("Escape")


def o6(s, wrong):
    big_and_txt(s)
    for name in ("big.rs", "notes.txt"):
        s.open(name)
        time.sleep(1)
        equal(
            wrong,
            f"{name}: breadcrumb",
            (s.present("editor-breadcrumb") or {}).get("text"),
            f"~ › HIH › proj › src › {name}",
        )
        s.key(MENU)
        time.sleep(0.5)
        equal(wrong, f"{name}: a menu", s.present("outline-menu"), None)
        equal(wrong, f"{name}: the note", (s.present("editor-bar") or {}).get("notice"), "No outline for this file")


CHECKS = {
    "F1": f1,
    "F2": f2,
    "F3": f3,
    "F4": f4,
    "F5": f5,
    "F6": f6,
    "F7": f7,
    "F8": f8,
    "F9": f9,
    "F10": f10,
    "F11": f11,
    "K1": k1,
    "O1": o1,
    "O2": o2,
    "O3": o3,
    "O4": o4,
    "O5": o5,
    "O6": o6,
}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty at {APP}")
        return 1
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    global WORK
    WORK = work_folder("BOLTTY_STRUCTURE_WORK", "structure")
    chosen = ONLY.split(",") if ONLY else list(CHECKS)
    WORK.mkdir(mode=0o700, parents=True, exist_ok=True)
    try:
        for number in chosen:
            run(number, CHECKS[number])
    finally:
        if not KEEP:
            shutil.rmtree(WORK, ignore_errors=True)
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
