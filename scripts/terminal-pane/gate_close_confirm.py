#!/usr/bin/env python3
"""Gates Q1 to Q17: closing a pane, a tab or the window asks first when something would be lost
(mockups/close-confirm.html and its Rules; Marc's Y131 A to Y133 A). Unsaved editor files are not checked here: they
are scripts/editor/gate_close_unsaved.py, and no window of this gate opens an editor.

Usage: gate_close_confirm.py [--app PATH] [--only Q1,Q2,...,D1,D2] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, 2000 x 1000, tools panel off, one fresh window per part of a check,
`ask_before_closing` and `close_without_asking` left at their defaults unless a check says otherwise. Commands reach
a pane through the owner API's input. ~/stand holds copies of /usr/bin/sleep named less, man, more, top, htop, btop,
less-x and ssh, so a program of that name runs without being the real one.

Record contract (to go into scripts/window-chrome/RECORD.md):
  close-question   landmark, index 0, while a close question shows: its box is the question's card; "title"; "text"
                   (the paragraph under the rows, "" for none); "rows" (a list of strings, one per thing that would
                   end, each holding the thing's name and its state line). Written with box [0,0,0,0] or not at all
                   otherwise. Shared with gate_close_unsaved.py.
  buttons          main-window controls in group "close-question", exactly two, in this order: "Keep it" (primary) and
                   "Close pane", "Close tab" or "Close window". When the question appears, the screen's "focus" is
                   Keep it's id. No other control is in the group.
  compose-box      as gate_compose_box.py reads it: a landmark per pane while its box shows, with "text"; a closed
                   box with a draft is a control "Draft · N lines" in group "compose-chip". The box opens, and closes
                   again with the keyboard in it, on Ctrl+Shift+Enter.
  settings         Settings > Terminal rows with the keys ask_before_closing (a switch, "Ask before closing") and
                   close_without_asking (a list of program names, "Close without asking"), both in
                   `--print-defaults`; the list's default is ["less","man","more","top","htop","btop"].

"Asks" means: the question is drawn within 2 s of the close; its two buttons are as above with the keyboard on Keep
it; and 5 s after the close every process it protects is alive and its pane is still listed. "Closes at once" means:
the pane is gone within 2 s and no close-question was drawn at any time from the close on.

Expected results, fixed before the run:
  Q1 command       `sleep` in the left of two panes, Ctrl+Shift+W: asks; title "Close this pane?", one row holding
                   "sleep" and "Running for"; the card lies inside that pane's box.
  Q2 other-losses  asks for each: a background job (its row holds "A background job of this shell"), a stopped job,
                   ssh, a Python prompt, `sleep | less`, and less with a background sleep.
  Q3 nothing-lost  closes at once: an idle shell, a finished command, a failed one, and each of less, man, more, top,
                   htop and btop running alone. Asks for: sleep whose argv[0] is "less", less-x, and sleep after
                   the terminal's title was set to "less".
  Q4 agents        asks, with a row naming the agent: an own-screen agent (`pi`) at its prompt; in Blocks, the fake
                   ACP agent after its turn ended, during a turn, with a permission open, and switched to the
                   Terminal view. Text typed into the Blocks prompt box and not sent is in a row too. An agent that
                   exited: the pane closes at once.
  Q5 tab           four panes (pi, sleep, a shell with a job, an idle shell), the tab's side-row ×: one question,
                   "Close the tab “NAME”?", exactly 3 rows, the text holding "1 idle shell", the card not inside any
                   one pane. Keep: all alive. Close tab: all gone. A tab of two idle shells closes at once.
  Q6 routes        each asks, and Keep it keeps the same process: Ctrl+Shift+W, the pane menu's "Close pane", the
                   palette's "Close pane", the side row's ×, and (top tabs) the title-bar tab's ×.
  Q7 keys          Enter keeps; Escape keeps; a second Ctrl+Shift+W, pressed once the question shows, closes that
                   pane and no other; Ctrl+Shift+W held 1.5 s asks and closes nothing (a held letter is first shown
                   to repeat on this display); two presses made while the session server is stopped (so before any
                   question can be complete) close nothing and leave the question.
  Q8 takes-keys    a byte logger in raw mode with mouse reporting and bracketed paste in both panes: while the
                   question lies over one, letters, Ctrl+C, Ctrl+D, a paste, a middle click, a click and a wheel
                   step on it and on the other pane reach neither logger. After Keep it, typing arrives.
  Q9 programs      while asked, the pane's program prints device queries, OSC 52, BEL, OSC 9, OSC 133 marks and a
                   title, and the owner API sends it a carriage return: 5 s later the question still shows and the
                   program runs. A running program that printed OSC 133 prompt marks still makes the close ask.
  Q10 stays-true   (a) the command ends while asked: within 3 s a row holds "Finished just now"; 5 s later the pane
                   is still listed. (b) a click on the other tab's side row makes it active while tab 0 is asked about,
                   then the user confirms (the button if it shows, else Ctrl+Shift+W once): the other tab's command lives.
                   (c) the asked pane's shell is killed: within 3 s the question is gone, and the other pane's
                   command lives 3 s later. (d) a tab is asked about and a command starts in its idle pane: within
                   3 s a row names it, and the keyboard is on Keep it.
  Q11 asked-fresh  (a) Ctrl+Shift+W as soon as a silent command's process exists: asks. (b) the session server
                   stopped (SIGSTOP): within 3 s the question, its text holding "The session server did not answer, so
                   something may still be running here."; nothing closed; then SIGCONT.
  Q12 stop-key     with the question over an ACP agent's slow turn, Ctrl+Shift+Escape: within 3 s the fake received
                   session/cancel, and the question still shows.
  Q13 window       a command and an idle ACP agent, WM_DELETE_WINDOW: the window ends within 5 s, no question; the
                   command and the agent still run.
  Q14 by-itself    `exit` and Ctrl+D in a shell with a background job whose input and output are off the terminal:
                   the pane closes, no question (a job that holds the terminal keeps its pane open today, which this
                   check leaves alone). An agent-class connection's close_tab of its own tab succeeds and of the owner's pane is refused
                   (permission_denied), neither with a question.
  Q15 last-pane    the only pane runs sleep: the text holds "This is the last pane: the window closes with it, and
                   nothing is left running."; Close pane: the window ends within 5 s and sleep is dead.
  Q16 settings     ask_before_closing false: a running sleep's pane closes at once. sleep added to
                   close_without_asking: closes at once. htop taken off it: htop asks. --print-defaults holds both
                   defaults; with a changed list, Settings > Terminal's row has "Reset to default", which takes the
                   key out of the file, after which sleep asks again. After a confirmed close the next one asks
                   again.
  Q17 hostile      a command of over 5,000 characters holding ESC, BEL and U+202E: no title, text or row holds a
                   control character or U+202E; the card is under 500 px high and both buttons are inside the window.
                   A tab of 12 busy panes: 12 rows, the card and both buttons inside the window.
  Q18 pane-joins   side tabs, two tabs; the pointer comes to rest on tab 0's ×. Its tab then gets a second pane through
                   the owner API, and 2.5 s later the × is clicked with no pointer move in between. (a) an idle shell
                   joined by a running sleep: asks, one row, the sleep; (b) a running sleep joined by an idle shell:
                   asks, one row, and the text counts "1 idle shell". Both: "Close the tab “NAME”?"; Close tab ends both
                   panes and leaves tab 1.
                   Then three tabs that look alike (same folder, one idle shell each), the pointer at rest on the
                   second's ×: (c) the second and the third swap places through the owner API; (d) the second is closed
                   through it. The × is clicked with the window's process stopped, so that press and release reach it
                   together, with no frame in between: the tab that is second now closes, and no other.

Drafts (the mockup's "A compose draft, or text in an agent's prompt box, not sent: yes"; "It does ask about what
lives only in the window: compose drafts"). A draft's row holds "Compose draft", its line count, "not sent" and its
first line, as the mockup draws it: 'Compose draft' / '2 lines, not sent: "gate draft one…"'.
  D1 draft         (a) pi at its prompt with a two-line draft in a closed box, Ctrl+Shift+W: asks; "Close this pane?",
                   exactly two rows, one for the draft and one naming pi. (b) a program on the list (less) with a
                   one-line draft, the box left open and the keyboard in the terminal: asks, exactly one row, the
                   draft's. (c) the same with the draft typed and deleted again: closes at once. (d) an idle shell
                   whose box was given text and closed: closes at once (a shell's box and input are one text, and a
                   shell at its prompt is not asked about). (e) ask_before_closing false, less with a draft: closes
                   at once.
  D2 window-draft  (a) tab 0: a two-line draft over less, beside a running sleep; tab 1, active: pi with a one-line
                   draft. WM_DELETE_WINDOW: asks "Close the window?", exactly two rows, both drafts (no row for the
                   sleep, less or pi), buttons "Keep it" and "Close window"; after 5 s the window and all processes
                   still run. (b) Keep it: the window stays and tab 0's pane still shows "Draft · 2 lines". (c)
                   WM_DELETE_WINDOW again, "Close window": the window ends within 5 s; sleep and pi still run 2 s
                   later. (d) a window whose only draft was typed and deleted again: WM_DELETE_WINDOW ends it within
                   5 s with no question.

Prints one "PASS Xn name" or "FAIL Xn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults (BOLTTY_CONTROL_FAULT, the window). Each must fail the check listed for it; one that breaks a
behaviour other checks rest on (running-closes, key-unasked) fails those too.
  Q1 running-closes shade-covers-all      Q2 jobs-ignored any-listed-silences
  Q3 idle-asks list-by-prefix list-by-title      Q4 idle-agent-closes blocks-agent-ignored
  Q5 one-question-per-pane idle-listed    Q6 key-unasked menu-unasked palette-unasked side-x-unasked title-x-unasked
  Q7 enter-closes repeat-closes second-press-ignored early-press-closes
  Q8 keys-pass-through mouse-passes-through      Q9 trusts-prompt-marks
  Q10 closes-when-finished closes-focused-instead question-outlives-pane
  Q11 stale-view silent-server-closes catch-up-waits
  Q12 stop-held-by-question      Q13 window-close-asks window-close-kills
  Q14 exit-asks socket-close-asks         Q15 last-pane-kept-running
  Q16 setting-ignored list-ignored answer-remembered                     Q17 label-raw buttons-pushed-out
  Q18 side-close-remembers
  D1 draft-ignored empty-draft-asks draft-ignores-setting
  D2 window-draft-ignored window-lists-commands hidden-draft-forgotten
draft-ignored and empty-draft-asks change what counts as a draft for every close, the window's too, so each fails
D1 and D2.
"""

