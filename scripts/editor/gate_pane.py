#!/usr/bin/env python3
"""Gate for step W, the editor pane in boltty (editor-plan.md section 12, W1 to W10), judged from the control
record, bytes on disk, screenshots and the frame trace.

Usage: gate_pane.py [--app PATH] [--fault NAME] [--only W1|...|W10] [--keep]

Runs boltty (built with the control-faults feature) on a private Xvfb, 2000 x 1000 logical px, one terminal pane,
cursor blink off, with the window chrome gates' harness (chrome_harness.RealWindow: scratch HOME and XDG folders). The
shell starts in ~/HIH; the gate puts each file there and clicks it in the Files tree, as a person would. The corpora
come from make_corpora.py (G0).

Record contract (settled with the pane's builder, scripts/window-chrome/RECORD.md): landmarks keyed by the editor's
slot; boxes and pixel fields in device px.
  editor-pane       the pane                     editor-tabs    the 40 px strip
  editor-tab        each tab (slot*100+index), text the name; fields path, unsaved, preview, active
  editor-unsaved    the active tab's 8 px dot, 0 x 0 while saved
  editor-breadcrumb the 24 px row                editor-marks   the 12 px column, field marks
  editor-gutter     the 60 px column, fields git_bar, numbers, fold (widths, device px); the numbers part is the
                    gutter's first `numbers` px, each number right-aligned in it
  editor-text       the text area, fields first, line_height, lines (as drawn), row_tops (device px below the box's
                    top), left (device px in the window), advance, cursors ([line, column], the primary last),
                    selections, marked (IME), spans ([line, start, end, token]), frame (+1 per paint) and keys (+1 per
                    key or committed text the pane takes)
  editor-bar        the 28 px bar, text and fields position, indent, encoding, eol, language, notice
  editor-notice     a notice instead of a pane (a file that is not opened), text
  editor-find       the find widget, 430 wide; its fields are controls of kind field in group editor-find
Controls: each tab is a control of kind tab labelled with the file's name (group editor-tabs); a saved tab's end slot
is the icon-button "Close <shown path>", an unsaved tab's the 8 px dot instead (no Close control).

Expected results, fixed before the pane was built:
  W1 Today's   the stories of the retired check_editor_pane.py on the new pane, with the plan's undo grouping
     checks    (section 6):
               open:   edit.txt ("alpha\\nbeta\\n") clicked in the Files tree opens an editor beside the terminal pane
                       (editor-pane right of `pane`, same top within 1 px), its tab's "Close ~/HIH/edit.txt" recorded
                       and editor-unsaved 0 wide.
               marker: "zq" typed at line 1, column 1: editor-unsaved wider than 0, no Close control, file unchanged.
               undo:   Ctrl+Z. The plan groups typed word characters into one undo step (VS Code's grouping, section 6,
                       which replaces today's one step per key), so "zq" goes as one: line 1 is "alpha" again and the
                       cursor is back at [0, 0]. Shift+End selects "alpha" ([0, 0, 0, 5]) and "X" replaces it.
               save:   Ctrl+S writes exactly "X\\nbeta\\n"; editor-unsaved goes to 0 x 0 and "Close ~/HIH/edit.txt"
                       comes back. There is no Save button (the mockup's bar has none).
               hide:   "y" typed, then Ctrl+Shift+W hides the pane at once (decision changed by Marc's Y240 A,
                       2026-12-06; it used to refuse): within 2 s editor-pane is gone and editor-hidden says 1 file,
                       1 unsaved, with no Save / Don't save / Cancel question and the file unchanged; the palette's
                       "Show editor" brings it back with the dot shown and the file unchanged. Ctrl+Z then Ctrl+W
                       (its last tab) closes it: editor-pane and editor-hidden gone.
               idle:   0 frames drawn 1 s to 4 s after the last key.
               syntax: cursor_blink.rs drawn in the syntax gate's class colours (today's check and judging,
                       scripts/gate-q3-syntax.py), its grid from editor-text, comments at Y70's #737373.
               Also the controls gate on the main window with an editor open at scales 1 and 1.5, no loose numbers
               in the pane's sources, and boltty-edit and boltty-editor free of gpui-ce.
               Faults save-not-written, marker-stays, hide-drops-dirty.
  W2 Sizes     at scales 1 and 1.5, logical px within 1 device px: tab strip 40 high, tab 28, unsaved dot 8 x 8,
                breadcrumb 24, line height 19 (the default 13 px), gutter 60 wide (git bar 3, fold 18), marks 12,
                editor bar 28, find widget 430 with 28 high fields (Ctrl+F). The completion, hover, error card and
                Problems sizes are checked by K's gate, the outline's by S's, the review bar's and hunks' by R's.
                Fault gutter-short.
  W3 Big file  lines.rs: its first line drawn (editor-text first 0, lines[0] the file's first line) within 1 s of the
                click; Ctrl+End (Ctrl held and the frames settled first): the first frame drawn after the pane takes
                End (editor-text `keys` above its count before the key) draws line 1,500,000 with the cursor on it
                or after;
                at the end of line 750,000 (Ctrl+G, 750000, Enter, End), 50 letters typed one by one, each shown in
                editor-text, and each key's frame trace latency (its arrival to the frame presenting it) at most
                50 ms. Fault editor-full-relayout.
  W4 Escapes   escapes.txt's line 1 is drawn exactly "a␛[2Jb␇c␛]52;c;cGF3bmVk␇d<U+202E>e". The clipboard holds the
                same text after opening it as before ("kept", copied from a file of the gate's own, pasted into a new
                one). Fault escapes-raw.
  W5 IME       in an empty file, dead_acute shows marked text (editor-text marked not ""); "e" then commits exactly
                "é" (marked "" again); one Ctrl+Z takes it back to "". Fault ime-stub.
  W6 Binary,   binary.bin: editor-notice text exactly "This file is binary and is not opened." and no new pane.
     UTF-8,    latin1.txt: editor-bar's notice contains "Not valid UTF-8: read-only", and Ctrl+S leaves its sha256 as
     size      it was. A 1.5 GiB sparse file: editor-notice text exactly "This file is too big to open (over 1 GiB)."
                Fault binary-opened.
  W7 Idle      a file open and the window left alone: 0 frames in the frame trace and editor-text's frame unchanged
                over 2 s, cursor blink off. Fault blink-redraws-all.
  W8 Colours   in dark and light (the window's default themes), a file of the gate's own (TOKENS_RS, all eight tokens;
                proj/src/lib.rs has no string and no constant): for each token, the glyph pixel farthest from the
                row's background, over its letters and digits (plain: those no other token's span covers), within 8
                per channel of the mockup's value
                (mockups/editor.html); line numbers (not the cursor's line) likewise. Dark: comments #737373 and line
                numbers #525252 (Y70 B); light: comments #adadad and line numbers #c1c1c1. Fault comments-old-grey.
  W9 Saved     a file's folder made read-only: Ctrl+S leaves the file as it was, keeps the edit and its dot, and
     again      editor-notice says "saving <path>: ..."; "The file changed on disk.", which would be untrue and offers
                Reload, is not shown. The folder writable again: Ctrl+S writes exactly the edit and the dot
                goes, with nobody asked to reload. The same with another program writing the file in between: Ctrl+S
                writes nothing, the file holds the other program's bytes and the edit stays on screen.
                With the folder writable but not readable the new file is put in place and only the folder cannot be
                synced: Ctrl+S writes the edit and no notice shows, and so does the next one after a Y typed.
                Faults save-over-conflict, save-error-latches.
  W10 Pasted   the clipboard's lines go into the file with the file's own line ends: text with CRLF, with LF and with
      lines     carriage returns alone, each pasted into a file of LF and one of CRLF lines and saved.
                Fault paste-keeps-cr.

Prints one "PASS Wn name" or "FAIL Wn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import time
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
sys.path.insert(0, str(REPO / "scripts"))
sys.path.insert(0, str(HERE))
import chrome_harness
import make_corpora
from gate_work import work_folder

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
WORK = work_folder("BOLTTY_EDITOR_PANE_WORK", "editor-pane-w")
WIDE, TALL = 2000, 1000
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
}

NAMES = {
    "W1": "todays-checks",
    "W2": "sizes",
    "W3": "big-file",
    "W4": "escapes",
    "W5": "ime",
    "W6": "binary-utf8-size",
    "W7": "idle",
    "W8": "colours",
    "W9": "saved-again",
    "W10": "pasted-lines",
}
FAULTS = {
    "save-not-written": "W1",
    "marker-stays": "W1",
    "hide-drops-dirty": "W1",
    "gutter-short": "W2",
    "editor-full-relayout": "W3",
    "escapes-raw": "W4",
    "ime-stub": "W5",
    "binary-opened": "W6",
    "blink-redraws-all": "W7",
    "comments-old-grey": "W8",
    "save-over-conflict": "W9",
    "save-error-latches": "W9",
    "paste-keeps-cr": "W10",
}
EDIT_BEFORE = "alpha\nbeta\n"
# "zq" is one undo step (section 6), so Ctrl+Z gives "alpha" back and X replaces all of it.
EDIT_SAVED = "X\nbeta\n"
ESCAPES_DRAWN = "a␛[2Jb␇c␛]52;c;cGF3bmVk␇d<U+202E>e"
BINARY_NOTICE = "This file is binary and is not opened."
NOT_UTF8 = "Not valid UTF-8: read-only"
TOO_BIG = "This file is too big to open (over 1 GiB)."
BIG_SPARSE = 1536 << 20

# W8's file: every token of the eight, one line each where it can.
TOKENS_RS = """// comment words here
pub const LIMIT: u32 = 42;
fn helper() -> bool {
    let text = "string";
    text.is_empty() && true
}
"""
# The mockup's approved colours (mockups/editor.html, :root and its dark theme), by today's token names; plain text is
# the code area's --term.
COLOURS = {
    "dark": {
        "keyword": "#c586e8",
        "function": "#5e9cf0",
        "type": "#e2b64f",
        "string": "#4ec27a",
        "number": "#e89a5a",
        "constant": "#3fc4c0",
        "comment": "#737373",
        "plain": "#e8e8e8",
        "line-number": "#525252",
    },
    "light": {
        "keyword": "#805c53",
        "function": "#526b7d",
        "type": "#805e25",
        "string": "#426b4b",
        "number": "#8e552c",
        "constant": "#416e63",
        "comment": "#adadad",
        "plain": "#1f1f1f",
        "line-number": "#c1c1c1",
    },
}
CHANNEL_SLACK = 8

# Sizes in logical px (mockups/editor.html, its Sizes note).
SIZES = {
    "tab_strip": 40,
    "tab": 28,
    "dot": 8,
    "breadcrumb": 24,
    "line_height": 19,
    "gutter": 60,
    "git_bar": 3,
    "fold": 18,
    "marks": 12,
    "bar": 28,
    "find": 430,
    "find_field": 28,
}

results = {}


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


# ---------------------------------------------------------------- the window and its record


WINDOWS = iter(range(1, 1000))


def window(scale=1, **config):
    """A window in a folder of its own: a second window in the first one's folder would find its socket and locks."""
    chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = WIDE, TALL
    return chrome_harness.RealWindow(scale, WORK / f"window-{next(WINDOWS)}", APP, {**CONFIG, **config}, FAULT, KEEP)


