#!/usr/bin/env python3
"""Gates S1 to S13: the stop key (Ctrl+Shift+Escape), the palette's Stop agents, Pane agent access and Resume agents
rows, and Ctrl+Shift+A in the boltty window.

docs/shortcuts.md: "Ctrl+Shift+Escape is handled before every window modal: it revokes agent access and cancels
waits, but does not kill running commands", and Ctrl+Shift+A "Toggle agent access to the focused terminal".
docs/getting-started.md: "Ctrl+Shift+Escape revokes all agents and cancels pending agent waits, even in a prompt. It
does not kill running commands." The session server's revoke_all (docs/agent-api.md) turns every terminal's
allow_agent off, cancels every pending agent wait (permission_denied "agent permission changed") and latches agent tab
creation (an agent's open_tab gets permission_denied "agent creation is revoked") until resume_agents.

Usage: gate_agent_stop.py [--app PATH] [--fault NAME] [--only S1,S2,...] [--keep]

Each window is boltty (built with control-faults) in the side tabs harness (side_window.SideWindow: scratch HOME
and XDG folders, the shell in ~/HIH) at scale 1, 1800 x 900, side tabs on the left and the tools panel on, AI features
on. The gate runs under the window-gate lock, <tmp>/boltty-gate.lock (BOLTTY_GATE_LOCK, else in BOLTTY_GATE_TMP or
TMPDIR), which it takes itself unless BOLTTY_GATE_LOCK_HELD=1 says the caller holds it.

Set-up of a window ("two panes"): Ctrl+Shift+D splits the first tab into pane A (reading-order index 0) and pane B
(index 1). "Armed" means, made through the owner API before each stop: resume_agents; permission_set allow_agent true
on A and B, and permission_get true on both; A runs `sleep 600` (so A is not waiting for input); an agent connection
(a plain socket connection with no owner token, a non-owner peer) has v4 wait_input {tab_id A, timeout_ms 30000}
pending.

"Stopped", which every stop must give:
  (a) permission_get allow_agent false on A and on B within 1 s;
  (b) the pending wait_input answers permission_denied within 1 s of the key;
  (c) an agent connection's v1 open_tab {allow_agent: true} fails with permission_denied "agent creation is revoked".

Record contract (to go into scripts/window-chrome/RECORD.md):
  window-notice   landmark, index 0: the window's notice line as drawn, with "text"; absent while none shows. After
                  a stop its text is NOTICE_STOP, after Resume agents NOTICE_RESUME (the texts the earlier window shows,
                  crates/boltty/src/main.rs and settings_window.rs).
  Palette rows (group palette-rows): "Stop agents" (Ctrl+Shift+Escape), "Pane agent access" (Ctrl+Shift+A, the focused
  pane) and "Resume agents" (the server's resume_agents).
Existing record names the gate reads: the pane's "Agent access" switch in its input's chips row (docs/terminal.md:
"agent access (a switch; a click toggles it)"), the tools panel's Agents tool switches "Agent access to <pane>",
landmarks pane, status-agents, agent-strip, settings-panel, about, open-file, ai-first-start, and the screens palette
and context-menu.

Expected results, fixed before the run (seconds are the longest wait):
  S1 pane          armed, the keyboard in pane A (a click in it), Ctrl+Shift+Escape: stopped.
  S2 side-filter   armed, a click in the side tabs' "Filter tabs" field (it has the keyboard), Ctrl+Shift+Escape:
                   stopped; the field still has the keyboard.
  S3 settings      armed, Settings open (Ctrl+,; settings-panel shown), Ctrl+Shift+Escape: stopped; Settings still
                   open 1 s later.
  S4 popover       armed, the pane's context menu open (a right-click in A; the context-menu screen's popover set),
                   Ctrl+Shift+Escape: stopped. The menu may close (a key outside it); the stop must still happen.
  S5 palette       armed, the command palette open (Ctrl+Shift+P), Ctrl+Shift+Escape: stopped; the palette still open
                   1 s later.
  S6 about         armed, the About dialog open (palette "about", Return; landmark about shown), Ctrl+Shift+Escape:
                   stopped; the dialog still open 1 s later.
  S7 open-file     armed, the Open file prompt open (Ctrl+Shift+O; landmark open-file shown), Ctrl+Shift+Escape:
                   stopped; the prompt still open 1 s later.
  S8 palette-stop  armed, the palette's "Stop agents" row (palette, "stop agents", the first row is "Stop agents",
                   Return): stopped.
  S9 commands      in S1's window, B is marked agent_tool_set "Probe agent" and runs `sleep 20; echo "alive $?" >
                   ~/b.out` before S1's stop: ~/b.out holds exactly "alive 0" within 30 s of the command's start (the
                   stop key does not end running commands).
  S10 toggle       armed, the keyboard in A, Ctrl+Shift+A: within 1 s permission_get A false and B true, A's "Agent
                   access" switch unchecked and B's checked; Ctrl+Shift+A again: A true, A's switch checked. The
                   keyboard in B, the palette's "Pane agent access" row: B false, A true, B's switch unchecked. An
                   agent's open_tab still succeeds (the toggle leaves the latch alone). Then Ctrl+Shift+Escape (keyboard
                   in A): stopped; then Ctrl+Shift+A with the keyboard in A: A true and A's switch checked within 1 s
                   (the owner may grant a pane after a stop), B false, and an agent's open_tab still fails with "agent
                   creation is revoked" (the latch stays until Resume agents).
  S11 shown        in S1's window, before the stop: both panes' "Agent access" switches checked, A's and B's "Agent
                   access to ..." switches of the tools panel checked (two checked), status-agents "Agents: 1 needs
                   you" (an ACP agent "pi" on the "slow" scenario, prompt "Go", in a second tab, its permission
                   waiting), agent-strip for B
                   with text "Probe agent". Within 1 s of the stop: both panes' switches unchecked, every "Agent access
                   to ..." switch unchecked, window-notice NOTICE_STOP. Within 3 s: status-agents absent (the stop
                   key ended the agent's turn and withdrew its permission, gate_agent_events.py E7). B's agent-strip is
                   still drawn with text "Probe agent" (its program still runs).
  S12 first-start  a window with no AI features choice saved (the first-start card, landmark ai-first-start, shows and
                   takes every key), armed, Ctrl+Shift+Escape: stopped; the card still shows 1 s later.
  S13 resume       after S8's stop, the palette's "Resume agents" row: within 1 s an agent's open_tab succeeds,
                   window-notice NOTICE_RESUME, and permission_get still false on A and B (panes stay off until the
                   owner grants them).

Planted faults (BOLTTY_CONTROL_FAULT, a boltty built with control-faults); each must make its check fail:
  stop-key-unbound S1 (the key does nothing: no shortcut arm)   stop-local-only S1 (the window turns its switches off
  but never calls revoke_all)   stop-after-side-filter S2   stop-after-settings S3   stop-after-popover S4
  stop-after-palette S5   stop-after-about S6   stop-after-open-file S7 (each: that overlay takes the key first)
  palette-stop-noop S8   stop-kills-commands S9 (the stop sends Ctrl-C to every pane)   toggle-all-panes S10
  toggle-first-pane S10 (the toggle acts on the first pane, not the focused one)   palette-access-noop S10
  toggle-refused-after-stop S10   stop-stale-switches S11 (the window keeps its switches as they were)
  stop-no-notice S11   stop-after-first-start S12   resume-noop S13

Prints one "PASS Sn name" or "FAIL Sn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import base64
import os
import shutil
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness  # noqa: E402
from chrome_harness import Conn  # noqa: E402
from side_window import SideWindow  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = set(arg("--only", "").split(",")) - {""}
KEEP = "--keep" in ARGS
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
GATE_LOCK = os.environ.get("BOLTTY_GATE_LOCK") or f"{TMP}/boltty-gate.lock"
PYTHON = "/usr/bin/python3"
FAKE = HERE / "fake_acp_agent.py"
SCENARIOS = HERE / "scenarios"
SCREEN = "main-window"

NOTICE_STOP = "Agent access revoked; pending waits cancelled"
NOTICE_RESUME = "New agents allowed; grant pane permissions separately"
LATCHED = "agent creation is revoked"
STATUS_BEFORE = "Agents: 1 needs you"
PROBE = "Probe agent"
STOP_SECONDS, WAIT_SECONDS, STATUS_SECONDS, OPEN_SECONDS = 1.0, 1.0, 3.0, 1.0
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
    "tab_style": "vertical",
    "tools_panel": "on",
}
NAMES = {
    "S1": "pane",
    "S2": "side-filter",
    "S3": "settings",
    "S4": "popover",
    "S5": "palette",
    "S6": "about",
    "S7": "open-file",
    "S8": "palette-stop",
    "S9": "commands",
    "S10": "toggle",
    "S11": "shown",
    "S12": "first-start",
    "S13": "resume",
}
FAULTS = {
    "stop-key-unbound": "S1",
    "stop-local-only": "S1",
    "stop-after-side-filter": "S2",
    "stop-after-settings": "S3",
    "stop-after-popover": "S4",
    "stop-after-palette": "S5",
    "stop-after-about": "S6",
    "stop-after-open-file": "S7",
    "palette-stop-noop": "S8",
    "stop-kills-commands": "S9",
    "toggle-all-panes": "S10",
    "toggle-first-pane": "S10",
    "palette-access-noop": "S10",
    "toggle-refused-after-stop": "S10",
    "stop-stale-switches": "S11",
    "stop-no-notice": "S11",
    "stop-after-first-start": "S12",
    "resume-noop": "S13",
}
results = {}


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wanted(*numbers):
    return not ONLY or any(n in ONLY for n in numbers)


def wait(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def inside(box, area):
    x, y, w, h = box
    ax, ay, aw, ah = area
    cx, cy = x + w / 2, y + h / 2
    return ax <= cx <= ax + aw and ay <= cy <= ay + ah


class Waiter(threading.Thread):
    """An agent connection's wait_input on `pane`, pending until the server answers; `answer` is ("ok", result) or
    ("error", text), `at` the monotonic time the answer came."""

    def __init__(self, sock, pane, timeout_ms=30000):
        super().__init__(daemon=True)
        self.conn = Conn(sock)
        self.conn.call(4, "hello", client_name="stop-gate")
        self.pane, self.timeout_ms = pane, timeout_ms
        self.answer, self.at = None, None

    def run(self):
        try:
            result = self.conn.call(4, "wait_input", tab_id=self.pane, timeout_ms=self.timeout_ms)
            self.answer = ("ok", result)
        except (chrome_harness.Fail, OSError, ValueError) as error:
            self.answer = ("error", str(error))
        self.at = time.monotonic()


class Story:
    """One window with two panes, A and B, in its first tab."""

    def __init__(self, ask_ai=False):
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 1800, 900
        self.root = Path(tempfile.mkdtemp(prefix="boltty-stop-", dir=TMP))
        self.win = SideWindow(self.root, APP, dict(CONFIG), fault=FAULT, keep=KEEP, ask_ai=ask_ai)
        chrome_harness.until(lambda: self.win.screen(SCREEN), "the window draws", 20)
        self.owner = self.win.owner
        self.sock = self.win.work / "window.sock"
        self.home = self.win.work / "home"
        self.waiter = None
        self.a_busy = False
        if not ask_ai:
            self.split()
        else:
            self.a = self.win.pane_of(0)
            self.b = None

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.root, ignore_errors=True)

    # ------------------------------------------------------------ set-up

    def split(self):
        before = set(self.win.panes())
        self.focus_window()
        self.win.key("ctrl+shift+d")
        chrome_harness.until(lambda: len(self.win.panes()) == len(before) + 1, "the split opens", 10)
        new = next(p for p in self.win.panes() if p not in before)
        chrome_harness.until(lambda: self.win.cwd(new).endswith("/HIH"), "the new pane's shell", 20)
        boxes = self.pane_boxes()
        if len(boxes) < 2:
            raise Fail(f"after the split the record has {len(boxes)} pane landmarks, want 2")
        # Reading order: A is the left pane (index 0), B the right one.
        self.a, self.b = sorted(before)[0], new
        if self.win.workspace()["groups"][0]["focus"] != new:
            raise Fail("the new pane did not take the focus")

    def focus_window(self):
        self.win.x("windowfocus", "--sync", self.win.wid)

    def type_into(self, pane, text):
        self.owner.call(3, "input", tab_id=pane, data=base64.b64encode(text.encode()).decode())

    def agent(self):
        conn = Conn(self.sock)
        conn.call(4, "hello", client_name="stop-gate")
        return conn

    def allowed(self, pane):
        return self.owner.call(3, "permission_get", tab_id=pane).get("allow_agent")

    def panes_ab(self):
        return [p for p in (self.a, self.b) if p]

    def arm(self):
        """resume_agents, access on for A and B, A busy, an agent's wait_input pending on A."""
        self.owner.call(4, "resume_agents")
        for pane in self.panes_ab():
            self.owner.call(3, "permission_set", tab_id=pane, allow_agent=True)
        if not all(self.allowed(p) for p in self.panes_ab()):
            raise Fail("permission_set true did not stick before the stop")
        if not self.a_busy:
            self.type_into(self.a, "sleep 600\n")
            self.a_busy = True
            time.sleep(0.5)
        self.rewait()

    def rewait(self):
        """A fresh pending wait_input on A (each lasts at most 30 s), right before a stop."""
        self.waiter = Waiter(self.sock, self.a)
        self.waiter.start()
        time.sleep(0.4)
        if self.waiter.answer is not None:
            raise Fail(f"the agent's wait_input on A answered before any stop: {self.waiter.answer}")

    def open_tab_result(self):
        """None when an agent's open_tab succeeds (the tab is closed again), else the error text."""
        try:
            tab = self.agent().call(1, "open_tab", allow_agent=True)["tab_id"]
        except chrome_harness.Fail as error:
            return str(error)
        try:
            self.owner.call(1, "close_tab", tab_id=tab)
        except chrome_harness.Fail:
            pass
        return None

    def stopped(self, pressed, wrong, label):
        """Checks (a), (b) and (c) of the module docstring after a stop made at monotonic time `pressed`."""
        off = wait(lambda: not any(self.allowed(p) for p in self.panes_ab()), STOP_SECONDS)
        if not off:
            wrong.append(f"{label}: permission_get still {[self.allowed(p) for p in self.panes_ab()]} on A, B")
        answered = wait(lambda: self.waiter.answer is not None, WAIT_SECONDS + 0.5)
        if not answered:
            wrong.append(f"{label}: the pending wait_input is still waiting")
        else:
            kind, text = self.waiter.answer
            late = self.waiter.at - pressed
            if kind != "error" or "permission_denied" not in text:
                wrong.append(f"{label}: the pending wait_input answered {self.waiter.answer}, want permission_denied")
            elif late > WAIT_SECONDS:
                wrong.append(f"{label}: the pending wait_input was cancelled {late:.2f} s after the stop")
        latch = self.open_tab_result()
        if latch is None or LATCHED not in latch:
            wrong.append(f"{label}: an agent's open_tab gave {latch or 'a tab'}, want {LATCHED!r}")

    # ------------------------------------------------------------ the record

    def all_controls(self):
        latest = {}
        for line in self.win.records():
            if line.get("record") == "screen":
                latest[line.get("screen")] = line
        return [c for line in latest.values() for c in line.get("controls", [])]

    def pane_boxes(self):
        lines = self.win.landmark_lines("pane")
        return [lines[i]["box"] for i in sorted(lines) if shown(lines[i].get("box"))]

    def landmark(self, name, index=0):
        line = self.win.landmark_lines(name).get(index)
        return line if line and shown(line.get("box")) else None

    def pane_switch(self, place):
        """The "Agent access" switch in the input chips row of the pane at reading-order `place`."""
        boxes = self.pane_boxes()
        if place >= len(boxes):
            return None
        return next(
            (
                c
                for c in self.win.controls()
                if c.get("kind") == "switch" and c.get("label") == "Agent access" and inside(c["box"], boxes[place])
            ),
            None,
        )

    def switch_states(self):
        return [(self.pane_switch(i) or {}).get("checked") for i in range(2)]

    def tool_switches(self):
        return [
            c.get("checked")
            for c in self.win.controls()
            if c.get("kind") == "switch" and str(c.get("label", "")).startswith("Agent access to ")
        ]

    def show_agents_tool(self):
        segment = next(
            (c for c in self.win.controls() if c.get("kind") == "segment" and c.get("label") == "Agents"), None
        )
        if segment is None:
            raise Fail("no segment \"Agents\" in the tools panel")
        self.win.click_box(segment["box"])
        if not wait(lambda: self.tool_switches(), 2):
            raise Fail("the tools panel's Agents tool lists no \"Agent access to ...\" switch")

    def notice(self):
        line = self.landmark("window-notice")
        return line.get("text") if line else None

    # ------------------------------------------------------------ input

    def click_pane(self, place):
        self.close_overlays()
        pane = (self.a, self.b)[place]
        # Two tries, at two heights: the first click can land while a frame is still settling.
        for height in (3, 2):
            x, y, w, h = self.pane_boxes()[place]
            self.focus_window()
            self.win.move(x + w / 2, y + h / height)
            time.sleep(0.15)
            self.win.x("click", "1")
            time.sleep(0.4)
            if wait(lambda: self.win.workspace()["groups"][0]["focus"] == pane, 2):
                return
        if self.win.workspace()["groups"][0]["focus"] != pane:
            raise Fail(
                f"a click in pane {'AB'[place]} ({pane}) did not give it the focus: the workspace's focus is "
                f"{self.win.workspace()['groups'][0]['focus']}, active tab {self.win.workspace().get('active')}"
            )

    def stop_key(self):
        self.win.x("key", "ctrl+shift+Escape")
        return time.monotonic()

    def palette(self, query, first):
        self.focus_window()
        self.win.key("ctrl+shift+p")
        if not wait(self.palette_open, OPEN_SECONDS + 1):
            raise Fail("Ctrl+Shift+P opened no palette")
        self.win.type(query)
        time.sleep(0.5)
        rows = sorted(
            (c for c in self.all_controls() if c.get("kind") == "palette-row" and c.get("group") == "palette-rows"),
            key=lambda c: c["box"][1],
        )
        label = rows[0].get("label") if rows else None
        if label != first:
            self.win.key("Escape")
            raise Fail(f"the first palette row for {query!r} is {label!r}, want {first!r}")
        self.win.x("key", "Return")
        return time.monotonic()

    def palette_open(self):
        line = self.win.screen("palette")
        return bool(line and line.get("popover"))

    def menu_open(self):
        line = self.win.screen("context-menu")
        return bool(line and line.get("popover"))

    def close_overlays(self):
        for _ in range(3):
            if not (self.palette_open() or self.menu_open() or self.landmark("settings-panel")
                    or self.landmark("about") or self.landmark("open-file")):
                return
            self.focus_window()
            self.win.key("Escape")
            time.sleep(0.4)