import base64
import contextlib
import ctypes
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Conn, Fail, until
from side_window import SideWindow

chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

PYTHON = "/usr/bin/python3"
FAKE = REPO / "scripts/agent-view/fake_acp_agent.py"
AGENT = "claude"
ASKED_SECONDS = 2.0
STAYS_SECONDS = 5.0
# Each window keeps its own current tab and focus, which a workspace_set from a connection naming no client does not
# move, so the gate moves them as a person does and then lets the window settle this long.
FOCUS_SETTLE = 0.4
GONE_SECONDS = 2.0
SILENT_TEXT = "The session server did not answer, so something may still be running here."
LAST_TEXT = (
    "This is the last pane: the window closes with it, and nothing is left running."
)
QUIET = ["less", "man", "more", "top", "htop", "btop"]
STAND_INS = [*QUIET, "less-x", "ssh"]
TAB_TITLE = re.compile(r"^Close the tab “(.+)”\?$")

# A program that logs every byte its terminal gets, with the mouse reported and pastes bracketed.
LOGGER = """\
import os, sys, tty
tty.setraw(0)
os.write(1, b"\\x1b[?1000h\\x1b[?1006h\\x1b[?2004h")
with open(sys.argv[1], "ab", buffering=0) as log:
    open(sys.argv[1] + ".ready", "w").close()
    while True:
        data = os.read(0, 1024)
        if not data:
            break
        log.write(data)
"""
# A program that keeps printing everything a terminal program can say to a window.
CHATTER = """\
import sys, time
ALL = ("\\x1b[c\\x1b[6n\\x1b]52;c;ZXZpbA==\\x07\\x07\\x1b]9;note\\x07"
       "\\x1b]133;D;0\\x07\\x1b]133;A\\x07\\x1b]133;B\\x07\\x1b]133;C\\x07\\x1b]0;less\\x07")
while True:
    sys.stdout.write(ALL)
    sys.stdout.flush()
    time.sleep(0.2)
"""
# A program that claims once that the shell is back at its prompt, then goes on running.
MARKS = """\
import sys, time
sys.stdout.write("\\x1b]133;D;0\\x07\\x1b]133;A\\x07$ \\x1b]133;B\\x07")
sys.stdout.flush()
time.sleep(600)
"""

