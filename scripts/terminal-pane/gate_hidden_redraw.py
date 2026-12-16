#!/usr/bin/env python3
"""Gate: output in tabs that are not shown does not make the window draw frames that change nothing on screen.

Usage: gate_hidden_redraw.py [--app PATH] [--fault NAME] [--only R1,R2,R3] [--keep]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) in a real window (pane_gate_kit.Suite: a private
Xvfb, socket and session server) with BOLTTY_FRAME_TRACE and the control record set, so the window writes one
`frame` line per presented frame. Fifteen tabs, one pane each, side tabs on the left. Tab 0 is the visible tab (Ctrl+1
once all are open), idle at its prompt; tabs 1 to 6 are idle; tabs 7 to 14 print a numbered line every 50 ms
(`while :; do echo tick-$i; sleep 0.05; done`). Every shell has `fakeagent() { sleep 1; }` from its rc file (no command
runs for it, so no tab starts with a finished command; the harness configures `fakeagent` as an agent tool, so a
finished `fakeagent` is shown as done). The pointer is parked outside the window and no key is sent during a measurement.

While it measures, the gate reads the whole window's pixels (XGetImage on its own display connection) about every
50 ms and keeps a hash of each read. A frame "changed nothing" when the last read at least 20 ms before it and the
first read at least 80 ms after it are the same pixels.

Checks (each prints "PASS Rn name" or "FAIL Rn name: why"):

  R1 hidden quiet  From 3 s after the 8 hidden tabs start printing, for 10 s: at most 1 frame that changed nothing.
                   Measured before the fix (v2.4.0-dev.7, input-lag rig, 41 panes with 8 busy hidden panes): about
                   1.7 frames a second that no key caused, 0 with every pane idle; a window that only draws for a
                   change has 0; 1 is slack for a read that falls between two frames.
  R2 shown busy    Then tab 0 (the visible one) prints the same way for 5 s: at least 10 frames, and the window's
                   pixels differ between at least 10 pairs of consecutive reads (output on screen keeps drawing).
  R3 hidden needs  Then two hidden idle tabs each ask for the user, one after another: tab 2 rings a bell
                   (`printf '\\a'`), tab 3 sends a notification (`printf '\\033]9;gate-note\\a'`, OSC 9). After
                   each, within 3 s the side-tab-group landmarks' needs_you add up to one more than before it.
  R4 hidden unread First every printing tab is stopped (Ctrl+C in tabs 7 to 14) and the window left 3 s, so that
                   nothing else on screen changes and no other cause draws a frame. Then Ctrl+2 shows tab 1, which
                   starts one process that sleeps 4 s, prints `unread-probe` and sleeps on (python3 -c); 1 s later
                   Ctrl+1 shows tab 0 again. Before the line appears tab 1's side-tab-row (field tab 1) is not
                   unread; within 2.5 s of the line appearing in tab 1's text (the screen op) it has unread true. The
                   line finishes no command, so the mark cannot come from a finished command's redraw: it is the
                   unread mark for plain output in a hidden pane (today within 2 s, from the pane's own redraw or
                   the window's 1 s status tick; 2.5 s keeps that bound with slack).
  R5 shown fresh   Tab 7 (stopped, Ctrl+C again) prints `show-marker-$((6*7))` while hidden; 2 s later Ctrl+8
                   shows it: within 1 s the window's pixels, read by tesseract over the visible pane, hold
                   "show-marker-42" (showing a tab draws its pane as it is now, not as it was when last drawn).
  R6 hidden prompt The hidden idle tab 4 runs `sleep 1`: within 3 s of the command's end (4 s from sending it) the
                   side-tab-group landmarks' needs_you add up to one more than before it. A shell prompt after a
                   finished command counts as needs you, with a bell and a notification (Marc, Y32).
  R6b hidden failed The hidden idle tab 5 runs `sleep 1; false`: within 4 s needs_you adds up to one more than before,
                   and its side-tab-row (field tab 5) still has state "failed" and state_label "exit 1" (a failed
                   command's mark stays; needs you is added, not put in its place).
  R6c hidden done  The hidden idle tab 6 runs `fakeagent` (the function above): within 4 s needs_you adds up to one
                   more than before, and its side-tab-row has state "done" (the done mark stays too).

Planted fault (BOLTTY_CONTROL_FAULT, a build with control-faults; the run ends with "fault run: failed checks [...]"
and the check named must be among them):

  hidden-output-redraws R1   output in a pane of a tab that is not shown asks the window for a frame (as before the
                             fix).
  hidden-unread-lost R4      the status tick's unread check is left out, so a hidden pane's output never marks its
                             side tab unread (the fix taken too far).
  finished-not-needs R6, R6b, R6c   a hidden pane's prompt after a finished command does not count as needs you
                                    (today's behaviour).

Prints PASS (exit 0) or FAIL (exit 1) last.
"""

