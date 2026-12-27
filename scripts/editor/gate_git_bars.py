#!/usr/bin/env python3
"""Gate: the coloured git bars in the editor's gutter stand beside the lines they are for (GB1 to GB5).

Usage: gate_git_bars.py [--app PATH] [--fault NAME] [--only GB1,GB3] [--keep]

A window (built with control-faults) with gate_git.py's harness: a private Xvfb, 2000 x 1000 at scale 1, dark theme. A
file of a repository of the gate's own is opened from the Files tree. The bars are read from a screenshot: the coloured
runs in the gutter's second pixel column, blue for a changed line, green for an added one, red for a removal. The rows
are the record's (editor-text: `lines` and `row_tops`).

The file: `first` (10 lines), an empty line, `second` with a changed line, a kept one, an added one and another kept,
then 60 short lines, `third` (10 lines) and `last` with a removed line. In the second file a line of `first` is changed as well.

Expected results, fixed before the run; "beside" is within 1 px at both ends:
  GB1  open       the blue bar beside the changed line, the green one beside the added line, no other bar on screen.
  GB2  folded     `first` folded (Ctrl+Shift+[ on its first line): the same bars beside the same lines, which are now
                  drawn nine rows higher.
  GB3  inside     the second file, `first` folded over its changed line: the bars of GB2 and at most one more, beside
                  the folded line.
  GB4  scrolled   the file scrolled to its end and `third`, above the removed line, folded there: the red wedge, at most half a line high, lies across
                  the edge between the two lines from between which one was removed; no other bar on screen.
  GB5  revert     `first` folded and the changed line clicked where it is drawn: Ctrl+K Ctrl+R gives that line HEAD's
                  text and leaves the added line; the file on disk stays as it was.

Planted fault: bars-ignore-folds (the bars are placed by line numbers, as before) must fail GB2, GB3 and GB4.

Prints "PASS GBn name" or "FAIL GBn name: why", then PASS (exit 0) or FAIL (exit 1).
"""

import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_git as git

sys.path.insert(0, str(HERE.parent / "window-chrome"))
import chrome_harness
import numpy as np

FOLD, SLACK = "ctrl+shift+bracketleft", 1
FAULTS = {"bars-ignore-folds": ["GB2", "GB3", "GB4"]}
FIRST = ["fn first() {", *(f"    let a{number} = {number};" for number in range(1, 9)), "}", ""]
SECOND = ["fn second() {", "    old();", "    keep();", "    tail();", "}"]
SHORT = [f"// line {number}" for number in range(60)]
THIRD = ["fn third() {", *(f"    let b{number} = {number};" for number in range(1, 9)), "}", ""]
LAST = ["fn last() {", "    before();", "    removed();", "    after();", "}", ""]
HEAD = [*FIRST, *SECOND, *SHORT, *THIRD, *LAST]
CHANGED, ADDED, BEFORE, AFTER = "    changed();", "    added();", "    before();", "    after();"


def edited(inside: bool) -> list[str]:
    lines = [CHANGED if line == "    old();" else line for line in HEAD if line != "    removed();"]
    lines.insert(lines.index("    keep();") + 1, ADDED)
    return ["    let a4 = 44;" if inside and line == "    let a4 = 4;" else line for line in lines]