class Reader:
    """The window's control record read incrementally: an offset into the file, the latest line of each landmark
    and screen, and every editor-text line in order. A long run's record grows to tens of megabytes, and the speed
    checks poll it every few milliseconds, so nothing is read twice."""

    def __init__(self, path):
        self.path, self.offset, self.partial = path, 0, b""
        self.landmarks, self.screens, self.texts = {}, {}, []

    def update(self):
        try:
            with self.path.open("rb") as stream:
                stream.seek(self.offset)
                data = stream.read()
        except OSError:
            return self
        self.offset += len(data)
        lines = (self.partial + data).split(b"\n")
        self.partial = lines.pop()  # the writer is still on this line
        for raw in lines:
            try:
                line = json.loads(raw)
            except ValueError:
                continue
            if line.get("record") == "landmark":
                self.landmarks[(line.get("name"), line.get("index", 0))] = line
                if line.get("name") == "editor-text":
                    self.texts.append(line)
            elif line.get("record") == "screen":
                self.screens[line.get("screen")] = line
        return self


def reader(win):
    if not hasattr(win, "reader"):
        win.reader = Reader(win.record_path)
    return win.reader.update()


def controls(win):
    return (reader(win).screens.get("main-window") or {}).get("controls", [])


def control(win, label, kind=None):
    return next((c for c in controls(win) if c["label"] == label and (kind is None or c["kind"] == kind)), None)