from __future__ import annotations

import base64
import ctypes
import itertools
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
for part in ("window-chrome", "side-tabs"):
    sys.path.insert(0, str(SCRIPTS / part))

import boltty_gate_app
from pane_gate_kit import Expect, PaneWindow, Suite, need, take_lock, wait
from PIL import Image

# Private displays from :300 up, away from every desktop display.
boltty_gate_app.DISPLAY_FIRST, boltty_gate_app.DISPLAY_LAST = 300, 399

GATE = "gate-hidden-redraw"
TABS = 15
SHOWN, UNREAD, BELL, NOTE, FINISHED, FAILED, DONE = 0, 1, 2, 3, 4, 5, 6
PRINTING = range(7, 15)
FRESH_TAB = 7
PROBE = "unread-probe"
# One process from start to end: its line is the only change, no program starts or ends around it.
PROBE_COMMAND = f"python3 -c 'import time; time.sleep(4); print(\"{PROBE}\", flush=True); time.sleep(600)'\r"
ASKS = ((BELL, "printf '\\a'\r"), (NOTE, "printf '\\033]9;gate-note\\a'\r"))
UNREAD_S = 2.5
QUIET_BEFORE_UNREAD_S = 3.0
FRESH_S = 1.0
MARKER = "show-marker-42"
TICKS = "i=0; while :; do i=$((i+1)); echo tick-$i; sleep 0.05; done\r"
SETTLE_S = 3.0
QUIET_S = 10.0
MAX_UNCHANGED = 1
SHOWN_S = 5.0
MIN_SHOWN_FRAMES = 10
MIN_SHOWN_CHANGES = 10
NEEDS_S = 3.0
FAULTS = {"hidden-output-redraws": "R1", "hidden-unread-lost": "R4", "finished-not-needs": "R6"}
ENDINGS = (("R6b", FAILED, "sleep 1; false\r", "failed", "exit 1"), ("R6c", DONE, "fakeagent\r", "done", "done"))
FINISHED_S = 4.0
READ_S = 0.05
BEFORE_S, AFTER_S = 0.020, 0.080
CONFIG = {"tab_style": "vertical"}
FILES = {"bashrc-extra": "fakeagent() { sleep 1; }\n"}


class XImage(ctypes.Structure):
    """The head of Xlib's XImage, as far as the pixel data and its row length."""

    _fields_ = [("width", ctypes.c_int), ("height", ctypes.c_int), ("xoffset", ctypes.c_int),
                ("format", ctypes.c_int), ("data", ctypes.c_void_p), ("byte_order", ctypes.c_int),
                ("bitmap_unit", ctypes.c_int), ("bitmap_bit_order", ctypes.c_int), ("bitmap_pad", ctypes.c_int),
                ("depth", ctypes.c_int), ("bytes_per_line", ctypes.c_int)]