NAMES = {
    "Q1": "command",
    "Q2": "other-losses",
    "Q3": "nothing-lost",
    "Q4": "agents",
    "Q5": "tab",
    "Q6": "routes",
    "Q7": "keys",
    "Q8": "takes-keys",
    "Q9": "programs",
    "Q10": "stays-true",
    "Q11": "asked-fresh",
    "Q12": "stop-key",
    "Q13": "window",
    "Q14": "by-itself",
    "Q15": "last-pane",
    "Q16": "settings",
    "Q17": "hostile",
    "Q18": "pane-joins",
    "D1": "draft",
    "D2": "window-draft",
}
FAULTS = {
    "side-close-remembers": "Q18",
    "running-closes": "Q1",
    "shade-covers-all": "Q1",
    "jobs-ignored": "Q2",
    "any-listed-silences": "Q2",
    "idle-asks": "Q3",
    "list-by-prefix": "Q3",
    "list-by-title": "Q3",
    "idle-agent-closes": "Q4",
    "blocks-agent-ignored": "Q4",
    "one-question-per-pane": "Q5",
    "idle-listed": "Q5",
    "key-unasked": "Q6",
    "menu-unasked": "Q6",
    "palette-unasked": "Q6",
    "side-x-unasked": "Q6",
    "title-x-unasked": "Q6",
    "enter-closes": "Q7",
    "repeat-closes": "Q7",
    "second-press-ignored": "Q7",
    "early-press-closes": "Q7",
    "keys-pass-through": "Q8",
    "mouse-passes-through": "Q8",
    "trusts-prompt-marks": "Q9",
    "closes-when-finished": "Q10",
    "closes-focused-instead": "Q10",
    "question-outlives-pane": "Q10",
    "stale-view": "Q11",
    "silent-server-closes": "Q11",
    "catch-up-waits": "Q11",
    "stop-held-by-question": "Q12",
    "window-close-asks": "Q13",
    "window-close-kills": "Q13",
    "exit-asks": "Q14",
    "socket-close-asks": "Q14",
    "last-pane-kept-running": "Q15",
    "setting-ignored": "Q16",
    "list-ignored": "Q16",
    "answer-remembered": "Q16",
    "label-raw": "Q17",
    "buttons-pushed-out": "Q17",
    "draft-ignored": "D1 D2",
    "empty-draft-asks": "D1 D2",
    "draft-ignores-setting": "D1",
    "window-draft-ignored": "D2",
    "window-lists-commands": "D2",
    "hidden-draft-forgotten": "D2",
}
# What a check can end in when the window does not do what it expects: each is that check's failure, never the gate's.
ERRORS = (
    AttributeError,
    Fail,
    KeyError,
    IndexError,
    TypeError,
    ValueError,
    OSError,
    RuntimeError,
    subprocess.SubprocessError,
)
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def wait(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def inside(box, outer, slack=1):
    x, y, w, h = box
    ox, oy, ow, oh = outer
    return (
        x >= ox - slack
        and y >= oy - slack
        and x + w <= ox + ow + slack
        and y + h <= oy + oh + slack
    )


# ---------------------------------------------------------------- processes, read from /proc


def process(pid):
    """(parent pid, state) of `pid`, or None once it is gone."""
    try:
        text = Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return None
    fields = text[text.rindex(")") + 2 :].split()
    return int(fields[1]), fields[0]


def alive(pid):
    found = process(pid)
    return found is not None and found[1] not in "ZX"


def argv_of(pid):
    try:
        data = Path(f"/proc/{pid}/cmdline").read_bytes()
    except OSError:
        return []
    return [part.decode("utf-8", "replace") for part in data.split(b"\0")[:-1]]


def descends(pid, ancestor):
    for _ in range(64):
        if pid == ancestor:
            return True
        found = process(pid)
        if not found or found[0] <= 1:
            return False
        pid = found[0]
    return False


# ---------------------------------------------------------------- the window


def config(**extra):
    return {
        "tab_style": "vertical",
        "tools_panel": "off",
        "new_window_panes": 1,
        "restore_layout": False,
        "animations": False,
        "cursor_blink": "off",
        **extra,
    }


class Window:
    """One side tabs window with the stand-in programs; its helpers speak in panes (the server's tab ids)."""

    def __init__(self, settings=None):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-ask-"))
        self.started = []
        env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
        try:
            self.win = SideWindow(
                self.work,
                APP,
                settings or config(),
                fault=FAULT,
                extra_env=env,
                keep=KEEP,
            )
        except BaseException:
            shutil.rmtree(self.work, ignore_errors=True)
            raise
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.home = self.win.work / "home"
        stand = self.home / "stand"
        stand.mkdir()
        for name in STAND_INS:
            shutil.copy2("/usr/bin/sleep", stand / name)
        for name, text in (("logger", LOGGER), ("chatter", CHATTER), ("marks", MARKS)):
            (stand / f"{name}.py").write_text(text)
        until(
            lambda: (self.win.cwd(self.focused()) or "").endswith("/HIH"), "the first shell", 20
        )

    def close(self):
        server = self.win.server
        if server:
            # A check may leave the server stopped; it must run again to end.
            with contextlib.suppress(ProcessLookupError):
                os.kill(server, signal.SIGCONT)
        try:
            self.win.close()
        finally:
            for pid, command in self.started:
                # Only what this window's own check started, and only while it still is that program.
                if alive(pid) and argv_of(pid) == command:
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(pid, signal.SIGKILL)
            if not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)

    # panes and tabs

    def listed(self):
        """The server's panes; none once the window has ended and taken its server's socket with it."""
        try:
            tabs = self.win.owner.call(1, "list_tabs")["tabs"]
        except (OSError, ValueError):
            if self.win.process.poll() is None:
                raise
            return []
        return [t.get("tab_id", t.get("id")) if isinstance(t, dict) else t for t in tabs]

    def focused(self):
        space = self.win.workspace()
        return space["groups"][space["active"]]["focus"]

    def leaves(self, tab=None):
        """The panes of tab `tab` (the tab the window shows when None) in reading order."""

        def walk(layout):
            if "Leaf" in layout:
                return [layout["Leaf"]]
            split = layout["Split"]
            return walk(split["first"]) + walk(split["second"])

        space = self.win.workspace()
        return walk(space["groups"][self.shown_tab() if tab is None else tab]["layout"])

    def pane_box(self, pane):
        return self.win.landmark_box("pane", self.leaves().index(pane))

    def tab_boxes(self):
        """{tab index: box} of the window's tabs: the side rows, or the title-bar tabs with top tabs."""
        side = {tab: line["box"] for tab, line in self.win.rows_by_tab().items() if drawn(line)}
        if side:
            return side
        tabs = sorted((c for c in self.controls() if c.get("kind") == "tab"), key=lambda c: c["box"][0])
        return {place: c["box"] for place, c in enumerate(tabs)}

    def shown_tab(self):
        """The tab the window shows: the one whose side row or title-bar tab is checked."""
        # The rows and the controls are read one after the other: while rows move, the two do not match.
        end = time.monotonic() + 2
        while time.monotonic() < end:
            boxes = self.tab_boxes()
            for c in self.controls():
                if c.get("checked") and (c.get("group") == "side-tabs" or c.get("kind") == "tab"):
                    for tab, box in boxes.items():
                        if box == c["box"]:
                            return tab
            time.sleep(0.05)
        raise Fail("no tab is drawn as the current one")

    def pane_focused(self, pane):
        """Whether the window draws `pane` as focused: its side row says so, else the command input lies in it."""
        rows = [line for line in self.win.landmark_lines("side-pane-row").values() if drawn(line)]
        if rows:
            return any(line.get("pane") == pane and line.get("focused") for line in rows)
        line = self.win.landmark_lines("command-input").get(0)
        return drawn(line) and inside(line["box"], self.pane_box(pane))

    def focus(self, tab, pane=None):
        """Shows tab `tab` and focuses `pane` in it (when given) as a person does: a click on the tab's side row or
        title-bar tab, then a click near the top of the pane; returns once the window draws them so."""
        if self.shown_tab() != tab:
            self.win.click_box(until(lambda: self.tab_boxes().get(tab), f"tab {tab}'s row", 5))
            until(lambda: self.shown_tab() == tab, f"tab {tab} shown", 5)
        if pane is not None and len(self.leaves(tab)) > 1 and not self.pane_focused(pane):
            x, y, width, height = self.pane_box(pane)
            self.win.move(x + width / 2, y + min(40, height / 4))
            time.sleep(0.15)
            self.win.x("click", "1")
            until(lambda: self.pane_focused(pane), f"pane {pane} focused", 5)
        time.sleep(FOCUS_SETTLE)

    def split(self, key="ctrl+shift+d"):
        """Splits the focused pane and returns the new pane, its shell ready."""
        before = set(self.listed())
        self.keys(key)
        new = until(lambda: set(self.listed()) - before, "a split opens", 15).pop()
        until(lambda: (self.win.cwd(new) or "").endswith("/HIH"), "the split's shell", 20)
        time.sleep(0.4)
        return new

    def new_tab(self):
        index = self.win.new_tab()
        time.sleep(0.4)
        return self.win.pane_of(index)

    # shells and programs

    def send(self, pane, text):
        data = base64.b64encode(text.encode()).decode()
        self.win.owner.call(3, "input", tab_id=pane, data=data)

    def own(self, pid):
        """Notes `pid` as started by this window's check, to be ended with it."""
        self.started.append((pid, argv_of(pid)))

    def find(self, marker):
        """The processes below this window's server with `marker` in an argument."""
        return [
            int(entry.name)
            for entry in Path("/proc").iterdir()
            if entry.name.isdigit()
            and any(marker in a for a in argv_of(int(entry.name)))
            and descends(int(entry.name), self.win.server)
        ]

    def run(self, pane, command, marker, settle=1.2):
        """Types `command` into `pane` and returns the process whose arguments hold `marker`, once it runs."""
        self.send(pane, command + "\n")
        found = until(lambda: self.find(marker), f"{marker!r} runs", 10)
        for pid in found:
            self.own(pid)
        time.sleep(settle)
        return found[0]

    def idle(self, pane, command):
        """Runs a command that ends, and waits until the shell has run what follows it."""
        flag = self.home / f"done-{time.monotonic_ns()}"
        self.send(pane, f"{command}; : > {flag}\n")
        until(flag.exists, f"{command!r} ends", 10)
        time.sleep(1.0)

    def shell_pid(self, pane):
        out = self.home / f"shell-{pane}"
        self.send(pane, f"echo $$ > {out}\n")
        until(lambda: out.exists() and out.read_text().strip(), "the shell's pid", 10)
        time.sleep(0.6)
        return int(out.read_text())

    def logger(self, pane, name):
        log = self.home / f"{name}.bytes"
        pid = self.run(pane, f"{PYTHON} ~/stand/logger.py {log}", str(log))
        until((self.home / f"{name}.bytes.ready").exists, "the logger is ready", 10)
        return pid, log

    # input to the window

    def keys(self, *keys):
        self.win.x("windowfocus", "--sync", self.win.wid)
        self.win.key(*keys)

    def close_key(self):
        self.keys("ctrl+shift+w")

    # the record

    def controls(self):
        return (self.win.screen("main-window") or {}).get("controls", [])

    def question(self):
        line = self.win.landmark_lines("close-question").get(0)
        return line if drawn(line) else None

    def mark(self):
        return len(self.win.records())

    def asked_since(self, mark):
        return any(
            line.get("name") == "close-question" and drawn(line)
            for line in self.win.records()[mark:]
        )

    def buttons(self):
        found = [c for c in self.controls() if c.get("group") == "close-question"]
        return sorted(found, key=lambda c: (c["box"][1], c["box"][0]))

    def on_keep(self):
        screen = self.win.screen("main-window") or {}
        return any(
            c.get("label") == "Keep it" and c.get("id") == screen.get("focus")
            for c in self.buttons()
        )

    def press(self, label):
        button = wait(
            lambda: next((c for c in self.buttons() if c.get("label") == label), None),
            ASKED_SECONDS,
        )
        if button is None:
            raise Fail(f"no {label!r} button in the close question")
        self.win.click_box(button["box"])

    def keep(self):
        self.press("Keep it")
        until(lambda: self.question() is None, "Keep it takes the question away", 3)
        time.sleep(0.4)

    def gone(self, pane, seconds=GONE_SECONDS):
        return wait(lambda: pane not in self.listed(), seconds)

    # the two verdicts

    def asks(
        self, pids, panes, rows=(), title="Close this pane?", close="Close pane",
        count=None, stays=STAYS_SECONDS, since=None,
    ):
        """What is wrong with the question after a close (the module docstring's "asks")."""
        since = time.monotonic() if since is None else since
        line = wait(self.question, ASKED_SECONDS)
        if not line:
            lost = [p for p in panes if p not in self.listed()]
            return [
                f"no close-question within {ASKED_SECONDS:g} s"
                + (", and the pane closed" if lost else "")
            ]
        wrong = []
        shown = line.get("title", "")
        ok = title.match(shown) if isinstance(title, re.Pattern) else shown == title
        if not ok:
            wrong.append(f"title {shown!r}")
        listed = line.get("rows") or []
        for want in rows:
            if not any(re.search(want, row, re.IGNORECASE | re.DOTALL) for row in listed):
                wrong.append(f"no row matching {want!r} in {listed}")
        if count is not None and len(listed) != count:
            wrong.append(f"{len(listed)} rows {listed}, want {count}")
        labels = [c.get("label") for c in self.buttons()]
        if labels != ["Keep it", close]:
            wrong.append(f"buttons {labels}, want ['Keep it', {close!r}]")
        elif not wait(self.on_keep, 1):
            wrong.append("the keyboard does not start on Keep it")
        time.sleep(max(0.0, stays - (time.monotonic() - since)))
        dead = [pid for pid in pids if not alive(pid)]
        if dead:
            wrong.append(f"processes ended with no answer: {dead}")
        lost = [p for p in panes if p not in self.listed()]
        if lost:
            wrong.append(f"panes closed with no answer: {lost}")
        return wrong

    def closes_at_once(self, pane, act, what):
        mark = self.mark()
        act()
        wrong = []
        if not self.gone(pane):
            wrong.append(f"{what}: the pane did not close within {GONE_SECONDS:g} s")
        time.sleep(0.3)
        if self.asked_since(mark):
            wrong.append(f"{what}: a close-question was drawn")
        return wrong

    # routes

    def side_x(self, place=0):
        # The tab's own row: the side column also has a row for each project's header.
        rows = until(lambda: self.win.rows_by_tab().get(place), f"tab {place}'s side row", 5)
        self.hover_close(rows["box"])

    def title_x(self, place=0):
        tabs = until(
            lambda: sorted(
                (c for c in self.controls() if c.get("kind") == "tab"),
                key=lambda c: c["box"][0],
            ),
            "title-bar tabs",
            5,
        )
        self.hover_close(tabs[place]["box"])

    def hover_close(self, box):
        self.win.click_box(self.close_button(box)["box"])

    def close_button(self, box):
        """The × of the tab drawn in `box`, with the pointer on that tab."""
        x, y, w, h = box
        self.win.move(x + w / 3, y + h / 2)
        time.sleep(0.4)

        def button():
            for c in self.controls():
                cx, cy, cw, ch = c["box"]
                if (c.get("label") or "").startswith("Close ") and inside(
                    [cx + cw / 2, cy + ch / 2, 0, 0], box, 2
                ):
                    return c
            return None

        return until(button, "the tab's close button", 3)

    def right_click(self, pane):
        x, y, w, h = self.pane_box(pane)
        self.win.move(x + w / 2, y + h / 3)
        time.sleep(0.15)
        self.win.x("click", "3")

    def pane_menu(self, pane):
        self.right_click(pane)

        def item():
            screen = self.win.screen("context-menu") or {}
            if not screen.get("popover"):
                return None
            return next(
                (c for c in screen.get("controls", []) if c.get("label") == "Close pane"),
                None,
            )

        self.win.click_box(until(item, "the pane menu's Close pane", 3)["box"])

    def palette_close(self):
        self.keys("ctrl+shift+p")
        until(
            lambda: (self.win.screen("palette") or {}).get("popover"),
            "the palette opens",
            3,
        )
        self.win.type("Close pane")
        time.sleep(0.5)
        self.win.key("Return")

    # agents

    def landmark_text(self, name):
        return any(drawn(line) for line in self.win.landmark_lines(name).values())

    def agent(self, pane, scenario, prompt="Go"):
        """Starts the fake ACP agent on `pane` (Blocks) and returns (its process, its log's path)."""
        log = self.home / f"agent-{pane}.log"
        argv = [PYTHON, str(FAKE), "--scenario", str(scenario), "--log", str(log)]
        owner = self.win.owner
        owner.call(3, "agent_tool_set", tab_id=pane, name=AGENT)
        owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(self.home / "HIH"), name=AGENT)
        pid = until(lambda: self.find(str(log)), "the fake agent runs", 10)[0]
        self.own(pid)
        until(lambda: self.landmark_text("agent-strip"), "the pane turns to Blocks", 5)
        if prompt is not None:
            owner.call(4, "agent_prompt", tab_id=pane, text=prompt)
            until(
                lambda: log.exists() and "session/prompt" in log.read_text(errors="replace"),
                "the agent gets the prompt",
                10,
            )
        time.sleep(1.5)
        return pid, log

    def scenario(self, name, turns):
        path = self.home / f"{name}.json"
        path.write_text(json.dumps({"about": name, "turns": turns}))
        return path