class Story:
    """The window with `main.rs` open, its first function folded or not."""

    def __init__(self, work: Path, inside: bool = False, folded: bool = True) -> None:
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000
        self.win = chrome_harness.RealWindow(1, work, git.APP, git.WINDOW_CONFIG, git.FAULT, git.KEEP)
        source = self.win.work / "home/HIH/proj/src"
        source.mkdir(parents=True)
        self.file = source / "main.rs"
        self.file.write_text("\n".join(HEAD))
        for command in (
            ["init", "-q", "-b", "main"],
            ["add", "-A"],
            ["-c", "user.name=gate", "-c", "user.email=gate@localhost", "commit", "-qm", "base"],
        ):
            subprocess.run(["git", "-C", str(source.parent), *command], check=True)
        self.text = "\n".join(edited(inside))
        self.file.write_text(self.text)
        git.into_src(self.win)
        git.open_in_tree(self.win, "main.rs")
        kinds = ["add", "del", "mod", "mod"] if inside else ["add", "del", "mod"]
        if not git.wait(lambda: git.git_kinds(self.win) == kinds, 6):
            raise RuntimeError(f"the editor's git marks are {git.git_kinds(self.win)}, want {kinds}")
        self.click("fn first() {")
        if folded:
            self.win.key(FOLD)
            if not git.wait(lambda: "    let a4 = 4;" not in self.rows() and "    let a4 = 44;" not in self.rows(), 3):
                raise RuntimeError("the first function did not fold")
        time.sleep(0.5)

    def rows(self) -> dict[str, tuple[int, int]]:
        """Each drawn line's top and bottom on screen."""
        line = git.landmark_line(self.win, "editor-text") or {}
        height = round(line["line_height"])
        return {
            text: (line["box"][1] + top, line["box"][1] + top + height)
            for text, top in zip(line["lines"], line["row_tops"], strict=False)
        }

    def click(self, text: str) -> None:
        top, bottom = self.rows()[text]
        left = git.landmark_line(self.win, "editor-text")["box"][0]
        self.win.move(left + 60, (top + bottom) // 2)
        self.win.x("click", "1")
        time.sleep(0.4)

    def bars(self) -> list[tuple[str, int, int]]:
        """The bars on screen from the top: colour, top and bottom (exclusive)."""
        self.win.away()
        time.sleep(0.4)
        left, top, _, height = git.landmark_line(self.win, "editor-gutter")["box"]
        column = np.asarray(self.win.shot("bars"))[top : top + height, left + 1, :3].astype(int)
        found: list[tuple[str, int, int]] = []
        for place, pixel in enumerate(column, top):
            if pixel.max() - pixel.min() <= 40:
                continue
            colour = ("red", "green", "blue")[int(pixel.argmax())]
            if found and found[-1][0] == colour and found[-1][2] == place:
                found[-1] = (colour, found[-1][1], place + 1)
            else:
                found.append((colour, place, place + 1))
        return found


def beside(bar: tuple[str, int, int], row: tuple[int, int]) -> bool:
    return abs(bar[1] - row[0]) <= SLACK and abs(bar[2] - row[1]) <= SLACK


def expected(story: Story, more: str | None = None) -> str:
    """What is wrong with the two bars of `second`; `more` names a line that may have a bar as well."""
    rows, bars, wrong = story.rows(), story.bars(), []
    for colour, text in (("blue", CHANGED), ("green", ADDED)):
        mine = [bar for bar in bars if bar[0] == colour and beside(bar, rows[text])]
        if not mine:
            wrong.append(f"no {colour} bar beside {text.strip()!r} at {rows[text]}")
        bars = [bar for bar in bars if bar not in mine]
    if more and bars and beside(bars[0], rows[more]):
        bars = bars[1:]
    if bars:
        wrong.append(f"other bars {bars}")
    return "; ".join(wrong)


def gb1(work: Path) -> str:
    with_story = Story(work, folded=False)
    try:
        return expected(with_story)
    finally:
        with_story.win.close()


def gb2(work: Path) -> str:
    story = Story(work)
    try:
        return expected(story)
    finally:
        story.win.close()


def gb3(work: Path) -> str:
    story = Story(work, inside=True)
    try:
        folded = next(text for text in story.rows() if text.startswith("fn first() {"))
        return expected(story, folded)
    finally:
        story.win.close()


def gb4(work: Path) -> str:
    story = Story(work)
    try:
        story.win.key("ctrl+End")
        if not git.wait(lambda: AFTER in story.rows() and CHANGED not in story.rows(), 3):
            return "the file did not scroll to its end"
        story.click("fn third() {")
        story.win.key(FOLD)
        if not git.wait(lambda: "    let b4 = 4;" not in story.rows() and AFTER in story.rows(), 3):
            return "the third function did not fold"
        time.sleep(0.5)
        rows, bars = story.rows(), story.bars()
        edge = rows[AFTER][0]
        height = rows[AFTER][1] - edge
        if len(bars) != 1 or bars[0][0] != "red":
            return f"bars {bars}, want one red wedge at {edge}"
        _, top, bottom = bars[0]
        if not (top < edge < bottom and bottom - top <= height / 2):
            return f"the wedge is at {top} to {bottom}, want it across {edge}, at most {height / 2:.0f} high"
        return ""
    finally:
        story.win.close()


def gb5(work: Path) -> str:
    story = Story(work)
    try:
        story.click(CHANGED)
        story.win.key("ctrl+k", "ctrl+r")
        wrong = []
        if not git.wait(lambda: "    old();" in story.rows() and CHANGED not in story.rows(), 3):
            wrong.append("the clicked line did not get HEAD's text")
        if ADDED not in story.rows():
            wrong.append("the added line went as well")
        if story.file.read_text() != story.text:
            wrong.append("the file on disk changed")
        return "; ".join(wrong)
    finally:
        story.win.close()


CHECKS: dict[str, tuple[str, Callable[[Path], str]]] = {
    "GB1": ("open", gb1),
    "GB2": ("folded", gb2),
    "GB3": ("inside", gb3),
    "GB4": ("scrolled", gb4),
    "GB5": ("revert", gb5),
}


def main() -> int:
    if git.FAULT and git.FAULT not in FAULTS:
        print(f"FAIL: unknown fault {git.FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not git.APP.is_file():
        print(f"FAIL: no boltty at {git.APP}")
        return 1
    chosen: Any = [name for name in (git.ONLY or "").split(",") if name] or FAULTS.get(git.FAULT or "", list(CHECKS))
    failed = False
    for number in chosen:
        name, check = CHECKS[number]
        work = Path(tempfile.mkdtemp(prefix="git-bars-", dir=os.environ.get("TMPDIR")))
        try:
            why = check(work)
        except Exception as error:  # noqa: BLE001  (a crash fails the check, never passes it)
            why = f"stopped: {type(error).__name__}: {error}"
        finally:
            if not git.KEEP:
                shutil.rmtree(work, ignore_errors=True)
        failed |= bool(why)
        print(f"FAIL {number} {name}: {why[:700]}" if why else f"PASS {number} {name}", flush=True)
    print("FAIL" if failed else "PASS")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