class Reader:
    """Reads the window's pixels every READ_S on its own display connection; keeps (wall time, hash) per read."""

    def __init__(self, display: str, box: tuple[int, int, int, int]) -> None:
        self.box = box
        x11 = ctypes.CDLL("libX11.so.6")
        x11.XOpenDisplay.restype = ctypes.c_void_p
        x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        x11.XDefaultRootWindow.restype = ctypes.c_ulong
        x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        x11.XGetImage.restype = ctypes.POINTER(XImage)
        x11.XGetImage.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint,
                                  ctypes.c_uint, ctypes.c_ulong, ctypes.c_int]
        x11.XFree.argtypes = [ctypes.c_void_p]
        x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.x11 = x11
        self.display = x11.XOpenDisplay(display.encode())
        need(self.display, f"the pixel reader opens display {display}")
        self.root = x11.XDefaultRootWindow(self.display)
        self.reads: list[tuple[float, int]] = []
        self.stopping = threading.Event()
        self.thread = threading.Thread(target=self.run, daemon=True)
        self.thread.start()

    def run(self) -> None:
        x, y, w, h = self.box
        while not self.stopping.is_set():
            image = self.x11.XGetImage(self.display, self.root, x, y, w, h, 0xFFFFFFFF, 2)
            if image:
                head = image.contents
                value = hash(ctypes.string_at(head.data, head.bytes_per_line * h))
                self.x11.XFree(head.data)
                self.x11.XFree(image)
                self.reads.append((time.time(), value))
            self.stopping.wait(READ_S)

    def stop(self) -> None:
        self.stopping.set()
        self.thread.join(5)
        self.x11.XCloseDisplay(self.display)

    def between(self, start: float, end: float) -> list[tuple[float, int]]:
        return [read for read in self.reads if start <= read[0] <= end]

    def unchanged(self, frame: float) -> bool | None:
        """Whether the frame at `frame` left the pixels as they were; None when no read surrounds it."""
        before = [value for moment, value in self.reads if moment <= frame - BEFORE_S]
        after = [value for moment, value in self.reads if moment >= frame + AFTER_S]
        if not before or not after:
            return None
        return before[-1] == after[0]


class Trace:
    """The window's frame trace: `clock,<unix us>,0` once, then `frame,0,<us since then>` per presented frame."""

    def __init__(self, path: Path) -> None:
        self.path = path

    def frames(self) -> list[float]:
        zero, found = None, []
        for line in self.path.read_text(encoding="utf-8", errors="replace").splitlines():
            parts = line.split(",")
            if parts[0] == "clock" and len(parts) >= 2:
                zero = int(parts[1]) / 1e6
            elif parts[0] == "frame" and len(parts) >= 3 and zero is not None:
                found.append(zero + int(parts[2]) / 1e6)
        return found


def print_in(win: PaneWindow, tab: int, text: str) -> None:
    win.owner.call(3, "input", tab_id=win.pane_of(tab), data=base64.b64encode(text.encode()).decode())


def run(suite: Suite, only: set[str], results: dict[str, list[str]]) -> None:
    folder = Path(tempfile.mkdtemp(prefix="boltty-redraw-", dir=os.environ.get("TMPDIR") or "/tmp"))
    trace = Trace(folder / "frames.csv")
    try:
        with suite.window(CONFIG, extra_env={"BOLTTY_FRAME_TRACE": str(trace.path)}, files=FILES) as win:
            for _ in range(TABS - 1):
                win.new_tab()
            need(len(win.workspace()["groups"]) == TABS, f"{TABS} tabs open")
            for tab in PRINTING:
                print_in(win, tab, TICKS)
            win.x("windowfocus", "--sync", str(win.wid))
            win.key("ctrl+1")
            time.sleep(1.0)
            win.x("mousemove", "--sync", str(win.pw + 50), str(win.ph + 50))
            reader = Reader(win.env["DISPLAY"], (0, 0, win.pw, win.ph))
            try:
                measure(win, trace, reader, only, results)
            finally:
                reader.stop()
    finally:
        if not suite.keep:
            shutil.rmtree(folder, ignore_errors=True)