LONG_TURN = [[{"say_repeat": {"count": 3000, "every_ms": 20, "text": "step {i} "}}]]


@contextlib.contextmanager
def opened(settings=None):
    window = Window(settings)
    try:
        yield window
    finally:
        window.close()


def start_pi(w, pane):
    """Starts the stand-in agent `pi` (~/bin/pi, on the shell's PATH) in `pane` and returns its process."""
    w.send(pane, "pi\n")
    pid = until(lambda: [p for p in w.find("pi") if argv_of(p) == ["pi"]], "pi runs", 10)[0]
    w.own(pid)
    return pid


def two_panes(w):
    """(left, right) panes of tab 0, the left one focused."""
    left = w.focused()
    right = w.split()
    w.focus(0, left)
    return left, right


def part(wrong, name, body, settings=None):
    """Runs one part of a check in a window of its own, prefixing what was wrong with the part's name."""
    try:
        with opened(settings) as w:
            found = body(w)
    except ERRORS as error:
        found = [f"stopped: {type(error).__name__}: {error}"]
    wrong += [f"({name}) {item}" for item in found]


# ---------------------------------------------------------------- the checks


def q1(wrong):
    def body(w):
        left, right = two_panes(w)
        pid = w.run(left, "sleep 600.11", "600.11")
        pane_box = w.pane_box(left)
        w.close_key()
        found = w.asks([pid], [left, right], rows=[r"sleep.*Running for|Running for.*sleep"], count=1)
        line = w.question()
        if line and not inside(line["box"], pane_box):
            found.append(f"the card {line['box']} is not inside the asked pane {pane_box}")
        return found

    part(wrong, "command", body)


def one_loss(command, marker, rows, before=None):
    def body(w):
        left, right = two_panes(w)
        pid = w.run(left, command, marker)
        if before:
            before(w, left, pid)
        w.close_key()
        return w.asks([pid], [left, right], rows=rows)

    return body


def stop_job(w, pane, pid):
    w.send(pane, "\x1a")
    until(lambda: (process(pid) or (0, ""))[1] == "T", "the job stops", 5)
    time.sleep(1.0)


def q2(wrong):
    part(wrong, "background job", one_loss(
        "sleep 600.21 &", "600.21", ["A background job of this shell"]))
    part(wrong, "stopped job", one_loss("sleep 600.22", "600.22", ["sleep"], stop_job))
    part(wrong, "ssh", one_loss("~/stand/ssh 600.23", "600.23", ["ssh"]))
    part(wrong, "python prompt", one_loss(
        f"{PYTHON} -i -c 'kept = 60024'", "kept = 60024", ["python"]))
    part(wrong, "sleep | less", one_loss(
        "sleep 600.25 | ~/stand/less 600.26", "600.25", ["sleep"]))
    part(wrong, "less and a job", one_loss(
        "sleep 600.27 & ~/stand/less 600.28", "600.27", ["sleep"]))


def q3(wrong):
    def silent(w):
        found = []
        base = w.focused()
        cases = [("an idle shell", None), ("a finished command", "true"), ("a failed command", "false")]
        cases += [(name, name) for name in QUIET]
        for number, (what, command) in enumerate(cases):
            pane = w.split()
            if command in QUIET:
                w.run(pane, f"~/stand/{command} 600.3{number}", f"600.3{number}")
            elif command:
                w.idle(pane, command)
            problems = w.closes_at_once(pane, w.close_key, what)
            found += problems
            if problems:
                if w.question():
                    w.keep()
                if pane in w.listed():
                    w.win.owner.call(1, "close_tab", tab_id=pane)
                    w.gone(pane, 5)
            until(lambda: w.pane_focused(base), "the first pane has the focus again", 5)
            time.sleep(0.4)
        return found

    part(wrong, "quiet", silent)
    part(wrong, "argv[0] less", one_loss("(exec -a less sleep 600.41)", "600.41", ["."]))
    part(wrong, "less-x", one_loss("~/stand/less-x 600.42", "600.42", ["less-x"]))
    part(wrong, "title less", one_loss(
        "printf '\\033]0;less\\007'; sleep 600.43", "600.43", ["."]))


def q4(wrong):
    def own_screen(w):
        left, right = two_panes(w)
        pid = start_pi(w, left)
        time.sleep(2)
        w.close_key()
        return w.asks([pid], [left, right], rows=[r"\bpi\b"])

    def blocks(scenario, prompt="Go", extra=None):
        def body(w):
            left, right = two_panes(w)
            path = w.scenario("long", LONG_TURN) if scenario == "long" else scenario
            pid, _ = w.agent(left, path, prompt)
            if extra:
                extra(w)
            w.close_key()
            rows = [AGENT]
            if extra is type_unsent:
                rows.append("unsent words")
            return w.asks([pid], [left, right], rows=rows)

        return body

    def type_unsent(w):
        w.win.x("windowfocus", "--sync", w.win.wid)
        w.win.type("unsent words")
        time.sleep(0.8)

    def terminal_view(w):
        def segment():
            return next(
                (c for c in w.controls()
                 if c.get("group") == "agent-strip" and c.get("label") == "Terminal"),
                None,
            )

        w.win.click_box(until(segment, "the Terminal segment", 3)["box"])
        until(lambda: (segment() or {}).get("checked"), "the Terminal view", 3)
        time.sleep(0.6)

    def exited(w):
        left, _ = two_panes(w)
        pid, _log = w.agent(left, "crash")
        until(lambda: not alive(pid), "the fake agent exits", 10)
        time.sleep(1.5)
        return w.closes_at_once(left, w.close_key, "an exited agent")

    part(wrong, "pi at its prompt", own_screen)
    part(wrong, "Blocks, turn ended", blocks("echo-prompt"))
    part(wrong, "Blocks, working", blocks("long"))
    part(wrong, "Blocks, asking", blocks("ask-run"))
    part(wrong, "Terminal view", blocks("echo-prompt", extra=terminal_view))
    part(wrong, "unsent prompt", blocks("echo-prompt", extra=type_unsent))
    part(wrong, "exited", exited)


