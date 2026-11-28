#!/usr/bin/env python3
"""Cursor gate: the pointer's shape over the parts of boltty-gpui's main window that are not controls of the record:
terminal text, the command input, the editor's text, split dividers and a tab being dragged. The controls themselves
are checked by gate-controls.py (check "cursor"). The expected shapes are RECORD.md's "Cursor shapes".

Usage: gate-cursor.py [--scales 1,1.5] [--app PATH] [--fault NAME] [--keep]
Prints "FAIL: <check> @<scale>: expected ..., observed ..." for each failure and "ok: <check> @<scale>" for each
passed one, then "PASS: cursor" when nothing failed. Exit status 0 only on PASS.

The shape is read the way the user sees it: XFixes' cursor image on the window's private Xvfb, matched against the
Adwaita theme's images at size 24 (cursor_shape.py). The window is chrome_harness.RealWindow, with its isolation.

Checks, in this order on one window:
  terminal-text   the pointer over a shell pane's text, at a prompt: IBeam.
  command-input   the pointer over the command input under the pane: IBeam.
  terminal-mouse  the pointer over a pane running nvim with mouse=a, which captures the mouse: Arrow.
  divider         the pointer on the divider of a split right: ResizeLeftRight; of a split down: ResizeUpDown.
  tab-drag        a title-bar tab pressed and moved 12 device px, past the drag threshold, the button still held:
                  ClosedHand.
  editor-text     the pointer over the text of an editor pane (a file opened from the Files tree): IBeam.

Planted faults (--fault NAME, a boltty-gpui built with control-faults; each must fail the check named):
  mouse-mode-ibeam  the I-beam while the program captures the mouse   -> terminal-mouse
  divider-arrow     dividers show the arrow                           -> divider
  tab-drag-arrow    a tab drag keeps the arrow                        -> tab-drag
"""

import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import cursor_shape
from chrome_harness import RealWindow, until

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
FAULTS = {
    "mouse-mode-ibeam": "terminal-mouse",
    "divider-arrow": "divider",
    "tab-drag-arrow": "tab-drag",
}
SCALES = [float(v) for v in arg("--scales", "1").split(",")]
KEEP = "--keep" in ARGS
APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "startup_animation": False,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
}

FAILED, PASSED = [], []


def ok(check, scale, condition, what, expected, observed):
    if condition:
        PASSED.append((check, scale))
    else:
        FAILED.append(f"FAIL: {check} @{scale:g} {what}: expected {expected}, observed {observed}")
        print(FAILED[-1], flush=True)
    return condition


def centre(box):
    x, y, w, h = box
    return x + w // 2, y + h // 2


def landmark(win, name, index=0):
    boxes = win.landmarks().get(name) or []
    box = boxes[index] if index < len(boxes) else None
    return box if box and box[2] > 0 and box[3] > 0 else None


def controls(win):
    return (win.screen("main-window") or {}).get("controls", [])


def text_point(pane):
    """A point in a pane's text: the middle across, a third of the way down, clear of the input at its foot."""
    x, y, w, h = pane
    return x + w // 2, y + h // 3


def click(win, box):
    win.move(*centre(box))
    win.x("mousedown", "1")
    win.x("mouseup", "1")


