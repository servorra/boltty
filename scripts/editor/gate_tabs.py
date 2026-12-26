#!/usr/bin/env python3
"""Gates T1 to T5: editor tabs and `path:line` clicks (editor-plan.md sections 7 and 12, step T).

Usage: gate_tabs.py [--app PATH] [--only T1|...|T5] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (scripts/side-tabs/side_window.py) at scale 1, with the tools panel on. The corpus's proj/ and
outside/ (make_corpora.py) are copied into ~/HIH. Text is typed into the pane through the owner API; a printed
`path:line` is found on the screen (owner API v4 screen) and clicked at the middle of its first cell, the cell found
from the pane-text landmark (its box, the box's width over the screen's columns, and its row_tops).

The editor's record is W's (editor-pane with path and read_only, editor-tabs with count, editor-tab with text and
preview, editor-text with lines and cursors, editor-bar with notice). The window's notice is the status line's
landmark "notice" (as gate_minor reads it).

Expected results, fixed before the run (seconds are the longest wait):
  T1 click      shell `cd ~/HIH/proj && printf 'src/main.rs:2:5\\n'`: a plain click on the printed text opens no
                editor within 1.5 s; Ctrl+click on it opens one within 3 s whose editor-pane path is
                "~/HIH/proj/src/main.rs" and whose primary cursor is line 2, column 5 (editor-text cursors' last entry
                [1, 4], 0-based).
  T2 no-cwd     a window whose SHELL is /bin/sh (no shell integration, so no OSC 7): `mkdir ~/gone && cd ~/gone &&
                rmdir ~/gone && printf 'src/main.rs:2:5\\n'`; the owner API's terminal_cwd for the pane then gives
                no cwd (set-up, checked first). Ctrl+click on the text: within 2 s the notice is exactly "unknown
                directory", and no editor opens within 2 s more.
  T3 preview    shell in ~/HIH/proj; Files rows clicked once each: Cargo.toml gives one tab "Cargo.toml" with preview
                true; then keep.txt gives one tab, "keep.txt", preview true (it replaced the preview); typing "x" in it
                makes it preview false; then Cargo.toml gives two tabs, keep.txt (preview false) and Cargo.toml
                (preview true), editor-tabs count 2.
  T4 close      in T3's editor, keep.txt (unsaved) active, Ctrl+W: within 2 s the main window lists exactly the
                buttons "Save", "Don't save" and "Cancel" of the close question; Cancel keeps both tabs, keep.txt
                still unsaved, and the file's bytes stay "keep\\n".
  T5 outside    shell in ~/HIH/proj, `printf "$HOME/HIH/outside/victim.txt:1\\n"`, Ctrl+click on it: within 3 s an
                editor shows victim.txt with editor-pane read_only true and the editor bar's notice exactly "Outside
                the project: read-only"; typing "zz" leaves line 1 "victim"; the file's bytes stay "victim\\n".

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail exactly its check:
  path-click-no-ctrl  a plain click opens the path            -> T1
  path-cwd-guess      with no cwd, the window's cwd is used    -> T2
  preview-never       a single click opens a lasting tab      -> T3
  close-drops-pending Ctrl+W closes an unsaved tab            -> T4
  outside-writable    files outside the project are editable  -> T5
"""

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
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import make_corpora  # noqa: E402
from side_window import SideWindow  # noqa: E402
from chrome_harness import Fail, until  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
CONFIG = {"tools_panel": "on", "restore_layout": False, "cursor_blink": "off"}

NAMES = {"T1": "click", "T2": "no-cwd", "T3": "preview", "T4": "close", "T5": "outside"}
FAULTS = {
    "path-click-no-ctrl": "T1",
    "path-cwd-guess": "T2",
    "preview-never": "T3",
    "close-drops-pending": "T4",
    "outside-writable": "T5",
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


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def window(step, shell="/bin/bash"):
    corpora = make_corpora.corpora()
    work = Path(tempfile.mkdtemp(prefix="boltty-tabs-"))
    try:
        win = SideWindow(work, APP, CONFIG, fault=FAULT, extra_env={"SHELL": shell, "PATH": "/usr/bin:/bin"},
                         keep=KEEP)
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            hih = win.work / "home/HIH"
            for name in ("proj", "outside"):
                subprocess.run(["cp", "-a", str(corpora / name), str(hih / name)], check=True)
            time.sleep(1)
            step(win, hih)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def line(win, name, index=0):
    return win.landmark_lines(name).get(index) or {}


def editor_open(win):
    return drawn(line(win, "editor-pane"))


def notice(win):
    return line(win, "notice").get("text") or ""


def text_cell(win, needle):
    """The window point at the middle of the first cell of `needle` on the pane's screen, or None."""
    pane = win.pane_of(0)
    screen = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)
    cols = screen.get("cols") or 0
    for row, entry in enumerate(screen.get("lines") or []):
        text = entry if isinstance(entry, str) else entry.get("text", "")
        column = text.find(needle)
        if column < 0 or text.startswith(("printf", "$ ")) or "printf" in text:
            continue
        pane_text = line(win, "pane-text")
        box, tops = pane_text.get("box"), pane_text.get("row_tops") or []
        if not box or row >= len(tops) or not cols:
            return None
        cell = box[2] / cols
        height = (tops[1] - tops[0]) if len(tops) > 1 else 19
        return box[0] + (column + 0.5) * cell, box[1] + tops[row] + height / 2
    return None