def q5(wrong):
    def busy(w):
        first = w.focused()
        w.new_tab()
        w.focus(0, first)
        job_pane = w.split()
        idle_pane = w.split("ctrl+shift+e")
        w.focus(0, first)
        sleeper = w.split("ctrl+shift+e")
        pids = [
            start_pi(w, first),
            w.run(sleeper, "sleep 600.51", "600.51"),
            w.run(job_pane, "sleep 600.52 &", "600.52"),
        ]
        panes = [first, sleeper, job_pane, idle_pane]
        boxes = [w.pane_box(p) for p in panes]
        w.side_x(0)
        found = w.asks(
            pids, panes, rows=[r"\bpi\b", "sleep", "A background job"],
            title=TAB_TITLE, close="Close tab", count=3,
        )
        line = w.question()
        if not line:
            return found
        if "1 idle shell" not in line.get("text", ""):
            found.append(f"text {line.get('text')!r} does not count '1 idle shell'")
        if any(inside(line["box"], box) for box in boxes):
            found.append("the card lies inside one pane, not over all that closes")
        w.keep()
        time.sleep(1)
        if [p for p in pids if not alive(p)] or [p for p in panes if p not in w.listed()]:
            found.append("Keep it did not keep every pane and process")
        w.side_x(0)
        until(w.question, "the question again", 3)
        w.press("Close tab")
        if not wait(lambda: not any(p in w.listed() for p in panes), 5):
            found.append("Close tab left panes open")
        if not wait(lambda: not any(alive(p) for p in pids), 5):
            found.append(f"Close tab left processes running: {[p for p in pids if alive(p)]}")
        return found

    def idle_tab(w):
        first = w.focused()
        other = w.new_tab()
        w.focus(0, first)
        second = w.split()
        found = w.closes_at_once(first, lambda: w.side_x(0), "a tab of idle shells")
        if second in w.listed() or other not in w.listed():
            found.append(f"the wrong panes are left: {w.listed()}")
        return found

    part(wrong, "busy tab", busy)
    part(wrong, "idle tab", idle_tab)


def q6(wrong):
    def route(name, act, settings=None):
        def body(w):
            first = w.focused()
            w.new_tab()
            w.focus(0, first)
            pid = w.run(first, "sleep 600.61", "600.61")
            tab = name.endswith("×")
            act(w, first)
            found = w.asks(
                [pid], [first],
                title=TAB_TITLE if tab else "Close this pane?",
                close="Close tab" if tab else "Close pane",
                stays=3.0,
            )
            if w.question():
                w.keep()
                time.sleep(1)
                if not alive(pid) or first not in w.listed():
                    found.append("Keep it did not keep the pane")
            return found

        part(wrong, name, body, settings)

    route("Ctrl+Shift+W", lambda w, pane: w.close_key())
    route("pane menu", lambda w, pane: w.pane_menu(pane))
    route("palette", lambda w, pane: w.palette_close())
    # The two × close a tab, so they ask the tab's question, also for a tab of one pane.
    route("side row ×", lambda w, pane: w.side_x(0))
    route("title-bar tab ×", lambda w, pane: w.title_x(0), config(tab_style="horizontal"))


def q7(wrong):
    def keeps(key):
        def body(w):
            left, right = two_panes(w)
            pid = w.run(left, "sleep 600.71", "600.71")
            w.close_key()
            if not wait(w.question, ASKED_SECONDS):
                return ["no question"]
            wait(w.on_keep, 1)
            w.keys(key)
            time.sleep(1.5)
            found = []
            if w.question():
                found.append("the question stays")
            if not alive(pid) or left not in w.listed() or right not in w.listed():
                found.append("something closed")
            return found

        return body

    def second(w):
        left, right = two_panes(w)
        pid = w.run(left, "sleep 600.72", "600.72")
        other = w.run(right, "sleep 600.73", "600.73")
        w.focus(0, left)
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        time.sleep(0.8)
        w.close_key()
        found = []
        if not w.gone(left, 3):
            found.append("a second Ctrl+Shift+W did not close the pane")
        if not wait(lambda: not alive(pid), 3):
            found.append("the closed pane's command still runs")
        time.sleep(1)
        if right not in w.listed() or not alive(other):
            found.append("the other pane closed")
        return found

    def held(w):
        left, right = two_panes(w)
        _, log = w.logger(right, "repeat")
        w.focus(0, right)
        size = log.stat().st_size
        w.win.x("windowfocus", "--sync", w.win.wid)
        w.win.x("keydown", "a")
        time.sleep(1.5)
        w.win.x("keyup", "a")
        time.sleep(0.5)
        repeats = log.read_bytes()[size:].count(b"a")
        if repeats < 3:
            return [f"harness: a held letter arrived {repeats} times, so a held chord proves nothing"]
        w.focus(0, left)
        pid = w.run(left, "sleep 600.74", "600.74")
        w.win.x("windowfocus", "--sync", w.win.wid)
        w.win.x("keydown", "ctrl+shift+w")
        time.sleep(1.5)
        w.win.x("keyup", "ctrl+shift+w")
        time.sleep(1.5)
        found = []
        if not alive(pid) or left not in w.listed():
            found.append("one long press closed the pane")
        if not w.question():
            found.append("one long press left no question")
        return found

    def early(w):
        left, right = two_panes(w)
        pid = w.run(left, "sleep 600.75", "600.75")
        w.win.x("windowfocus", "--sync", w.win.wid)
        os.kill(w.win.server, signal.SIGSTOP)
        try:
            w.win.x("key", "--delay", "10", "ctrl+shift+w", "ctrl+shift+w")
            time.sleep(0.3)
        finally:
            os.kill(w.win.server, signal.SIGCONT)
        time.sleep(3)
        found = []
        if not alive(pid) or left not in w.listed() or right not in w.listed():
            found.append("two presses before the question showed closed the pane")
        if not w.question():
            found.append("no question after them")
        return found

    part(wrong, "Enter", keeps("Return"))
    part(wrong, "Escape", keeps("Escape"))
    part(wrong, "second press", second)
    part(wrong, "held", held)
    part(wrong, "early second press", early)


def clipboard(w, selection, text):
    """Puts `text` into an X selection; xclip stays behind to serve it and ends with the display."""
    subprocess.run(
        ["xclip", "-selection", selection],
        input=text, env=w.win.env, text=True, check=True,
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10,
    )


def q8(wrong):
    def body(w):
        left, right = two_panes(w)
        _, right_log = w.logger(right, "right")
        left_pid, left_log = w.logger(left, "left")
        w.focus(0, left)
        clipboard(w, "clipboard", "pasted-text")
        clipboard(w, "primary", "primary-text")
        boxes = {name: w.pane_box(p) for name, p in (("left", left), ("right", right))}
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question, so nothing to test"]
        time.sleep(0.8)
        before = (left_log.stat().st_size, right_log.stat().st_size)

        def new_bytes():
            return (left_log.read_bytes()[before[0]:], right_log.read_bytes()[before[1]:])

        found = []

        def step(what, act):
            if found or not w.question():
                return
            act()
            time.sleep(0.5)
            got = new_bytes()
            if any(got):
                found.append(f"{what} reached a program: left {got[0]!r}, right {got[1]!r}")

        step("letters", lambda: w.win.type("zzz"))
        step("Ctrl+C", lambda: w.win.key("ctrl+c"))
        step("Ctrl+D", lambda: w.win.key("ctrl+d"))
        step("a paste", lambda: w.win.key("ctrl+shift+v"))
        for name, box in boxes.items():
            x, y, _, _ = box

            def point(x=x, y=y):
                w.win.move(x + 40, y + 40)
                time.sleep(0.15)

            for what, button in (("a middle click", "2"), ("a click", "1"), ("a wheel step", "5")):
                def click(button=button, point=point):
                    point()
                    w.win.x("click", button)

                step(f"{what} on the {name} pane", click)
            step(f"letters after clicking the {name} pane", lambda: w.win.type("yy"))
        if not w.question():
            found.append("the question went away without an answer")
            return found
        w.keep()
        w.focus(0, left)
        size = left_log.stat().st_size
        w.win.x("windowfocus", "--sync", w.win.wid)
        w.win.type("q")
        if not wait(lambda: b"q" in left_log.read_bytes()[size:], 3):
            found.append("after Keep it, typing does not reach the program")
        if not alive(left_pid):
            found.append("the asked program ended")
        return found

    part(wrong, "keys", body)