def run(win, pointer, scale):
    def check(name, point, want, what):
        win.move(*point)
        ok(name, scale, (got := pointer.wait(want)) == want, what, want, got)

    pane = until(lambda: landmark(win, "pane"), "pane landmark")
    check("terminal-text", text_point(pane), "IBeam", "the shell pane's text")

    field = landmark(win, "command-input")
    if ok("command-input", scale, field is not None, "the command input", "a command-input landmark", "none"):
        check("command-input", centre(field), "IBeam", "the command input")

    # nvim with the mouse on: the pane's program takes the pointer, so Boltty shows the plain arrow.
    win.move(*text_point(pane))
    win.type("nvim --clean -c 'set mouse=a' notes.txt")
    win.key("Return")
    # nvim's ruler on the empty new file.
    until(lambda: win.text_count("0,0-1") >= 1, "nvim shows its ruler 0,0-1", 15)
    time.sleep(0.5)
    win.away()
    check("terminal-mouse", text_point(pane), "Arrow", "a pane running nvim with mouse=a")
    win.key("Escape")
    win.type(":qa!")
    win.key("Return")
    time.sleep(1.5)

    # A split right, then the right pane split down.
    win.key("ctrl+shift+d")
    panes = until(lambda: len(win.landmarks().get("pane") or []) >= 2 and win.landmarks()["pane"], "two panes")
    left, right = sorted(panes[:2], key=lambda b: b[0])
    check(
        "divider",
        ((left[0] + left[2] + right[0]) // 2, left[1] + left[3] // 2),
        "ResizeLeftRight",
        "the divider between two panes side by side",
    )
    win.key("ctrl+shift+e")

    def stacked():
        boxes = win.landmarks().get("pane") or []
        for a in boxes:
            for b in boxes:
                if b[1] > a[1] + a[3] // 2 and abs(a[0] - b[0]) < 4:
                    return a, b
        return None

    top, bottom = until(stacked, "two panes one over the other", 10)
    check(
        "divider",
        (top[0] + top[2] // 2, (top[1] + top[3] + bottom[1]) // 2),
        "ResizeUpDown",
        "the divider between two panes one over the other",
    )
    # Back to one pane, so the tools panel (which gives way to narrow panes) shows again for the editor below.
    win.away()
    for _ in range(2):
        win.key("ctrl+shift+w")
        time.sleep(1.0)
    until(lambda: len(win.owner.call(1, "list_tabs")["tabs"]) <= 2, "the split panes close", 10)

    # A tab pressed and moved past the drag threshold (4 logical px), the button held: the window-wide drag shape.
    tab = next((c for c in controls(win) if c["kind"] == "tab"), None)
    if ok("tab-drag", scale, tab is not None, "a title-bar tab", "a tab control", "none"):
        cx, cy = centre(tab["box"])
        win.move(cx, cy)
        win.x("mousedown", "1")
        for _ in range(3):
            win.x("mousemove_relative", "--", "4", "0")
            time.sleep(0.05)
        got = pointer.wait("ClosedHand")
        win.move(cx, cy)
        time.sleep(0.2)
        win.x("mouseup", "1")
        ok("tab-drag", scale, got == "ClosedHand", "a tab dragged 12 px with the button held", "ClosedHand", got)
        win.away()

    # An editor pane: a file of the shell's folder clicked in the Files tree.
    (win.work / "home/HIH/editor.txt").write_text("alpha\nbeta\ngamma\n")
    time.sleep(1.0)
    if not any(c["kind"] == "segment" and c["label"] == "Files" for c in controls(win)):
        win.key("ctrl+shift+b")
    files = until(
        lambda: next((c for c in controls(win) if c["kind"] == "segment" and c["label"] == "Files"), None),
        "the Files segment",
        6,
    )
    click(win, files["box"])
    row = until(
        lambda: next((c for c in controls(win) if c["kind"] == "list-row" and c["label"] == "editor.txt"), None),
        "editor.txt in the Files tree",
        6,
    )
    click(win, row["box"])
    editor = until(lambda: landmark(win, "editor-pane"), "the editor pane opens", 6)
    win.away()
    check("editor-text", text_point(editor), "IBeam", "the editor pane's text")


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: setup unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return
    for tool in ("Xvfb", "xdotool", "ffmpeg", "nvim"):
        if not shutil.which(tool):
            print(f"FAIL: setup {tool} missing")
            FAILED.append(tool)
            return
    cursor_shape.pin_theme()
    shapes = cursor_shape.Shapes()
    work = Path(tempfile.mkdtemp(prefix="boltty-cursor-gate.", dir=os.environ.get("BOLTTY_GATE_TMP") or None))
    if KEEP:
        print(f"work folder: {work}", flush=True)
    try:
        for scale in SCALES:
            win = RealWindow(scale, work, APP, CONFIG, FAULT, KEEP)
            pointer = None
            try:
                pointer = cursor_shape.Pointer(win.env["DISPLAY"], shapes)
                run(win, pointer, scale)
            finally:
                if pointer is not None:
                    pointer.close()
                win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # noqa: BLE001 - a crash of any kind still reports FAIL, never PASS
        FAILED.append(f"FAIL: gate crashed {type(e).__name__}: {e}")
        print(FAILED[-1])
    for check, scale in sorted(set(PASSED)):
        if not any(line.startswith(f"FAIL: {check} @{scale:g} ") for line in FAILED):
            print(f"ok: {check} @{scale:g}")
    if not FAILED and PASSED:
        print("PASS: cursor")
        sys.exit(0)
    sys.exit(1)