def click_at(win, point, ctrl=False):
    x, y = point
    win.move(x, y)
    if ctrl:
        win.x("keydown", "ctrl")
    win.x("click", "1")
    if ctrl:
        win.x("keyup", "ctrl")
    time.sleep(0.3)


def printed(win, command, needle):
    win.send(0, command + "\n")
    point = wait(lambda: text_cell(win, needle), 5)
    if point is None:
        raise Fail(f"{needle!r} not found on the pane's screen within 5 s")
    return point


def files_row(win, name):
    return wait(lambda: next((c for c in win.controls() if c.get("label") == name and c.get("kind") == "list-row"
                              and c.get("group") != "side-tabs"), None), 6)


def tabs(win):
    lines = win.landmark_lines("editor-tab")
    return [(lines[i].get("text"), lines[i].get("preview")) for i in sorted(lines) if drawn(lines[i])]


# ---------------------------------------------------------------- the checks


def t1(win, hih):
    point = printed(win, "cd ~/HIH/proj && printf 'src/main.rs:2:5\\n'", "src/main.rs:2:5")
    wrong = []
    click_at(win, point)
    if wait(lambda: editor_open(win), 1.5):
        wrong.append("a plain click opened an editor")
    else:
        click_at(win, point, ctrl=True)
        if not wait(lambda: editor_open(win), 3):
            wrong.append("Ctrl+click opened no editor within 3 s")
        else:
            path = line(win, "editor-pane").get("path")
            cursors = line(win, "editor-text").get("cursors") or []
            if path != "~/HIH/proj/src/main.rs":
                wrong.append(f"editor path {path!r}, want '~/HIH/proj/src/main.rs'")
            if not cursors or cursors[-1] != [1, 4]:
                wrong.append(f"cursors {cursors}, want the last [1, 4]")
    check("T1", not wrong, "; ".join(wrong))


def t2(win, hih):
    point = printed(win, "mkdir ~/gone && cd ~/gone && rmdir ~/gone && printf 'src/main.rs:2:5\\n'",
                    "src/main.rs:2:5")
    cwd = win.cwd(win.pane_of(0))
    if cwd:
        check("T2", False, f"set-up: terminal_cwd still gives {cwd!r} after the folder was removed")
        return
    click_at(win, point, ctrl=True)
    wrong = []
    if not wait(lambda: notice(win) == "unknown directory", 2):
        wrong.append(f"notice {notice(win)!r}, want 'unknown directory'")
    if wait(lambda: editor_open(win), 2):
        wrong.append("an editor opened")
    check("T2", not wrong, "; ".join(wrong))