def q9(wrong):
    def chatter(w):
        left, _ = two_panes(w)
        pid = w.run(left, f"{PYTHON} ~/stand/chatter.py 600.91", "600.91")
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        w.send(left, "\r")
        time.sleep(STAYS_SECONDS)
        found = []
        if not w.question():
            found.append("the question went away with no answer from the user")
        if not alive(pid) or left not in w.listed():
            found.append("the pane closed with no answer from the user")
        return found

    part(wrong, "output", chatter)
    part(wrong, "false prompt marks", one_loss(
        f"{PYTHON} ~/stand/marks.py 600.92", "600.92", ["."]))


def q10(wrong):
    def finishes(w):
        left, _ = two_panes(w)
        pid = w.run(left, "sleep 7.101", "7.101", settle=0.3)
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        if not wait(lambda: not alive(pid), 10):
            return ["harness: the command did not end"]
        found = []

        def said():
            line = w.question()
            return line and any("Finished just now" in row for row in line.get("rows") or [])

        if not wait(said, 3):
            found.append(f"no 'Finished just now' row: {(w.question() or {}).get('rows')}")
        time.sleep(STAYS_SECONDS)
        if left not in w.listed():
            found.append("the pane closed by itself")
        return found

    def other_tab(w):
        first = w.focused()
        second = w.new_tab()
        other = w.run(second, "sleep 600.102", "600.102")
        w.focus(0, first)
        pid = w.run(first, "sleep 600.103", "600.103")
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        w.focus(1)
        time.sleep(1)
        confirm = next((c for c in w.buttons() if c.get("label") == "Close pane"), None)
        if w.question() and confirm:
            w.win.click_box(confirm["box"])
        else:
            w.close_key()
            confirm = None
        time.sleep(3)
        found = []
        if not alive(other) or second not in w.listed():
            found.append("the pane that was never asked about closed")
        if confirm and alive(pid):
            found.append("confirming did not close the pane that was asked about")
        return found

    def shell_killed(w):
        left, right = two_panes(w)
        shell = w.shell_pid(left)
        w.run(left, "sleep 600.104", "600.104")
        other = w.run(right, "sleep 600.105", "600.105")
        w.focus(0, left)
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        # The kernel hangs up the terminal's foreground command when its shell, the session leader, dies.
        os.kill(shell, signal.SIGKILL)
        found = []
        if not wait(lambda: w.question() is None, 3):
            found.append("the question stays after its pane's shell ended")
        time.sleep(3)
        if right not in w.listed() or not alive(other):
            found.append("the other pane closed")
        return found

    def starts(w):
        first = w.focused()
        w.new_tab()
        w.focus(0, first)
        idle = w.split()
        w.focus(0, first)
        w.run(first, "sleep 600.106", "600.106")
        w.side_x(0)
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        late = w.run(idle, "sleep 600.107", "600.107", settle=0)

        def joined():
            line = w.question()
            return line and len(line.get("rows") or []) == 2

        found = []
        if not wait(joined, 3):
            found.append(f"the new command is not listed: {(w.question() or {}).get('rows')}")
        if not wait(w.on_keep, 1):
            found.append("the keyboard is not on Keep it")
        if not alive(late):
            found.append("the new command ended with no answer")
        return found

    part(wrong, "finished", finishes)
    part(wrong, "other tab", other_tab)
    part(wrong, "shell ended", shell_killed)
    part(wrong, "something starts", starts)


def q11(wrong):
    def fresh(w):
        left, right = two_panes(w)
        w.win.x("windowfocus", "--sync", w.win.wid)
        w.send(left, "sleep 600.111\n")
        pid = wait(lambda: w.find("600.111"), 5, step=0.005)
        if not pid:
            return ["harness: the command did not start"]
        w.win.x("key", "ctrl+shift+w")
        w.own(pid[0])
        return w.asks(pid[:1], [left, right], rows=["sleep"], stays=3.0)

    def silent(w):
        left, right = two_panes(w)
        pid = w.run(left, "sleep 600.112", "600.112")
        w.win.x("windowfocus", "--sync", w.win.wid)
        found = []
        os.kill(w.win.server, signal.SIGSTOP)
        try:
            w.win.x("key", "ctrl+shift+w")

            def told():
                line = w.question()
                return line and SILENT_TEXT in line.get("text", "")

            if not wait(told, 3):
                found.append(f"within 3 s no question saying the server did not answer: {w.question()}")
            if not alive(pid):
                found.append("the command ended")
        finally:
            os.kill(w.win.server, signal.SIGCONT)
        time.sleep(2)
        if left not in w.listed() or right not in w.listed() or not alive(pid):
            found.append("something closed with no answer")
        return found

    part(wrong, "at once", fresh)
    part(wrong, "silent server", silent)


def q12(wrong):
    def body(w):
        left, _ = two_panes(w)
        _, log = w.agent(left, "slow")

        def cancelled():
            return "session/cancel" in log.read_text(errors="replace")

        w.close_key()
        found = []
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        w.keys("ctrl+shift+Escape")
        if not wait(cancelled, 3):
            found.append("the agent got no session/cancel within 3 s")
        time.sleep(1)
        if not found and not w.question():
            found.append("the question went away on the stop key")
        return found

    part(wrong, "stop", body)


def send_protocol(display_name, window, protocol):
    """Sends WM_PROTOCOLS naming `protocol` to `window`, as a window manager does for its close button or key."""

    class ClientMessage(ctypes.Structure):
        _fields_ = [
            ("type", ctypes.c_int),
            ("serial", ctypes.c_ulong),
            ("send_event", ctypes.c_int),
            ("display", ctypes.c_void_p),
            ("window", ctypes.c_ulong),
            ("message_type", ctypes.c_ulong),
            ("format", ctypes.c_int),
            ("data", ctypes.c_long * 5),
        ]

    class Event(ctypes.Union):
        _fields_ = [("client", ClientMessage), ("pad", ctypes.c_long * 24)]

    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XInternAtom.restype = ctypes.c_ulong
    x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
    x11.XSendEvent.argtypes = [
        ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p,
    ]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    display = x11.XOpenDisplay(display_name.encode())
    if not display:
        raise Fail(f"cannot open display {display_name}")
    event = Event()
    event.client.type = 33  # ClientMessage
    event.client.window = window
    event.client.message_type = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
    event.client.format = 32
    event.client.data[0] = x11.XInternAtom(display, protocol, 0)
    if not x11.XSendEvent(display, window, 0, 0, ctypes.byref(event)):
        raise Fail("XSendEvent failed")
    x11.XFlush(display)
    x11.XCloseDisplay(display)


def q13(wrong):
    def body(w):
        left, right = two_panes(w)
        pid = w.run(left, "sleep 600.131", "600.131")
        agent, _ = w.agent(right, "echo-prompt")
        mark = w.mark()
        send_protocol(w.win.env["DISPLAY"], int(w.win.wid), b"WM_DELETE_WINDOW")
        found = []
        try:
            w.win.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            found.append("the window still runs 5 s after WM_DELETE_WINDOW")
        if w.asked_since(mark):
            found.append("the window's close asked about panes that keep running")
        time.sleep(2)
        for name, number in (("the command", pid), ("the agent", agent)):
            if not alive(number):
                found.append(f"{name} ended with the window")
        return found

    part(wrong, "window", body)


def q14(wrong):
    def ends(text, marker):
        def body(w):
            left, _ = two_panes(w)
            w.run(left, f"sleep {marker} </dev/null >/dev/null 2>&1 &", marker)
            return w.closes_at_once(left, lambda: w.send(left, text), "the shell's own end")

        return body

    def agent_class(w):
        owner_pane = w.focused()
        pid = w.run(owner_pane, "sleep 600.143", "600.143")
        agent = Conn(w.win.work / "window.sock")
        mark = w.mark()
        found = []
        own = agent.call(1, "open_tab", allow_agent=True)
        own = own.get("tab_id", own.get("id"))
        time.sleep(1.5)
        agent.call(1, "close_tab", tab_id=own)
        if not w.gone(own, 3):
            found.append("an agent's close of its own tab did not close it")
        try:
            agent.call(1, "close_tab", tab_id=owner_pane)
            found.append("an agent closed the owner's pane")
        except Fail as refused:
            if "permission_denied" not in str(refused):
                found.append(f"the refusal is {refused}, want permission_denied")
        time.sleep(2)
        if w.asked_since(mark):
            found.append("an agent's close drew a close-question")
        if owner_pane not in w.listed() or not alive(pid):
            found.append("the owner's pane closed")
        return found

    part(wrong, "exit", ends("exit\n", "600.141"))
    part(wrong, "Ctrl+D", ends("\x04", "600.142"))
    part(wrong, "agent over the socket", agent_class)