def lines_of(win, name):
    """{index: the latest record line} for a landmark."""
    return {index: line for (each, index), line in reader(win).landmarks.items() if each == name}


def shown(line):
    return bool(line) and any(line.get("box") or [0, 0, 0, 0])


def present(win, name):
    """The first landmark line of `name` that is drawn, or None."""
    return next((line for _, line in sorted(lines_of(win, name).items()) if shown(line)), None)


def wait(condition, timeout=4.0, step=0.05):
    deadline = time.monotonic() + timeout
    while True:
        value = condition()
        if value:
            return value
        if time.monotonic() >= deadline:
            return None
        time.sleep(step)


def click(win, box):
    x, y, w, h = box
    win.move(x + w // 2, y + h // 2)
    win.x("click", "1")
    time.sleep(0.3)


def put(win, name, data=None, source=None):
    """A file in ~/HIH: bytes, or a hard link to (else a copy of) a corpus file."""
    path = win.work / "home/HIH" / name
    path.unlink(missing_ok=True)
    if source is not None:
        try:
            os.link(source, path)
        except OSError:
            shutil.copy(source, path)
    else:
        path.write_bytes(data)
    return path


def open_file(win, name):
    """Clicks `name` in the Files tree. The row appears with the window's next look at the folder."""
    row = wait(lambda: control(win, name, "list-row"), 8)
    if row is None:
        raise Fail(f"{name} is not in the Files tree")
    win.away()
    click(win, row["box"])


def active_tab(win, name):
    """The drawn, active editor-tab line for `name`, or None."""
    return next(
        (
            line
            for line in lines_of(win, "editor-tab").values()
            if shown(line) and line.get("text") == name and line.get("active")
        ),
        None,
    )


def open_and_wait(win, name, timeout=4.0):
    open_file(win, name)
    if wait(lambda: active_tab(win, name), timeout) is None:
        raise Fail(f"{name} clicked in the Files tree: no active tab named {name!r} within {timeout:g} s")


def stable_frame(win, quiet=0.5):
    """True once editor-text's frame has not changed for `quiet` seconds."""
    frame = text(win).get("frame")
    time.sleep(quiet)
    return frame is not None and text(win).get("frame") == frame


def text(win):
    return present(win, "editor-text") or {}


def unsaved_width(win):
    line = present(win, "editor-unsaved") or (lines_of(win, "editor-unsaved").get(0) or {})
    box = line.get("box") or [0, 0, 0, 0]
    return box[2]


def close_tab(win):
    """Closes the active editor tab (Ctrl+W); the pane closes with its last tab. (Ctrl+Shift+W hides the editor.)"""
    win.key("ctrl+w")
    time.sleep(0.6)


def show_editor(win):
    win.key("ctrl+shift+p")
    win.type("Show editor")
    time.sleep(0.6)
    win.key("Return")
    return wait(lambda: present(win, "editor-pane"), 3)


# ---------------------------------------------------------------- W1


def w1_window():
    wrong = []
    with_window = window()
    win = with_window
    try:
        home = win.work / "home/HIH"
        path = put(win, "edit.txt", EDIT_BEFORE.encode())
        open_and_wait(win, "edit.txt")
        pane, editor = present(win, "pane"), present(win, "editor-pane")
        beside = bool(
            pane
            and editor
            and editor["box"][0] >= pane["box"][0] + pane["box"][2]
            and abs(editor["box"][1] - pane["box"][1]) <= 1
        )
        close_name = "Close ~/HIH/edit.txt"
        wait(lambda: control(win, close_name, "icon-button"), 2)
        if not (beside and control(win, close_name, "icon-button") and unsaved_width(win) == 0):
            raise Fail(
                f"open: editor {editor and editor['box']} beside pane {pane and pane['box']} {beside}, "
                f"{close_name!r} recorded {control(win, close_name) is not None}, dot width {unsaved_width(win)}"
            )
        win.type("zq")
        if not wait(lambda: unsaved_width(win) > 0) or control(win, close_name) or path.read_text() != EDIT_BEFORE:
            raise Fail(
                f"marker: dot width {unsaved_width(win)}, Close recorded {control(win, close_name) is not None}, "
                f"file {path.read_text()!r}"
            )
        win.key("ctrl+z")
        undone = wait(
            lambda: text(win).get("lines", [None])[0] == "alpha" and text(win).get("cursors", [None])[-1] == [0, 0], 2
        )
        if not undone:
            raise Fail(
                f"undo: after Ctrl+Z line 1 {text(win).get('lines', [None])[0]!r}, cursors {text(win).get('cursors')}"
            )
        win.key("shift+End")
        selected = wait(lambda: [0, 0, 0, 5] in (text(win).get("selections") or []), 2)
        if not selected:
            raise Fail(f"undo: Shift+End selections {text(win).get('selections')}, want [0, 0, 0, 5]")
        win.type("X")
        win.key("ctrl+s")
        if not wait(lambda: path.read_text() == EDIT_SAVED, 3):
            raise Fail(f"save: file {path.read_text()!r}, want {EDIT_SAVED!r}")
        if not wait(lambda: unsaved_width(win) == 0 and control(win, close_name, "icon-button"), 3):
            raise Fail(f"save: dot width {unsaved_width(win)}, Close back {control(win, close_name) is not None}")
        win.type("y")
        wait(lambda: unsaved_width(win) > 0)
        win.key("ctrl+shift+w")
        hidden = wait(lambda: present(win, "editor-pane") is None and present(win, "editor-hidden"), 2)
        asked = any(control(win, label, "button") for label in ("Save", "Don't save", "Cancel"))
        if (
            not hidden
            or (hidden.get("files"), hidden.get("unsaved")) != (1, 1)
            or asked
            or path.read_text() != EDIT_SAVED
        ):
            raise Fail(
                f"hide: editor-hidden {hidden}, pane drawn {present(win, 'editor-pane') is not None}, asked {asked}, "
                f"file {path.read_text()!r}"
            )
        if not show_editor(win) or not wait(lambda: unsaved_width(win) > 0, 2) or path.read_text() != EDIT_SAVED:
            raise Fail(
                f"hide: after Show editor the pane {present(win, 'editor-pane') is not None}, dot "
                f"{unsaved_width(win)}, file {path.read_text()!r}"
            )
        before = win.frame_count()
        time.sleep(1)
        start = win.frame_count()
        time.sleep(3)
        idle = win.frame_count() - start
        if idle:
            wrong.append(f"idle: {idle} frames 1-4 s after the last key ({start - before} in the first second)")
        win.key("ctrl+z")
        close_tab(win)
        closed = wait(lambda: present(win, "editor-pane") is None and present(win, "editor-hidden") is None, 3)
        if not (closed and path.read_text() == EDIT_SAVED):
            raise Fail(
                f"close: Ctrl+Z then Ctrl+W leaves the pane {present(win, 'editor-pane') is not None}, "
                f"editor-hidden {present(win, 'editor-hidden')}"
            )
        wrong.extend(syntax_story(win, home))
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    return wrong


def syntax_story(win, home):
    """Today's syntax check on the new pane: cursor_blink.rs in the syntax gate's class colours, judged by its own
    code (scripts/gate-q3-syntax.py). The grid comes from editor-text (left, advance, row_tops, line_height) instead
    of the fixture's marker blocks, which were found on the old terminal-style grid; the palette is graphite-dark's
    with comments at #737373, Y70 B's one step lighter (W8 checks the same)."""
    os.environ.setdefault("CARGO_TARGET_DIR", str(WORK / "unused-target"))
    os.environ["BOLTTY_Q3_WORK"] = str(WORK / "q3")
    spec = importlib.util.spec_from_file_location("syntax_gate", REPO / "scripts/gate-q3-syntax.py")
    syntax_gate = importlib.util.module_from_spec(spec)
    argv, sys.argv = sys.argv, [sys.argv[0]]
    spec.loader.exec_module(syntax_gate)
    sys.argv = argv
    syntax_gate.W, syntax_gate.H = WIDE, TALL
    name = "cursor_blink.rs"
    shutil.copy(syntax_gate.FIX / name, home / name)
    open_and_wait(win, name)
    win.key("ctrl+shift+b")
    time.sleep(1)
    win.away()
    area = wait(lambda: text(win).get("first") == 0 and text(win).get("row_tops") and text(win), 4)
    if not area:
        return [f"syntax: {name} is not drawn from its first line (editor-text {sorted(text(win))})"]
    time.sleep(0.5)
    area = text(win)
    geo = (area["left"], area["box"][1] + area["row_tops"][0], area["advance"], area["line_height"])
    lines = (syntax_gate.FIX / name).read_text().split("\n")
    theme = "graphite-dark"
    palette = {**syntax_gate.theme_colours(theme), "m": rgb(COLOURS["dark"]["comment"])}
    try:
        syntax_gate.check_tokens(win.shot("syntax"), geo, name, lines, syntax_gate.EXPECT[name], palette, theme)
    except syntax_gate.Fail as failure:
        return [f"syntax: {failure}"]
    return []


def w1_rest():
    """The controls gate with an editor open, loose numbers and the engine check."""
    wrong = []
    env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS")}
    env["BOLTTY_CONTROLS_WORK"] = str(WORK / "controls")
    run = subprocess.run(
        [
            sys.executable,
            str(REPO / "scripts/window-chrome/gate-controls.py"),
            "--editor",
            "--screens",
            "main-window-editor",
            "--app",
            str(APP),
            "--scales",
            "1,1.5",
        ],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if run.returncode != 0 or "PASS: controls" not in run.stdout:
        failed = [line for line in run.stdout.splitlines() if line.startswith("FAIL")][:3]
        wrong.append(f"controls gate with the editor open: {failed or run.stdout.strip()[-200:]}")
    sources = sorted((REPO / "crates/boltty/src").glob("editor_pane*.rs"))
    sources += sorted((REPO / "crates/boltty/src/editor_pane").rglob("*.rs"))
    sources.append(REPO / "crates/boltty/src/main_window/editors.rs")
    for source in (s for s in sources if s.is_file()):
        loose = subprocess.run(
            [sys.executable, str(REPO / "scripts/editor-pane/check_loose_numbers.py"), str(source)],
            capture_output=True,
            text=True,
            check=False,
        )
        if loose.returncode != 0:
            wrong.append(f"loose numbers: {(loose.stdout + loose.stderr).strip()[-200:]}")
    for crate in ("boltty-edit", "boltty-editor"):
        tree = subprocess.run(
            ["cargo", "tree", "--offline", "-e", "normal,build", "-p", crate, "--prefix", "none", "-f", "{p}"],
            cwd=REPO,
            capture_output=True,
            text=True,
            check=False,
        )
        if tree.returncode != 0:
            wrong.append(f"cargo tree -p {crate} did not run: {tree.stderr.strip()[-200:]}")
        elif any(line.startswith("gpui") for line in tree.stdout.splitlines()):
            wrong.append(f"{crate} depends on gpui-ce")
    return wrong


def w1():
    wrong = w1_window()
    if FAULT is None:
        wrong += w1_rest()
    check("W1", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W2


def near(measured, logical, scale):
    return abs(measured - logical * scale) <= 1


def w2():
    wrong = []
    for scale in (1, 1.5):
        win = window(scale)
        try:
            put(win, "edit.txt", EDIT_BEFORE.encode())
            open_and_wait(win, "edit.txt")
            win.type("z")
            wait(lambda win=win: unsaved_width(win) > 0)
            got = {}
            strip, tab, crumb = (
                present(win, "editor-tabs"),
                active_tab(win, "edit.txt"),
                present(win, "editor-breadcrumb"),
            )
            gutter, marks, bar = present(win, "editor-gutter"), present(win, "editor-marks"), present(win, "editor-bar")
            dot = present(win, "editor-unsaved")
            area = text(win)
            for name, line, part in (
                ("tab_strip", strip, 3),
                ("tab", tab, 3),
                ("breadcrumb", crumb, 3),
                ("bar", bar, 3),
                ("gutter", gutter, 2),
                ("marks", marks, 2),
            ):
                got[name] = line["box"][part] if line else None
            got["dot"] = (dot["box"][2], dot["box"][3]) if dot else None
            got["line_height"] = area.get("line_height")
            got["git_bar"] = (gutter or {}).get("git_bar")
            got["fold"] = (gutter or {}).get("fold")
            win.key("ctrl+z", "ctrl+f")
            find = wait(lambda win=win: present(win, "editor-find"), 2)
            got["find"] = find["box"][2] if find else None
            fields = [c for c in controls(win) if c.get("group") == "editor-find" and c["kind"] == "field"]
            got["find_field"] = [c["box"][3] for c in fields] or None
            for name, logical in SIZES.items():
                value = got.get(name)
                if name == "dot":
                    ok = value is not None and near(value[0], logical, scale) and near(value[1], logical, scale)
                elif name == "find_field":
                    ok = value is not None and all(near(h, logical, scale) for h in value)
                else:
                    ok = value is not None and near(value, logical, scale)
                if not ok:
                    wrong.append(f"scale {scale:g} {name} {value} device px, want {logical} x {scale:g}")
        except Fail as failure:
            wrong.append(f"scale {scale:g}: {failure}")
        finally:
            win.close()
    check("W2", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W3


def first_line_of(path):
    with path.open("rb") as stream:
        return stream.readline().rstrip(b"\n").decode()


def w3():
    wrong = []
    corpora = make_corpora.corpora()
    win = window()
    try:
        source = corpora / "lines.rs"
        put(win, "lines.rs", source=source)
        first = first_line_of(source)
        open_file(win, "lines.rs")
        started = time.monotonic()
        drawn = wait(lambda: text(win).get("first") == 0 and (text(win).get("lines") or [None])[0] == first, 5, 0.005)
        took = time.monotonic() - started
        if not drawn or took > 1.0:
            wrong.append(f"open: first line drawn {bool(drawn)} after {took:.2f} s (limit 1 s)")
        if not drawn:
            raise Fail("; ".join(wrong))
        # The window has the keyboard and its frames have settled before the key, so the refresh gpui draws when a
        # window first gets the keyboard is not taken for the key's frame.
        # Ctrl goes down first and its own frame (a modifier change) settles too: the frame counted is End's.
        win.focus_window()
        win.x("keydown", "ctrl")
        settled = wait(lambda: stable_frame(win), 3)
        if settled is None:
            win.x("keyup", "ctrl")
            raise Fail("Ctrl+End: the editor kept drawing for 3 s before the key")
        # The first frame after the key is the first editor-text line whose `keys` (+1 per key the pane takes) is above
        # the count before End: gpui passes every X key through the input method first, and a window frame that falls
        # in that gap repaints the pane before the key has reached it.
        before = text(win).get("keys", 0)
        seen = len(reader(win).texts)
        win.x("key", "End")
        win.x("keyup", "ctrl")

        def first_after():
            return next(
                (line for line in reader(win).texts[seen:] if shown(line) and line.get("keys", 0) > before),
                None,
            )

        frame = wait(first_after, 3)
        last = 1_499_999
        if frame is None:
            wrong.append("Ctrl+End: no frame drawn after the key")
        else:
            span = range(frame.get("first", 0), frame.get("first", 0) + len(frame.get("lines") or []))
            cursor = (frame.get("cursors") or [[None]])[-1][0]
            if last not in span or cursor is None or cursor < last:
                wrong.append(
                    f"Ctrl+End: the first frame after the key draws lines {span.start + 1}-{span.stop}, cursor line {cursor}"
                )
        win.key("ctrl+g")
        time.sleep(0.4)
        win.type("750000")
        # Go to line puts the cursor at column 1, as VS Code does; End takes it to the line's end, where the letters go.
        win.key("Return", "End")
        if not wait(lambda: (text(win).get("cursors") or [[None]])[-1][0] == 749_999, 3):
            raise Fail(f"Ctrl+G 750000: cursor {text(win).get('cursors')}")
        # Each letter must show in editor-text; its time is the window's own, from its frame trace: a "latency" line
        # per key, from the key's arrival to the frame that presents it (in microseconds, as today's speed check reads
        # it). Timing from the gate's side would count xdotool's own start-up under load.
        trace = win.work / "frames.csv"
        seen_trace = len(trace.read_text().splitlines())
        missing = []
        for letter in "abcdefghijklmnopqrstuvwxy" * 2:
            line_now = 749_999 - text(win).get("first", 0)
            want = ((text(win).get("lines") or [""])[line_now] if line_now >= 0 else "") + letter
            win.x("key", letter)

            def typed(want=want):
                area = text(win)
                index = 749_999 - area.get("first", 0)
                drawn_lines = area.get("lines") or []
                return 0 <= index < len(drawn_lines) and drawn_lines[index][: len(want)] == want

            if not wait(typed, 1, 0.002):
                missing.append(letter)
        time.sleep(0.5)
        latencies = {}
        for row in trace.read_text().splitlines()[seen_trace:]:
            if row.startswith("latency,"):
                fields = row.split(",")
                latencies[fields[1]] = int(fields[4]) / 1000
        slow = sorted(ms for ms in latencies.values() if ms > 50)
        if missing:
            wrong.append(f"{len(missing)} of 50 letters not drawn in editor-text within 1 s ({''.join(missing[:10])})")
        if len(latencies) < 50 or slow:
            wrong.append(
                f"{len(latencies)} keys in the frame trace (want 50), {len(slow)} over 50 ms "
                f"({', '.join(f'{ms:.0f} ms' for ms in slow[:5])})"
            )
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W3", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W4


def w4():
    wrong = []
    corpora = make_corpora.corpora()
    win = window()
    try:
        put(win, "kept.txt", b"kept\n")
        open_and_wait(win, "kept.txt")
        win.key("Home", "shift+End", "ctrl+c")
        close_tab(win)
        put(win, "escapes.txt", source=corpora / "escapes.txt")
        open_and_wait(win, "escapes.txt")
        drawn = wait(lambda: (text(win).get("lines") or [None])[0] == ESCAPES_DRAWN, 3)
        if not drawn:
            wrong.append(f"escapes.txt line 1 drawn {(text(win).get('lines') or [None])[0]!r}, want {ESCAPES_DRAWN!r}")
        close_tab(win)
        put(win, "paste.txt", b"")
        open_and_wait(win, "paste.txt")
        win.key("ctrl+v")
        pasted = wait(lambda: (text(win).get("lines") or [""])[0], 2)
        if pasted != "kept":
            wrong.append(f"the clipboard after opening escapes.txt holds {pasted!r}, want 'kept'")
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W4", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W5


def w5():
    wrong = []
    win = window()
    try:
        put(win, "ime.txt", b"")
        open_and_wait(win, "ime.txt")
        win.x("key", "dead_acute")
        marked = wait(lambda: text(win).get("marked"), 2)
        if not marked:
            wrong.append(f"after dead_acute marked {text(win).get('marked')!r}, want marked text shown")
        win.x("key", "e")
        committed = wait(lambda: text(win).get("marked") == "" and (text(win).get("lines") or [None])[0] == "é", 2)
        if not committed:
            wrong.append(
                f"after e: marked {text(win).get('marked')!r}, line 1 {(text(win).get('lines') or [None])[0]!r}, want '' and 'é'"
            )
        win.key("ctrl+z")
        undone = wait(lambda: (text(win).get("lines") or [None])[0] == "", 2)
        if not undone:
            wrong.append(f"one Ctrl+Z leaves line 1 {(text(win).get('lines') or [None])[0]!r}, want ''")
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W5", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W6


def notice_text(win):
    line = present(win, "editor-notice")
    return (line or {}).get("text")


def panes(win):
    return sum(shown(line) for line in lines_of(win, "editor-pane").values())


def w6():
    wrong = []
    corpora = make_corpora.corpora()
    win = window()
    try:
        put(win, "binary.bin", source=corpora / "binary.bin")
        open_file(win, "binary.bin")
        said = wait(lambda: notice_text(win) == BINARY_NOTICE, 3)
        if not said or panes(win) or active_tab(win, "binary.bin"):
            wrong.append(
                f"binary.bin: notice {notice_text(win)!r}, panes {panes(win)}, tab {active_tab(win, 'binary.bin') is not None}"
            )
        latin = put(win, "latin1.txt", source=corpora / "latin1.txt")
        digest = hashlib.sha256(latin.read_bytes()).hexdigest()
        open_and_wait(win, "latin1.txt")
        bar = wait(lambda: NOT_UTF8 in ((present(win, "editor-bar") or {}).get("notice") or ""), 3)
        if not bar:
            wrong.append(f"latin1.txt: bar notice {(present(win, 'editor-bar') or {}).get('notice')!r}")
        win.type("x")
        win.key("ctrl+s")
        time.sleep(1)
        if hashlib.sha256(latin.read_bytes()).hexdigest() != digest:
            wrong.append("latin1.txt changed on disk after typing and Ctrl+S")
        close_tab(win)
        huge = win.work / "home/HIH/huge.log"
        with huge.open("wb") as stream:
            stream.truncate(BIG_SPARSE)
        open_file(win, "huge.log")
        said = wait(lambda: notice_text(win) == TOO_BIG, 3)
        if not said or active_tab(win, "huge.log"):
            wrong.append(
                f"huge.log (1.5 GiB): notice {notice_text(win)!r}, tab {active_tab(win, 'huge.log') is not None}"
            )
        huge.unlink(missing_ok=True)
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W6", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W7


def w7():
    wrong = []
    win = window()
    try:
        put(win, "edit.txt", EDIT_BEFORE.encode())
        open_and_wait(win, "edit.txt")
        win.away()
        time.sleep(1)
        frames, painted = win.frame_count(), text(win).get("frame")
        time.sleep(2)
        drawn, painted_after = win.frame_count() - frames, text(win).get("frame")
        if drawn or painted_after != painted:
            wrong.append(f"idle for 2 s: {drawn} frames drawn, editor-text frame {painted} -> {painted_after}")
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W7", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W8


def hex_of(pixel):
    return "#{:02x}{:02x}{:02x}".format(*pixel)


def rgb(hex_text):
    return tuple(int(hex_text[i : i + 2], 16) for i in (1, 3, 5))


def farthest(image, x0, x1, y0, y1, background):
    """The pixel in the box farthest from the background colour."""
    best, best_distance = None, -1
    for y in range(max(0, y0), min(image.shape[0], y1)):
        for x in range(max(0, x0), min(image.shape[1], x1)):
            pixel = tuple(int(v) for v in image[y, x])
            distance = sum((a - b) ** 2 for a, b in zip(pixel, background, strict=True))
            if distance > best_distance:
                best, best_distance = pixel, distance
    return best


def band_background(image, x0, x1, y0, y1):
    counts = Counter(tuple(int(v) for v in image[y, x]) for y in range(y0, y1) for x in range(x0, x1, 2))
    return counts.most_common(1)[0][0]


def within(pixel, expected):
    return pixel is not None and all(abs(a - b) <= CHANNEL_SLACK for a, b in zip(pixel, expected, strict=True))


def colour_story(mode):
    wrong = []
    win = window(theme=mode)
    try:
        put(win, "tokens.rs", TOKENS_RS.encode())
        open_and_wait(win, "tokens.rs")
        win.away()
        area = wait(lambda: text(win).get("spans") and text(win), 4)
        if not area:
            raise Fail(f"{mode}: editor-text has no spans")
        time.sleep(0.5)
        area = text(win)
        image = win.shot(f"colours-{mode}")
        box, tops, left, advance = area["box"], area.get("row_tops") or [], area.get("left"), area.get("advance")
        height, first, drawn = area.get("line_height"), area.get("first", 0), area.get("lines") or []
        if not (tops and isinstance(left, (int, float)) and advance and height):
            raise Fail(f"{mode}: editor-text lacks row_tops, left, advance or line_height ({sorted(area)})")
        expected = COLOURS[mode]
        by_token, covered = {}, set()
        for line, start, end, token in area["spans"]:
            row = line - first
            if not 0 <= row < len(drawn) or not 0 <= row < len(tops):
                continue
            columns = [c for c in range(start, min(end, len(drawn[row]))) if drawn[row][c].isalnum()]
            covered.update((row, c) for c in range(start, end))
            if columns:
                by_token.setdefault(token, []).append((row, columns))
        # Plain text is what no other token colours: names and punctuation may carry a plain span or none.
        for row in range(min(len(drawn), len(tops))):
            columns = [c for c, ch in enumerate(drawn[row]) if ch.isalnum() and (row, c) not in covered]
            if columns:
                by_token.setdefault("plain", []).append((row, columns))
        for token in ("keyword", "function", "type", "string", "number", "constant", "comment", "plain"):
            if token not in by_token:
                wrong.append(f"{mode}: no {token} span with letters or digits")
                continue
            row, columns = max(by_token[token], key=lambda item: len(item[1]))
            y0 = round(box[1] + tops[row])
            y1 = round(y0 + height)
            background = band_background(image, round(box[0]), round(box[0] + box[2]), y0, y1)
            picks = [
                farthest(image, round(left + c * advance), round(left + (c + 1) * advance), y0, y1, background)
                for c in columns
            ]
            pick = max(picks, key=lambda p: sum((a - b) ** 2 for a, b in zip(p, background, strict=True)))
            if not within(pick, rgb(expected[token])):
                wrong.append(
                    f"{mode} {token}: glyph pixel {'#{:02x}{:02x}{:02x}'.format(*pick)}, want {expected[token]}"
                )
        gutter = present(win, "editor-gutter")
        cursor_line = (area.get("cursors") or [[0]])[-1][0]
        if not gutter or not gutter.get("numbers"):
            wrong.append(f"{mode}: editor-gutter or its numbers width missing")
        else:
            gx, numbers = round(gutter["box"][0]), round(gutter["numbers"])
            picks = []
            for row in range(min(len(tops), len(drawn))):
                if first + row == cursor_line:
                    continue
                y0 = round(box[1] + tops[row])
                y1 = round(y0 + height)
                background = band_background(image, gx, gx + numbers, y0, y1)
                picks.append(farthest(image, gx, gx + numbers, y0, y1, background))
            if not picks or not all(within(p, rgb(expected["line-number"])) for p in picks):
                found = sorted({hex_of(p) for p in picks if p})
                wrong.append(f"{mode} line numbers: glyph pixels {found}, want {expected['line-number']}")
    except Fail as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    return wrong


def w8():
    wrong = colour_story("dark") + colour_story("light")
    check("W8", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W9 and W10


def refused_save(win, name, wrong):
    """Opens ~/HIH/`name`, types X at its start and saves while its folder is read-only; returns the path.

    An untrue notice goes into `wrong`, so that the save after it is still tried."""
    path = put(win, name, b"alpha\n")
    open_and_wait(win, name)
    win.type("X")
    if not wait(lambda: (text(win).get("lines") or [""])[0] == "Xalpha" and unsaved_width(win) > 0):
        raise Fail(f"{name}: X typed shows {text(win).get('lines')}")
    path.parent.chmod(0o500)
    try:
        win.key("ctrl+s")
        said = wait(lambda: f"{name}: " in ((present(win, "editor-notice") or {}).get("text") or ""), 3)
        # Longer than the 500 ms between two looks at the open files' state on disk.
        time.sleep(1.2)
    finally:
        path.parent.chmod(0o700)
    notice = (present(win, "editor-notice") or {}).get("text")
    if not said or path.read_bytes() != b"alpha\n" or unsaved_width(win) == 0:
        raise Fail(
            f"{name}: the refused save says {notice!r}, file {path.read_bytes()!r}, dot width {unsaved_width(win)}"
        )
    if "changed on disk" in (notice or ""):
        wrong.append(f"{name}: after the refused save the window says {notice!r}, and nobody changed it")
    return path


def unsynced_save(win, name):
    """Two saves in a row of ~/HIH/`name` while its folder can be written but not opened, so not synced either."""
    path = put(win, name, b"alpha\n")
    open_and_wait(win, name)
    path.parent.chmod(0o300)
    try:
        for typed, want in (("X", b"Xalpha\n"), ("Y", b"XYalpha\n")):
            win.type(typed)
            wait(lambda: unsaved_width(win) > 0)
            win.key("ctrl+s")
            saved = wait(lambda want=want: path.read_bytes() == want and unsaved_width(win) == 0, 3)
            notice = (present(win, "editor-notice") or {}).get("text")
            if not saved or notice:
                raise Fail(
                    f"{name}: after {typed} the save leaves {path.read_bytes()!r}, want {want!r}, dot width "
                    f"{unsaved_width(win)}, notice {notice!r}"
                )
    finally:
        path.parent.chmod(0o700)
    left = [entry.name for entry in path.parent.iterdir() if entry.name.endswith(".tmp")]
    if left:
        raise Fail(f"{name}: files left in the folder: {left}")


def w9():
    wrong = []
    win = window()
    try:
        for name, other, want in (("again.txt", None, b"Xalpha\n"), ("taken.txt", b"other\n", b"other\n")):
            try:
                path = refused_save(win, name, wrong)
                if other is not None:
                    path.write_bytes(other)
                win.key("ctrl+s")
                saved = wait(lambda path=path: path.read_bytes() == b"Xalpha\n", 3)
                line = (text(win).get("lines") or [""])[0]
                dot = unsaved_width(win)
                if path.read_bytes() != want or line != "Xalpha" or bool(saved) != (dot == 0):
                    notice = (present(win, "editor-notice") or {}).get("text")
                    raise Fail(
                        f"{name}: the next save leaves {path.read_bytes()!r}, want {want!r}; line 1 {line!r}, "
                        f"dot width {dot}, notice {notice!r}"
                    )
            except Fail as failure:
                wrong.append(str(failure))
        unsynced_save(win, "unsynced.txt")
    except (Fail, chrome_harness.Fail, OSError) as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W9", not wrong, "; ".join(wrong))


def clipboard(win, data):
    """Serves `data` as the window's clipboard; the caller ends the process returned."""
    owner = subprocess.Popen(
        ["xclip", "-selection", "clipboard", "-i", "-quiet"],
        env=win.env,
        stdin=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    owner.stdin.write(data)
    owner.stdin.close()
    time.sleep(0.4)
    return owner


def w10():
    wrong = []
    win = window()
    try:
        for kind, end in (("lf", b"\n"), ("crlf", b"\r\n")):
            for clip, copied in (("crlf", b"\r\n"), ("lf", b"\n"), ("cr", b"\r")):
                name = f"{kind}-{clip}.txt"
                path = put(win, name, b"last" + end)
                open_and_wait(win, name)
                owner = clipboard(win, b"one" + copied + b"two" + copied)
                try:
                    win.key("ctrl+v")
                    wait(lambda: unsaved_width(win) > 0, 3)
                finally:
                    owner.kill()
                    owner.wait()
                win.key("ctrl+s")
                want = b"one" + end + b"two" + end + b"last" + end
                if not wait(lambda path=path, want=want: path.read_bytes() == want, 2):
                    wrong.append(f"{name}: {path.read_bytes()!r}, want {want!r}")
                close_tab(win)
    except (Fail, chrome_harness.Fail, OSError) as failure:
        wrong.append(str(failure))
    finally:
        win.close()
    check("W10", not wrong, "; ".join(wrong))


CHECKS = {"W1": w1, "W2": w2, "W3": w3, "W4": w4, "W5": w5, "W6": w6, "W7": w7, "W8": w8, "W9": w9, "W10": w10}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty at {APP}")
        return 1
    chosen = [ONLY] if ONLY else ([FAULTS[FAULT]] if FAULT else list(CHECKS))
    if WORK.exists():
        shutil.rmtree(WORK)
    WORK.mkdir(mode=0o700, parents=True)
    try:
        for number in chosen:
            try:
                CHECKS[number]()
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
                if number not in results:
                    check(number, False, f"{type(error).__name__}: {error}")
    finally:
        if not KEEP:
            shutil.rmtree(WORK, ignore_errors=True)
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
