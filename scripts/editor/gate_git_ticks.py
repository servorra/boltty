#!/usr/bin/env python3
"""Gate G7: the editor's marks column draws a tick for every git mark (editor-plan.md section 7; the mockup's 12 px
marks column shows errors, git changes and find matches, Y67).

Usage: gate_git_ticks.py [--app PATH] [--fault NAME] [--keep]

One boltty window (built with control-faults) in the window chrome harness at scale 1, 2000 x 1000 logical px,
tab_groups "none" (the Files tree follows the pane's folder). The corpus's proj/ (make_corpora.py) is copied to
~/HIH/proj, src/main.rs written as gate_git.py's MAIN_RS_EDITED (one changed line, one added, one removed against
HEAD), the shell sent `cd proj/src`, and main.rs clicked in the Files tree.

Expected, fixed before the run: within 3 s editor-marks holds exactly three git entries, kinds add, del and mod. In a
screenshot taken then, for each entry the tick's box (the marks column's x + 6 to its right edge - 1, the entry's
`top` to `top` + 3, device px: MARK_LEFT, MARK_RIGHT and MARK_HEIGHT) holds at least 6 pixels that differ from the
column's own background by more than 48 on some channel. The background is the column's most common colour in its
lower quarter, where no line of the 9-line file is marked.

Planted fault: git-ticks-missing (the column draws no git ticks, the record still lists them) must fail G7.

Prints "PASS G7 ticks" or "FAIL G7 ticks: why", then PASS (exit 0) or FAIL (exit 1).
"""

import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
import make_corpora

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
FAULTS = {"git-ticks-missing": "G7"}
MAIN_RS_EDITED = (
    "fn main() {\n    changed;\n    let one = proj::alpha_one();\n    let two = proj::alpha_two();\n"
    "    let added = 5;\n    let beta = proj::Beta::new();\n    println!(\"{one} {two}\");\n    let _ = beta;\n}\n"
)
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
    "tab_groups": "none",
}
MARK_LEFT, MARK_RIGHT, MARK_HEIGHT = 6, 1, 3
INK, MIN_INK = 48, 6


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def landmark(win, name, index=0):
    found = None
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == name and line.get("index") == index:
            found = line
    return found


def control(win, label, kind):
    screen = win.screen("main-window") or {}
    return next((c for c in screen.get("controls", []) if c["label"] == label and c["kind"] == kind), None)


def git_marks(win):
    marks = (landmark(win, "editor-marks") or {}).get("marks") or []
    return [m for m in marks if m.get("kind") in ("add", "mod", "del")]


def check(win, work):
    project = win.work / "home/HIH/proj"
    subprocess.run(["cp", "-a", str(make_corpora.corpora() / "proj"), str(project)], check=True)
    (project / "src/main.rs").write_text(MAIN_RS_EDITED)
    win.type("cd proj/src")
    win.key("Return")
    row = wait(lambda: control(win, "main.rs", "list-row"), 8)
    if row is None:
        return "no Files row main.rs within 8 s"
    win.away()
    x, y, w, h = row["box"]
    win.move(x + w // 2, y + h // 2)
    win.x("click", "1")
    marks = wait(lambda: git_marks(win) if sorted(m["kind"] for m in git_marks(win)) == ["add", "del", "mod"] else None, 3)
    if not marks:
        return f"editor-marks' git entries {git_marks(win)}, want kinds add, del and mod"
    win.away()
    time.sleep(0.8)
    marks = git_marks(win)  # The first record of them can come before the column has its place.
    box = (landmark(win, "editor-marks") or {}).get("box")
    if not box or not any(box):
        return "no editor-marks box"
    image = win.shot("ticks")
    left, top, width, height = box
    lower = image[top + 3 * height // 4 : top + height, left + MARK_LEFT : left + width - MARK_RIGHT].reshape(-1, 3)
    background = Counter(map(tuple, lower)).most_common(1)[0][0]
    wrong = []
    for mark in marks:
        y0 = int(mark["top"])
        tick = image[y0 : y0 + MARK_HEIGHT, left + MARK_LEFT : left + width - MARK_RIGHT].reshape(-1, 3)
        ink = sum(1 for pixel in tick if max(abs(int(a) - int(b)) for a, b in zip(pixel, background)) > INK)
        if ink < MIN_INK:
            wrong.append(f"{mark['kind']} at line {mark['line']} (top {y0}): {ink} ink pixels, want {MIN_INK}")
    return "; ".join(wrong)


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty at {APP}")
        return 1
    work = Path(tempfile.mkdtemp(prefix="boltty-git-ticks."))
    win = None
    why = ""
    try:
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000
        win = chrome_harness.RealWindow(1, work, APP, CONFIG, FAULT, KEEP)
        why = check(win, work)
    except Exception as error:  # noqa: BLE001 - a crash fails the check, never passes it
        why = f"{type(error).__name__}: {error}"
    finally:
        if win is not None:
            win.close()
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    print("PASS G7 ticks" if not why else f"FAIL G7 ticks: {why}")
    print("PASS" if not why else "FAIL")
    return 0 if not why else 1


if __name__ == "__main__":
    sys.exit(main())