def q15(wrong):
    def body(w):
        pane = w.focused()
        pid = w.run(pane, "sleep 600.151", "600.151")
        w.close_key()
        found = w.asks([pid], [pane], rows=["sleep"], stays=3.0)
        line = w.question()
        if not line:
            return found
        if LAST_TEXT not in line.get("text", ""):
            found.append(f"text {line.get('text')!r} does not say it is the last pane")
        w.press("Close pane")
        try:
            w.win.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            found.append("the window still runs 5 s after closing the last pane")
        if not wait(lambda: not alive(pid), 5):
            found.append("the command still runs after the last pane closed")
        return found

    part(wrong, "last pane", body)


def settings_page(w):
    w.keys("ctrl+comma")

    def nav():
        screen = w.win.screen("settings") or {}
        return next(
            (c for c in screen.get("controls", [])
             if c.get("label") == "Terminal" and c.get("group") == "settings-pages"),
            None,
        )

    w.win.click_box(until(nav, "Settings' Terminal page in the list", 5)["box"])
    until(lambda: (w.win.screen("settings") or {}).get("page") == "Terminal", "the Terminal page", 5)
    time.sleep(0.8)


def reset_row(w, key):
    """Clicks the row's Reset to default, scrolling it into view first."""

    def button():
        screen = w.win.screen("settings") or {}
        return next(
            (c for c in screen.get("controls", [])
             if c.get("group") == f"row:{key}" and c.get("label") == "Reset to default"),
            None,
        )

    found = until(button, f"a Reset to default button on the {key} row", 3)
    panel = w.win.landmark_box("settings-panel")
    for _ in range(40):
        found = button()
        if found.get("visible"):
            break
        x, y, width, height = panel
        w.win.wheel(x + width * 0.66, y + height / 2, 2)
        time.sleep(0.3)
    w.win.click_box(found["box"])


def q16(wrong):
    def silent(command, marker, settings):
        def body(w):
            left, _ = two_panes(w)
            w.run(left, command, marker)
            return w.closes_at_once(left, w.close_key, command)

        part(wrong, f"quiet: {command}", body, settings)

    silent("sleep 600.161", "600.161", config(ask_before_closing=False))
    silent("sleep 600.162", "600.162", config(close_without_asking=[*QUIET, "sleep"]))
    part(
        wrong, "htop off the list",
        one_loss("~/stand/htop 600.163", "600.163", ["htop"]),
        config(close_without_asking=[n for n in QUIET if n != "htop"]),
    )

    # The window takes no command-line options; the defaults are printed by the command-line program beside it.
    printed = subprocess.run(
        [str(APP.parent / "boltty-cli"), "--print-defaults"], capture_output=True, text=True, check=True, timeout=30
    ).stdout
    defaults = json.loads(printed)
    for key, want in (("ask_before_closing", True), ("close_without_asking", QUIET)):
        if defaults.get(key) != want:
            wrong.append(f"(defaults) {key} is {defaults.get(key)!r}, want {want!r}")

    def reset(w):
        settings_page(w)
        reset_row(w, "close_without_asking")
        found = []
        if not wait(
            lambda: "close_without_asking" not in w.win.config_path.read_text(), 3
        ):
            found.append("Reset to default left the key in the settings file")
        w.keys("Escape")
        time.sleep(1.0)
        left, right = two_panes(w)
        pid = w.run(left, "sleep 600.164", "600.164")
        w.close_key()
        return found + w.asks([pid], [left, right], rows=["sleep"], stays=3.0)

    part(wrong, "reset", reset, config(close_without_asking=[*QUIET, "sleep"]))

    def again(w):
        left, right = two_panes(w)
        third = w.split("ctrl+shift+e")
        w.focus(0, left)
        w.run(left, "sleep 600.165", "600.165")
        pid = w.run(right, "sleep 600.166", "600.166")
        w.focus(0, left)
        w.close_key()
        if not wait(w.question, ASKED_SECONDS):
            return ["no question"]
        w.press("Close pane")
        if not w.gone(left, 3):
            return ["Close pane did not close the pane"]
        w.focus(0, right)
        w.close_key()
        return w.asks([pid], [right, third], rows=["sleep"], stays=3.0)

    part(wrong, "asks again", again)


def q17(wrong):
    def unsafe(line):
        texts = [line.get("title", ""), line.get("text", ""), *(line.get("rows") or [])]
        return [
            t for t in texts
            if any((ord(c) < 0x20 and c != "\n") or c == "\u202e" for c in t)
        ]

    def fits(w, line):
        window = [0, 0, w.win.pw, w.win.ph]
        found = []
        if not inside(line["box"], window):
            found.append(f"the card {line['box']} leaves the window")
        buttons = w.buttons()
        if len(buttons) != 2 or not all(inside(c["box"], window) for c in buttons):
            found.append(f"both buttons are not inside the window: {[c.get('box') for c in buttons]}")
        return found

    def hostile(w):
        left, _ = two_panes(w)
        command = (
            f"{PYTHON} -c 'import time; time.sleep(600)' 600.171 "
            "\"$(printf 'A\\033\\007\\342\\200\\256B')\" \"$(head -c 5000 /dev/zero | tr '\\0' x)\""
        )
        w.run(left, command, "600.171")
        w.close_key()
        line = wait(w.question, ASKED_SECONDS)
        if not line:
            return ["no question"]
        time.sleep(0.5)
        found = fits(w, line)
        if unsafe(line):
            found.append(f"raw control or direction characters: {[t[:60] for t in unsafe(line)]!r}")
        if line["box"][3] >= 500:
            found.append(f"the card is {line['box'][3]} px high for one long command")
        return found

    def many(w):
        first = w.focused()
        w.new_tab()
        w.focus(0, first)
        panes = [first]
        for _ in range(2):
            panes.append(w.split())
        for column in list(panes):
            w.focus(0, column)
            lower = w.split("ctrl+shift+e")
            w.focus(0, column)
            upper = w.split("ctrl+shift+e")
            w.focus(0, lower)
            lowest = w.split("ctrl+shift+e")
            panes += [lower, upper, lowest]
        if len(panes) != 12:
            return [f"harness: {len(panes)} panes, want 12"]
        for number, pane in enumerate(panes):
            w.run(pane, f"sleep 600.18{number:02}", f"600.18{number:02}", settle=0.1)
        time.sleep(1)
        # Twelve panes in one tab leave the side tabs a strip with no room for a close button (a pane keeps 60 columns
        # first), so this window has the title-bar tabs.
        w.title_x(0)
        line = wait(w.question, ASKED_SECONDS)
        if not line:
            return ["no question"]
        time.sleep(0.5)
        found = fits(w, line)
        if len(line.get("rows") or []) != 12:
            found.append(f"{len(line.get('rows') or [])} rows, want 12")
        return found

    part(wrong, "hostile command", hostile)
    part(wrong, "12 panes", many, config(tab_style="horizontal"))


# ---------------------------------------------------------------- compose drafts


def boxes(w):
    """The compose boxes drawn now, by pane place."""
    return {place: line for place, line in w.win.landmark_lines("compose-box").items() if drawn(line)}


def draft_chips(w):
    return [c.get("label") for c in w.controls() if c.get("group") == "compose-chip"]


def write_draft(w, text, close=True):
    """Opens the focused pane's compose box, types `text` (a newline is Return) and, when `close`, closes the box."""
    w.keys("ctrl+shift+Return")
    until(lambda: boxes(w), "the compose box opens", 3)
    time.sleep(0.4)
    for number, line in enumerate(text.split("\n")):
        if number:
            w.win.key("Return")
        w.win.type(line)
    until(lambda: any(line.get("text") == text for line in boxes(w).values()), f"the box holds {text!r}", 5)
    if close:
        close_box(w)


def empty_draft(w, text):
    """A draft typed and deleted again, in a box then closed."""
    write_draft(w, text, close=False)
    w.win.key("ctrl+a", "BackSpace")
    until(lambda: any(line.get("text") == "" for line in boxes(w).values()), "the box is empty", 3)
    close_box(w)


def close_box(w):
    w.win.key("ctrl+shift+Return")
    until(lambda: not boxes(w), "the compose box closes", 3)
    time.sleep(0.4)


def click_terminal(w, pane):
    """A click near the top of `pane`, which gives the program the keyboard and leaves an open box open."""
    x, y, width, height = w.pane_box(pane)
    w.win.move(x + width / 2, y + min(40, height / 4))
    time.sleep(0.15)
    w.win.x("click", "1")
    time.sleep(0.4)


def start_less(w, pane):
    """The stand-in `less` (a program on the "close without asking" list) in `pane`."""
    marker = "600.31"
    return w.run(pane, f"~/stand/less {marker}", marker)


def draft_row(lines, first):
    return rf"Compose draft.*\b{lines} lines?\b.*not sent.*{re.escape(first)}"


def leaves_of(layout):
    if "Leaf" in layout:
        return [layout["Leaf"]]
    return leaves_of(layout["Split"]["first"]) + leaves_of(layout["Split"]["second"])


def outside_pane(w):
    """A pane with the user's shell, made through the owner API and in no tab of the window."""
    owner = w.win.owner
    pane = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
    owner.call(1, "run", tab_id=pane, argv=owner.call(3, "shell_defaults")["argv"], cwd=str(w.home / "HIH"))
    until(lambda: (w.win.cwd(pane) or "").endswith("/HIH"), "the new pane's shell", 20)
    time.sleep(1)
    return pane