def measure(win: PaneWindow, trace: Trace, reader: Reader, only: set[str], results: dict[str, list[str]]) -> None:
    time.sleep(SETTLE_S)
    start = time.time()
    time.sleep(QUIET_S + AFTER_S + 0.2)
    if not only or "R1" in only:
        frames = [f for f in trace.frames() if start <= f <= start + QUIET_S]
        verdicts = [reader.unchanged(f) for f in frames]
        empty = sum(1 for v in verdicts if v is True)
        results["R1"] = [] if empty <= MAX_UNCHANGED else [
            (f"{empty} of {len(frames)} frames in {QUIET_S:g} s changed nothing on screen while only hidden tabs "
            f"printed (at most {MAX_UNCHANGED}; {sum(1 for v in verdicts if v is None)} not judged)")]
    if not only or "R2" in only:
        print_in(win, SHOWN, TICKS)
        time.sleep(1.0)
        begin = time.time()
        time.sleep(SHOWN_S)
        frames = [f for f in trace.frames() if begin <= f <= begin + SHOWN_S]
        reads = reader.between(begin, begin + SHOWN_S)
        changes = sum(1 for a, b in itertools.pairwise(reads) if a[1] != b[1])
        wrong = []
        if len(frames) < MIN_SHOWN_FRAMES:
            wrong.append(f"{len(frames)} frames in {SHOWN_S:g} s while the shown tab printed (at least "
                         f"{MIN_SHOWN_FRAMES})")
        if changes < MIN_SHOWN_CHANGES:
            wrong.append(f"the pixels changed between {changes} pairs of reads (at least {MIN_SHOWN_CHANGES})")
        results["R2"] = wrong
        print_in(win, SHOWN, "\x03")
    if not only or "R3" in only:
        wrong = []
        for tab, command in ASKS:
            before = needs_count(win)
            print_in(win, tab, command)
            if not wait(lambda before=before: needs_count(win) >= before + 1, NEEDS_S):
                wrong.append(f"tab {tab} ({command.strip()!r}): side-tab-group needs_you stayed at {needs_count(win)} "
                             f"(was {before}) for {NEEDS_S:g} s")
        results["R3"] = wrong
    if not only or "R4" in only:
        # A quiet window: with other tabs printing, their side-tab looks change every second and the frames drawn
        # for them bring the unread mark along, whatever path is meant to.
        for tab in PRINTING:
            print_in(win, tab, "\x03")
        time.sleep(QUIET_BEFORE_UNREAD_S)
        results["R4"] = hidden_unread(win)
    if not only or "R5" in only:
        print_in(win, FRESH_TAB, "\x03")
        time.sleep(0.5)
        print_in(win, FRESH_TAB, "echo show-marker-$((6*7))\r")
        time.sleep(2.0)
        win.x("windowfocus", "--sync", str(win.wid))
        win.key(f"ctrl+{FRESH_TAB + 1}")
        found = wait(lambda: MARKER.replace("-", "") in shown_text(win), FRESH_S + 2.0)
        results["R5"] = [] if found else [f"{MARKER!r} not on screen after Ctrl+{FRESH_TAB + 1} showed tab {FRESH_TAB}"]
    if not only or "R6" in only:
        before = needs_count(win)
        print_in(win, FINISHED, "sleep 1\r")
        results["R6"] = [] if wait(lambda: needs_count(win) >= before + 1, FINISHED_S) else [
            (f"tab {FINISHED} finished `sleep 1` while hidden: side-tab-group needs_you stayed at {needs_count(win)} "
            f"(was {before}) for {FINISHED_S:g} s")]

    for name, tab, command, state, label in ENDINGS:
        if only and name not in only:
            continue
        before = needs_count(win)
        print_in(win, tab, command)
        raised = wait(lambda before=before: needs_count(win) >= before + 1, FINISHED_S)
        rows = [line for line in win.lines_of("side-tab-row") if line.get("tab") == tab]
        row = rows[-1] if rows else {}
        wrong = []
        if not raised:
            wrong.append(f"tab {tab} finished {command.strip()!r} while hidden: side-tab-group needs_you stayed at "
                         f"{needs_count(win)} (was {before}) for {FINISHED_S:g} s")
        if (row.get("state"), row.get("state_label")) != (state, label):
            wrong.append(f"tab {tab}'s row: state {row.get('state')!r}, label {row.get('state_label')!r}, "
                         f"want {state!r}, {label!r}")
        results[name] = wrong