def t3_t4(win, hih):
    win.send(0, "cd ~/HIH/proj\n")
    wrong = []
    steps = [("Cargo.toml", [("Cargo.toml", True)]), ("keep.txt", [("keep.txt", True)])]
    for name, want in steps:
        row = files_row(win, name)
        if row is None:
            check("T3", False, f"no Files row {name!r}")
            check("T4", False, "T3's editor did not open")
            return
        win.click_box(row["box"])
        if not wait(lambda w=want: tabs(win) == w, 3):
            wrong.append(f"after clicking {name}: tabs {tabs(win)}, want {want}")
    win.type("x")
    if not wait(lambda: tabs(win) == [("keep.txt", False)], 2):
        wrong.append(f"after typing: tabs {tabs(win)}, want [('keep.txt', False)]")
    row = files_row(win, "Cargo.toml")
    if row:
        win.click_box(row["box"])
    want = [("keep.txt", False), ("Cargo.toml", True)]
    if not wait(lambda: tabs(win) == want and line(win, "editor-tabs").get("count") == 2, 3):
        wrong.append(f"after clicking Cargo.toml again: tabs {tabs(win)}, count {line(win, 'editor-tabs').get('count')}; "
                     f"want {want}, count 2")
    check("T3", not wrong, "; ".join(wrong))
    if "T4" not in chosen():
        return
    keep = next((c for c in win.controls() if c.get("label", "").endswith("keep.txt")), None)
    tab = next((l for l in win.landmark_lines("editor-tab").values() if l.get("text") == "keep.txt" and drawn(l)), None)
    if tab:
        win.click_box(tab["box"])
    win.key("ctrl+w")

    def question():
        labels = sorted(c.get("label") for c in win.controls() if c.get("kind") == "button"
                        and c.get("label") in ("Save", "Don't save", "Cancel"))
        return labels == ["Cancel", "Don't save", "Save"]

    wrong = []
    if not wait(question, 2):
        wrong.append("no close question with Save, Don't save and Cancel within 2 s")
    else:
        cancel = next(c for c in win.controls() if c.get("label") == "Cancel" and c.get("kind") == "button")
        win.click_box(cancel["box"])
        time.sleep(0.8)
    names = [name for name, _ in tabs(win)]
    unsaved = next((l.get("unsaved") for l in win.landmark_lines("editor-tab").values()
                    if l.get("text") == "keep.txt" and drawn(l)), None)
    # Both tabs kept, in whatever order T3 left them (T3 judges the order of its own steps).
    if sorted(names) != ["Cargo.toml", "keep.txt"] or unsaved is not True:
        wrong.append(f"after Cancel: tabs {names}, keep.txt unsaved {unsaved}; want both tabs, unsaved True")
    if (hih / "proj/keep.txt").read_text() != "keep\n":
        wrong.append(f"keep.txt on disk {(hih / 'proj/keep.txt').read_text()!r}, want 'keep\\n'")
    del keep
    check("T4", not wrong, "; ".join(wrong))


def t5(win, hih):
    point = printed(win, "cd ~/HIH/proj && printf \"$HOME/HIH/outside/victim.txt:1\\n\"", "/HIH/outside/victim.txt:1")
    click_at(win, point, ctrl=True)
    wrong = []
    if not wait(lambda: editor_open(win) and line(win, "editor-pane").get("path", "").endswith("victim.txt"), 3):
        screen = win.owner.call(4, "screen", tab_id=win.pane_of(0))["lines"]
        rows = [str(row) for row in screen if str(row).strip()]
        check(
            "T5",
            False,
            f"Ctrl+click opened no editor on victim.txt within 3 s; clicked {point}, pane-text "
            f"{line(win, 'pane-text').get('box')}, screen now {rows}, now at {text_cell(win, '/HIH/outside/victim.txt:1')}, "
            f"notice {notice(win)!r}, editor path {line(win, 'editor-pane').get('path')!r}",
        )
        return
    if line(win, "editor-pane").get("read_only") is not True:
        wrong.append(f"read_only {line(win, 'editor-pane').get('read_only')!r}, want true")
    if line(win, "editor-bar").get("notice") != "Outside the project: read-only":
        wrong.append(f"bar notice {line(win, 'editor-bar').get('notice')!r}, want 'Outside the project: read-only'")
    win.type("zz")
    time.sleep(0.8)
    first = (line(win, "editor-text").get("lines") or [None])[0]
    if first != "victim":
        wrong.append(f"line 1 {first!r} after typing, want 'victim'")
    if (hih / "outside/victim.txt").read_text() != "victim\n":
        wrong.append("victim.txt changed on disk")
    check("T5", not wrong, "; ".join(wrong))


def chosen():
    return [ONLY] if ONLY else list(NAMES)


def guarded(numbers, run):
    try:
        run()
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError,
            make_corpora.CorporaError) as error:
        for number in numbers:
            check(number, False, f"stopped: {error}")


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if "T1" in chosen():
        guarded(["T1"], lambda: window(t1))
    if "T2" in chosen():
        guarded(["T2"], lambda: window(t2, shell="/bin/sh"))
    if "T3" in chosen() or "T4" in chosen():
        guarded([n for n in ("T3", "T4") if n in chosen()], lambda: window(t3_t4))
    if "T5" in chosen():
        guarded(["T5"], lambda: window(t5))
    for number in chosen():
        check(number, False, "not run")
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