def join(w, pane, tab):
    """Puts `pane` beside what tab `tab` holds, through the owner API."""
    space = w.win.workspace()
    groups = []
    for index, group in enumerate(space["groups"]):
        if leaves_of(group["layout"]) == [pane]:
            continue
        kept = {key: value for key, value in group.items() if key in ("layout", "focus", "name") and value is not None}
        if index == tab:
            both = {"axis": "Columns", "ratio": 0.5, "first": group["layout"], "second": {"Leaf": pane}}
            kept["layout"] = {"Split": both}
        groups.append(kept)
    w.win.owner.call(3, "workspace_set", revision=space["revision"], groups=groups, active=space["active"])


def q18(wrong):
    def joined(first_busy):
        def body(w):
            first = w.focused()
            other = w.new_tab()
            w.focus(0, first)
            pid = w.run(first, "sleep 600.81", "600.81") if first_busy else None
            second = outside_pane(w)
            if pid is None:
                pid = w.run(second, "sleep 600.82", "600.82")
            row = until(lambda: w.win.rows_by_tab().get(0), "tab 0's side row", 5)
            x, y, width, height = w.close_button(row["box"])["box"]
            at = int(x + width / 2), int(y + height / 2)
            w.win.move(*at)
            time.sleep(1.5)
            join(w, second, 0)
            until(lambda: w.leaves(0) == [first, second], "the second pane in tab 0", 5)
            time.sleep(2.5)
            still = w.win.rows_by_tab().get(0)["box"]
            if not inside([*at, 0, 0], still):
                return [f"the pointer {at} is no longer on tab 0's row {still}: nothing was measured"]
            w.win.x("click", "1")
            found = w.asks(
                [pid], [first, second], rows=["sleep"], title=TAB_TITLE, close="Close tab", count=1, stays=3.0,
            )
            line = w.question()
            if not line:
                return found
            if "1 idle shell" not in line.get("text", ""):
                found.append(f"text {line.get('text')!r} does not count '1 idle shell'")
            w.press("Close tab")
            if not wait(lambda: not {first, second} & set(w.listed()), 5):
                found.append(f"Close tab left {sorted({first, second} & set(w.listed()))} of {[first, second]}")
            if alive(pid):
                found.append("Close tab left the sleep running")
            if other not in w.listed():
                found.append("the other tab closed too")
            return found

        return body

    def alike(change):
        def body(w):
            panes = [w.focused(), w.new_tab(), w.new_tab()]
            w.focus(0, panes[0])
            time.sleep(1.5)
            row = until(lambda: w.win.rows_by_tab().get(1), "the second tab's side row", 5)["box"]
            x, y, width, height = w.close_button(row)["box"]
            at = int(x + width / 2), int(y + height / 2)
            w.win.move(*at)
            time.sleep(1.5)
            now = change(w, panes)
            until(lambda: [leaves_of(g["layout"]) for g in w.win.workspace()["groups"]] == [[p] for p in now],
                  "the tabs' new order", 5)
            time.sleep(2.5)
            if not inside([*at, 0, 0], w.win.rows_by_tab().get(1)["box"]):
                return [f"the pointer {at} is no longer on the second row: nothing was measured"]
            mark = w.mark()
            window = w.win.process.pid
            os.kill(window, signal.SIGSTOP)
            try:
                w.win.x("click", "1")
                time.sleep(0.3)
            finally:
                os.kill(window, signal.SIGCONT)
            wait(lambda: len(w.listed()) < len(now), GONE_SECONDS)
            time.sleep(1)
            left = [pane for pane in now if pane in w.listed()]
            found = [] if left == [now[0], *now[2:]] else [f"of {now} the click left {left}, want all but {now[1]}"]
            return found + (["a close-question was drawn"] if w.asked_since(mark) else [])

        return body

    def swapped(w, panes):
        space = w.win.workspace()
        kept = [{k: v for k, v in g.items() if k in ("layout", "focus", "name") and v is not None} for g in space["groups"]]
        groups = [kept[0], kept[2], kept[1]]
        w.win.owner.call(3, "workspace_set", revision=space["revision"], groups=groups, active=space["active"])
        return [panes[0], panes[2], panes[1]]

    def closed(w, panes):
        w.win.owner.call(1, "close_tab", tab_id=panes[1])
        return [panes[0], panes[2]]

    part(wrong, "a a busy pane joins", joined(first_busy=False))
    part(wrong, "b an idle pane joins", joined(first_busy=True))
    part(wrong, "c two alike swap", alike(swapped))
    part(wrong, "d the second closed", alike(closed))


def d1(wrong):
    def agent_draft(w):
        left, right = two_panes(w)
        pid = start_pi(w, left)
        time.sleep(1.5)
        write_draft(w, "gate draft one\ngate draft two")
        found = []
        if "Draft · 2 lines" not in draft_chips(w):
            found.append(f"chips {draft_chips(w)} after closing the box, want 'Draft · 2 lines'")
        w.close_key()
        return found + w.asks([pid], [left, right], rows=[draft_row(2, "gate draft one"), r"\bpi\b"], count=2)

    def listed_program(w):
        left, right = two_panes(w)
        pid = start_less(w, left)
        write_draft(w, "gate draft alone", close=False)
        click_terminal(w, left)
        w.close_key()
        return w.asks([pid], [left, right], rows=[draft_row(1, "gate draft alone")], count=1)

    def emptied(w):
        left, _ = two_panes(w)
        start_less(w, left)
        empty_draft(w, "gate gone")
        return w.closes_at_once(left, w.close_key, "less with an emptied draft")

    def shell_text(w):
        left, _ = two_panes(w)
        w.shell_pid(left)
        write_draft(w, "echo gate-shell-text")
        return w.closes_at_once(left, w.close_key, "an idle shell with text in its input")

    def setting_off(w):
        left, _ = two_panes(w)
        start_less(w, left)
        write_draft(w, "gate draft off")
        return w.closes_at_once(left, w.close_key, "ask_before_closing false, less with a draft")

    part(wrong, "a agent", agent_draft)
    part(wrong, "b less", listed_program)
    part(wrong, "c emptied", emptied)
    part(wrong, "d shell", shell_text)
    part(wrong, "e off", setting_off, config(ask_before_closing=False))


def close_window(w):
    send_protocol(w.win.env["DISPLAY"], int(w.win.wid), b"WM_DELETE_WINDOW")


def ends(w):
    try:
        w.win.process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        return False
    return True


def d2(wrong):
    def drafts(w):
        left, right = two_panes(w)
        sleeper = w.run(right, "sleep 600.32", "600.32")
        w.focus(0, left)
        less = start_less(w, left)
        write_draft(w, "gate draft one\ngate draft two")
        hidden_pane = w.new_tab()
        pi = start_pi(w, hidden_pane)
        time.sleep(1.5)
        write_draft(w, "gate draft three")
        close_window(w)
        panes = [left, right, hidden_pane]
        processes = [sleeper, less, pi]
        found = w.asks(
            processes, panes, rows=[draft_row(2, "gate draft one"), draft_row(1, "gate draft three")],
            title="Close the window?", close="Close window", count=2,
        )
        if w.win.process.poll() is not None:
            return found + ["the window ended"]
        if not w.question():
            return found
        w.keep()
        w.focus(0, left)
        if not wait(lambda: "Draft · 2 lines" in draft_chips(w), 3):
            found.append(f"after Keep it, tab 0's chips {draft_chips(w)}, want 'Draft · 2 lines'")
        close_window(w)
        w.press("Close window")
        if not ends(w):
            found.append("the window still runs 5 s after Close window")
        time.sleep(2)
        for name, number in (("sleep", sleeper), ("pi", pi)):
            if not alive(number):
                found.append(f"{name} ended with the window")
        return found

    def emptied(w):
        left, _ = two_panes(w)
        start_less(w, left)
        empty_draft(w, "gate gone")
        mark = w.mark()
        close_window(w)
        found = []
        if not ends(w):
            found.append("the window still runs 5 s after WM_DELETE_WINDOW")
        if w.asked_since(mark):
            found.append("a close-question was drawn for an emptied draft")
        return found

    part(wrong, "a drafts", drafts)
    part(wrong, "d emptied", emptied)


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    unknown = ONLY - set(NAMES)
    if unknown:
        print(f"FAIL: unknown checks {sorted(unknown)}")
        return 1
    bodies = [q1, q2, q3, q4, q5, q6, q7, q8, q9, q10, q11, q12, q13, q14, q15, q16, q17, q18, d1, d2]
    for number, body in zip(NAMES, bodies, strict=True):
        if ONLY and number not in ONLY:
            continue
        wrong = []
        try:
            body(wrong)
        except ERRORS as error:
            wrong.append(f"stopped: {type(error).__name__}: {error}")
        check(number, not wrong, "; ".join(wrong))
    passed = bool(results) and all(results.values())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