def hidden_unread(win: PaneWindow) -> list[str]:
    """R4: plain output (no finished command) in a hidden pane marks its side-tab row unread."""

    def unread() -> bool | None:
        rows = [line for line in win.lines_of("side-tab-row") if line.get("tab") == UNREAD]
        return rows[-1].get("unread") if rows else None

    def probe_shown() -> bool:
        lines = win.owner.call(4, "screen", tab_id=win.pane_of(UNREAD), history_offset=0, history_limit=1)["lines"]
        return any((line if isinstance(line, str) else line.get("text", "")).strip() == PROBE for line in lines)

    win.x("windowfocus", "--sync", str(win.wid))
    win.key(f"ctrl+{UNREAD + 1}")
    time.sleep(1.0)
    print_in(win, UNREAD, PROBE_COMMAND)
    time.sleep(1.0)
    win.key(f"ctrl+{SHOWN + 1}")
    # Until the line appears the row must not be unread: the command line was typed while the tab was shown.
    deadline = time.monotonic() + 8.0
    while not probe_shown():
        if unread() is True:
            return [f"setup: tab {UNREAD}'s row was unread before {PROBE!r} appeared (did Ctrl+{UNREAD + 1} show it?)"]
        if time.monotonic() > deadline:
            return [f"setup: {PROBE!r} did not appear in tab {UNREAD}'s text within 8 s"]
        time.sleep(0.05)
    marked = wait(lambda: unread() is True, UNREAD_S)
    if not marked:
        return [(f"tab {UNREAD}'s side-tab-row not unread within {UNREAD_S:g} s of {PROBE!r} appearing while hidden "
                f"(unread {unread()})")]
    return []


def needs_count(win: PaneWindow) -> int:
    return sum(int(line.get("needs_you") or 0) for line in win.lines_of("side-tab-group"))


def shown_text(win: PaneWindow) -> str:
    """The visible pane's text as tesseract reads the window's pixels: letters and digits only, lower case."""
    image = win.shot("fresh")
    panes = [line["box"] for line in win.lines_of("pane") if line.get("box") and line["box"][2] > 0]
    x, y, w, h = panes[0] if panes else (0, 0, win.pw, win.ph)
    crop = Image.fromarray(image[y : y + h, x : x + w].astype("uint8")).convert("L")
    crop = crop.resize((crop.width * 2, crop.height * 2), Image.LANCZOS)
    path = Path(win.work) / "fresh.png"
    crop.save(path)
    text = subprocess.run(["tesseract", str(path), "-", "--psm", "6"], capture_output=True, text=True, timeout=60,
                          check=False).stdout.lower()
    return "".join(c for c in text if c.isalnum() or c == "\n")


def main() -> int:
    args = sys.argv[1:]

    def arg(name: str) -> str | None:
        return args[args.index(name) + 1] if name in args else None

    take_lock(Path(__file__).resolve(), args)
    app = Path(arg("--app") or os.environ.get("BOLTTY_BIN") or REPO / "target/release/boltty").resolve()
    fault, keep = arg("--fault"), "--keep" in args
    only = {name for name in (arg("--only") or "").split(",") if name}
    names = {"R1": "hidden quiet", "R2": "shown busy", "R3": "hidden needs", "R4": "hidden unread",
             "R5": "shown fresh", "R6": "hidden prompt", "R6b": "hidden failed", "R6c": "hidden done"}
    if only - set(names):
        print(f"unknown checks: {sorted(only - set(names))}")
        return 2
    suite = Suite(app, fault, keep, "boltty-redraw")
    results: dict[str, list[str]] = {}
    expect = Expect()
    try:
        run(suite, only, results)
    except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
        expect.problems.append(f"HARNESS {error!r}")
    failed = []
    for name, title in names.items():
        if only and name not in only:
            continue
        wrong: list[Any] = results.get(name, expect.problems or ["not reached"])
        if wrong:
            failed.append(name)
            print(f"FAIL {name} {title}: " + "; ".join(str(w) for w in wrong)[:1500], flush=True)
        else:
            print(f"PASS {name} {title}", flush=True)
    if fault:
        print(f"fault run: failed checks {failed}", flush=True)
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