def run(number, body):
    wrong = []
    try:
        body(wrong)
    except (Fail, chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    check(number, not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- the checks


def window_one():
    """S1, S9 and S11 in one window."""
    s = Story()
    try:
        s.show_agents_tool()
        # B: the probe tool, a command that outlives the stop.
        s.owner.call(3, "agent_tool_set", tab_id=s.b, name=PROBE)
        s.type_into(s.b, f'sleep 20; echo "alive $?" > {s.home}/b.out\n')
        started = time.monotonic()
        # A second tab with an ACP agent whose permission waits, for the status line.
        tab = s.win.new_tab()
        pane = s.win.pane_of(tab)
        log = s.root / "fake.log"
        argv = [PYTHON, str(FAKE), "--scenario", str(SCENARIOS / "slow.json"), "--log", str(log)]
        s.owner.call(3, "agent_tool_set", tab_id=pane, name="pi")
        s.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(s.home), name="pi")
        s.owner.call(4, "agent_prompt", tab_id=pane, text="Go")
        s.win.x("windowfocus", "--sync", s.win.wid)
        s.win.key("ctrl+Tab")
        wait(lambda: s.win.workspace().get("active") == 0, 3)
        s.arm()
        before = []
        status = wait(lambda: (s.landmark("status-agents") or {}).get("text") == STATUS_BEFORE, 8)
        if not status:
            before.append(f"status-agents before the stop is {(s.landmark('status-agents') or {}).get('text')!r}, "
                          f"want {STATUS_BEFORE!r}")
        if not wait(lambda: s.switch_states() == [True, True], 2):
            before.append(f"the panes' Agent access switches before the stop are {s.switch_states()}")
        # The second tab's pane is listed too, with access off: A's and B's rows are the two checked ones.
        if not wait(lambda: s.tool_switches().count(True) == 2, 2):
            before.append(f"the tools panel's switches before the stop are {s.tool_switches()}, want two checked")
        if not wait(lambda: (s.landmark("agent-strip", 1) or {}).get("text") == PROBE, 5):
            before.append(f"B's agent-strip before the stop is {s.landmark('agent-strip', 1)!r}, want text {PROBE!r}")

        s1 = []
        s11 = list(before)
        s.click_pane(0)
        s.rewait()
        pressed = s.stop_key()
        s.stopped(pressed, s1, "keyboard in A")
        if wanted("S1"):
            check("S1", not s1, "; ".join(s1))

        if not wait(lambda: s.switch_states() == [False, False], STOP_SECONDS):
            s11.append(f"the panes' Agent access switches after the stop are {s.switch_states()}")
        if not wait(lambda: s.tool_switches() and not any(s.tool_switches()), STOP_SECONDS):
            s11.append(f"the tools panel's switches after the stop are {s.tool_switches()}")
        if not wait(lambda: s.notice() == NOTICE_STOP, STOP_SECONDS):
            s11.append(f"window-notice is {s.notice()!r}, want {NOTICE_STOP!r}")
        if not wait(lambda: s.landmark("status-agents") is None, STATUS_SECONDS):
            s11.append(f"status-agents still {(s.landmark('status-agents') or {}).get('text')!r} 3 s after the stop")
        if (s.landmark("agent-strip", 1) or {}).get("text") != PROBE:
            s11.append(f"B's agent-strip after the stop is {s.landmark('agent-strip', 1)!r}, want {PROBE!r}")
        if wanted("S11"):
            check("S11", not s11, "; ".join(s11))

        if wanted("S9"):
            out = s.home / "b.out"
            done = wait(lambda: out.exists() and out.read_text().strip(), max(0.0, 30 - (time.monotonic() - started)))
            text = out.read_text().strip() if out.exists() else None
            check("S9", done and text == "alive 0", f"~/b.out holds {text!r}, want 'alive 0'")
    finally:
        s.close()


def overlays():
    """S3 to S7 in one window: an overlay open, the stop key, the overlay still open."""
    s = Story()
    try:

        def settings_open():
            s.focus_window()
            s.win.key("ctrl+comma")
            return wait(lambda: s.landmark("settings-panel"), OPEN_SECONDS + 1)

        def popover_open():
            boxes = s.pane_boxes()
            x, y, w, h = boxes[0]
            s.focus_window()
            s.win.move(x + w / 2, y + h / 3)
            time.sleep(0.15)
            s.win.x("click", "3")
            return wait(s.menu_open, OPEN_SECONDS + 1)

        def palette_open():
            s.focus_window()
            s.win.key("ctrl+shift+p")
            return wait(s.palette_open, OPEN_SECONDS + 1)

        def about_open():
            s.palette("about", "About Boltty")
            return wait(lambda: s.landmark("about"), OPEN_SECONDS + 1)

        def open_file_open():
            s.focus_window()
            s.win.key("ctrl+shift+o")
            return wait(lambda: s.landmark("open-file"), OPEN_SECONDS + 1)

        steps = [
            ("S3", "Settings", settings_open, lambda: s.landmark("settings-panel")),
            ("S4", "the context menu", popover_open, None),
            ("S5", "the palette", palette_open, s.palette_open),
            ("S6", "About", about_open, lambda: s.landmark("about")),
            ("S7", "Open file", open_file_open, lambda: s.landmark("open-file")),
        ]
        for number, name, opener, still in steps:
            if not wanted(number):
                continue

            def body(wrong, name=name, opener=opener, still=still):
                s.close_overlays()
                s.click_pane(0)
                s.arm()
                if not opener():
                    raise Fail(f"{name} did not open")
                s.rewait()
                pressed = s.stop_key()
                s.stopped(pressed, wrong, f"with {name} open")
                if still is not None:
                    time.sleep(1.0)
                    if not still():
                        wrong.append(f"{name} closed on the stop key")

            run(number, body)
            s.close_overlays()
    finally:
        s.close()


def side_filter():
    s = Story()
    try:

        def body(wrong):
            s.arm()
            field = next(
                (c for c in s.win.controls() if c.get("kind") == "field" and c.get("label") == "Filter tabs"), None
            )
            if field is None:
                raise Fail("no field \"Filter tabs\" in the side tabs")
            s.focus_window()
            s.win.click_box(field["box"])
            if not wait(lambda: (s.win.screen(SCREEN) or {}).get("focus") == field["id"], 2):
                raise Fail("a click in \"Filter tabs\" did not give it the keyboard")
            pressed = s.stop_key()
            s.stopped(pressed, wrong, "keyboard in the side tabs' filter")
            time.sleep(0.5)
            if (s.win.screen(SCREEN) or {}).get("focus") != field["id"]:
                wrong.append("the filter lost the keyboard on the stop key")

        run("S2", body)
    finally:
        s.close()


def palette_stop_and_resume():
    """S8, then S13 after it."""
    s = Story()
    try:
        s8 = []
        try:
            s.click_pane(0)
            s.arm()
            pressed = s.palette("stop agents", "Stop agents")
            s.stopped(pressed, s8, "the palette's Stop agents")
        except (Fail, chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            s8.append(f"{type(error).__name__}: {error}")
        if wanted("S8"):
            check("S8", not s8, "; ".join(s8))
        if not wanted("S13"):
            return

        def body(wrong):
            s.close_overlays()
            # S13 needs a stopped server whatever S8 found: the owner's revoke_all makes sure.
            s.owner.call(4, "revoke_all")
            if s.open_tab_result() is None:
                raise Fail("an agent's open_tab succeeds right after revoke_all")
            s.click_pane(0)
            s.palette("resume agents", "Resume agents")
            if not wait(lambda: s.open_tab_result() is None, STOP_SECONDS):
                wrong.append(f"an agent's open_tab after Resume agents gives {s.open_tab_result()!r}")
            if not wait(lambda: s.notice() == NOTICE_RESUME, STOP_SECONDS):
                wrong.append(f"window-notice is {s.notice()!r}, want {NOTICE_RESUME!r}")
            states = [s.allowed(p) for p in s.panes_ab()]
            if any(states):
                wrong.append(f"permission_get on A, B after Resume agents is {states}, want both false")

        run("S13", body)
    finally:
        s.close()


def toggle():
    s = Story()
    try:

        def body(wrong):
            s.arm()

            def states():
                return [s.allowed(s.a), s.allowed(s.b)]

            s.click_pane(0)
            s.win.key("ctrl+shift+a")
            if not wait(lambda: states() == [False, True] and s.switch_states() == [False, True], STOP_SECONDS):
                wrong.append(f"Ctrl+Shift+A in A: permission_get {states()}, switches {s.switch_states()}, "
                             "want A off, B on")
            s.win.key("ctrl+shift+a")
            if not wait(lambda: states() == [True, True] and s.switch_states() == [True, True], STOP_SECONDS):
                wrong.append(f"Ctrl+Shift+A again in A: permission_get {states()}, switches {s.switch_states()}, "
                             "want both on")
            s.click_pane(1)
            s.palette("pane agent access", "Pane agent access")
            if not wait(lambda: states() == [True, False] and s.switch_states() == [True, False], STOP_SECONDS):
                wrong.append(f"the palette's Pane agent access in B: permission_get {states()}, switches "
                             f"{s.switch_states()}, want A on, B off")
            latch = s.open_tab_result()
            if latch is not None:
                wrong.append(f"after the toggles an agent's open_tab fails: {latch}")
            # After a stop the owner may still grant a pane; the latch stays.
            s.arm()
            s.click_pane(0)
            s.rewait()
            pressed = s.stop_key()
            s.stopped(pressed, wrong, "the stop before the grant")
            s.win.key("ctrl+shift+a")
            if not wait(lambda: states() == [True, False] and s.switch_states()[0] is True, STOP_SECONDS):
                wrong.append(f"Ctrl+Shift+A in A after a stop: permission_get {states()}, switches "
                             f"{s.switch_states()}, want A on, B off")
            latch = s.open_tab_result()
            if latch is None or LATCHED not in latch:
                wrong.append(f"after the grant an agent's open_tab gives {latch or 'a tab'}, want {LATCHED!r}")

        run("S10", body)
    finally:
        s.close()


def first_start():
    s = Story(ask_ai=True)
    try:

        def body(wrong):
            if not wait(lambda: s.landmark("ai-first-start"), 3):
                raise Fail("the first-start card does not show")
            s.arm()
            pressed = s.stop_key()
            s.stopped(pressed, wrong, "with the first-start card showing")
            time.sleep(1.0)
            if not s.landmark("ai-first-start"):
                wrong.append("the first-start card closed on the stop key")

        run("S12", body)
    finally:
        s.close()


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"unknown fault {FAULT!r}; known: {', '.join(sorted(FAULTS))}", file=sys.stderr)
        return 2
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        env = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe("flock", ["flock", GATE_LOCK, sys.executable, str(Path(__file__).resolve()), *ARGS], env)
    if not APP.exists():
        print(f"FAIL no window binary at {APP} (scripts/build-programs.sh --faults --release)")
        return 1
    groups = [
        (("S1", "S9", "S11"), window_one),
        (("S2",), side_filter),
        (("S3", "S4", "S5", "S6", "S7"), overlays),
        (("S8", "S13"), palette_stop_and_resume),
        (("S10",), toggle),
        (("S12",), first_start),
    ]
    for numbers, story in groups:
        if not wanted(*numbers):
            continue
        try:
            story()
        except (Fail, chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            for number in numbers:
                if number not in results and wanted(number):
                    check(number, False, f"set-up: {type(error).__name__}: {error}")
    if FAULT:
        target = FAULTS[FAULT]
        caught = results.get(target) is False
        print(f"{'CAUGHT' if caught else 'MISSED'} {FAULT} ({target})")
    passed = all(results.values()) and bool(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
