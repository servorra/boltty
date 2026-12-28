#!/usr/bin/env python3
"""Gate for the agent view's side tab, status line and tools panel states (plan S6, with B9's side tab state moved
here): an ACP agent's pane shows needs you, working, done (unread until seen) or failed on its side tab, the status
line counts the agents that need you and that work, the tools panel's Agents tool shows the pane's agent, its changes
and its access, and Post-AI mode hides all of it.

Usage: gate_agent_tabs.py [--app PATH] [--fault NAME] [--only T1|T2|...] [--keep]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) in agent_kit.AgentWindow (a
side_window.SideWindow at scale 1, 1200 x 800, under Xvfb), one fresh window per check, with the kit's settings
except: tab_style vertical so the side column shows, and one agent tool "claude" (command "claude") with no
acp_command. The agent is the fake ACP agent (README.md here), started on a pane through the owner API as
S2's gate fixes it, so this gate needs neither S5's Agent mode nor a picker:

    agent_tool_set {tab_id: pane, name: "claude"}       (v3: the pane's tool name, as the picker sets it)
    agent_start    {tab_id: pane, argv: [python3, fake_acp_agent.py, --scenario S, --log <work>/fake.log], cwd}
    agent_prompt   {tab_id: pane, text}

Record contract (to go into scripts/window-chrome/RECORD.md), all on the main-window record:
  landmark side-tab-row   as today (side tabs gate): one line per drawn row with tab, state, state_label, unread,
                          agent, mark. An ACP agent's pane gives state/state_label: waiting/"needs you" while one of
                          its permission requests waits; working/"working" while a turn runs with none waiting;
                          done/"done" after its turn ended; failed/"exit N" once the agent stopped with exit code
                          N != 0. agent true and mark the tool name's first letter in capitals ("C" for claude).
                          unread is true from the end of a turn in a pane that is not the focused one until that
                          pane is focused.
  landmark status-agents  index 0: the status line's agent counts, "text" exactly "Agents: " followed by the non-zero
                          parts of "N needs you" and "N working", in that order, joined with " · " (U+00B7 between
                          spaces), N counting the agent panes in that state; written absent ([0,0,0,0], "text" "")
                          while no agent needs you or works, and always in Post-AI mode.
  landmark agent-pane-info  index 0, while the tools panel shows the Agents tool and the focused pane has an ACP
                          agent: the "This pane's agent" section, with "agent" (the tool name) and "state" (the same
                          words as the side tab's state_label); absent otherwise.
  landmark agent-change   one per row of the Agents tool's Changes list, index in list order, for the focused pane's
                          agent: "file" (the edit's title as the agent named it), "added", "removed" (numbers) and
                          "text" exactly "<file> +<added> −<removed>" (U+2212 minus); absent rows written absent.
  controls                the Agents tool's access switch for a pane, kind "switch", label starting
                          "Agent access to " (as today); the tools panel's switcher, group "tools", segment "Agents".
Absent means a landmark line with box [0,0,0,0], as RECORD.md says.

Expected results, fixed before the run (seconds are the longest wait):
  T1 needs-you     "ask-run", prompt "Run the test": once agent_transcript holds a waiting permission (5 s), within
                   1 s tab 0's row is waiting / "needs you", agent true, mark "C"; status-agents "Agents: 1 needs you".
  T2 working       a scenario the gate writes (150 text chunks 40 ms apart), prompt "Go": once the transcript holds
                   text (5 s), within 1 s tab 0's row is working / "working"; status-agents "Agents: 1 working".
  T3 done-unread   tab 1 (Ctrl+Shift+T) gets the agent on "echo-prompt"; a click on tab 0's row (id 7000) makes tab 0
                   active; prompt "hello" to tab 1's pane: once its transcript ends in turn_end (5 s), within 1 s
                   tab 1's row is done / "done" with unread true and status-agents is absent; a click on tab 1's row
                   (id 7001): within 1 s its unread is false and it is still done / "done".
  T4 failed        "crash", prompt "Build it": once the transcript holds the stopped entry with exit 1 (3 s), within
                   1 s tab 0's row is failed / "exit 1" and status-agents is absent (the withdrawn request no longer
                   needs you).
  T5 counts        tab 0 on "ask-run" (prompt "Run the test", waiting as in T1) and tab 1 on T2's scenario (prompt
                   "Go", text in its transcript): once tab 0's row is waiting / "needs you" and tab 1's working /
                   "working" (2 s), status-agents reads exactly "Agents: 1 needs you · 1 working" on every look for
                   1 s (every 50 ms).
  T6 changes       "turn", prompt "Show how many panes need you": once its permission waits (5 s), Ctrl+Shift+B and
                   a click on the "Agents" segment (group tools): within 2 s agent-change 0 is file
                   "main_window/status.rs", added 6, removed 1, text "main_window/status.rs +6 −1", and no
                   agent-change 1 shows.
  T7 pane-agent    as T6: within 2 s agent-pane-info shows with agent "claude" and state "needs you"; after the
                   owner's agent_answer {permission_id "t3", option_id "allow_once"} the turn ends (5 s), and within
                   2 s its state is "done".
  T8 access        "ask-run" waiting as in T1, the tools panel on Agents: permission_get gives allow_agent A; a click on
                   the only switch labelled "Agent access to ..." makes permission_get give not A within 1 s, and
                   agent_transcript then still has the same pid and the permission still waiting.
  T9 post-ai       "turn" waiting as in T6, the tools panel on Agents; Post-AI mode switched on in Settings (Ctrl+, a
                   click on the switch "AI features", on by default, so the click turns AI off; Marc renamed the
                   switch on 2026-11-29; Escape): within 2 s tab 0's row has state "" and state_label "",
                   agent false; status-agents, agent-pane-info and every agent-change are absent; no segment
                   "Agents" in group tools.
  T10 two-need     tabs 0 and 1 (Ctrl+Shift+T) both on "ask-run", prompt "Run the test": once both transcripts hold a
                   waiting permission (5 s each) and both rows are waiting / "needs you" (2 s), status-agents reads
                   exactly "Agents: 2 need you" on every look for 1 s (one agent "needs you", two "need you").

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go in BOLTTY_CONTROL_FAULT (a boltty built with the control-faults feature), one per check:
  pending-not-needs-you T1, turn-not-working T2, done-stays-unread T3, crash-not-failed T4,
  status-agents-miscounted T5 (a waiting agent also counts as working), changes-miscounted T6 (+5),
  tools-agent-state-stale T7 (the state as it was when the tool opened), access-switch-noop T8,
  postai-tab-state T9 (the side tab keeps its agent state),
  status-needs-singular T10 ("needs you" for any count).
"""

import json
import os
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))

from agent_kit import FAKE, FIXED_PATH, PYTHON, AgentWindow, Fail, SideWindow, until

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
TOOL = "claude"
VERTICAL = "  <tab_style>vertical</tab_style>\n"
SEP = " · "
MINUS = "−"
# How long T5's count must stay right once both panes' rows show their states.
HOLD = 1.0

NAMES = {
    "T1": "needs-you",
    "T2": "working",
    "T3": "done-unread",
    "T4": "failed",
    "T5": "counts",
    "T6": "changes",
    "T7": "pane-agent",
    "T8": "access",
    "T9": "post-ai",
    "T10": "two-need",
}
FAULTS = {
    "pending-not-needs-you": "T1",
    "turn-not-working": "T2",
    "done-stays-unread": "T3",
    "crash-not-failed": "T4",
    "status-agents-miscounted": "T5",
    "changes-miscounted": "T6",
    "tools-agent-state-stale": "T7",
    "access-switch-noop": "T8",
    "postai-tab-state": "T9",
    "status-needs-singular": "T10",
}
WORKING_SCENARIO = {
    "about": "A long turn with no permission request: 150 text chunks 40 ms apart.",
    "turns": [[{"say_repeat": {"count": 150, "every_ms": 40, "text": "step {i} "}}]],
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def wait_for(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


class Agents:
    """The window of one check and its agents, started through the owner API."""

    def __init__(self, win):
        self.win = win
        self.owner = win.owner
        self.log = Path(win.fake_log)
        self.home = win.work / "home"

    def scenario_file(self, name, content):
        path = self.win.work / f"{name}.json"
        path.write_text(json.dumps(content), encoding="utf-8")
        return str(path)

    def start(self, tab, scenario, prompt=None):
        """Starts the fake agent on `scenario` in tab `tab`'s focused pane; returns the pane."""
        pane = self.win.pane_of(tab)
        self.owner.call(3, "agent_tool_set", tab_id=pane, name=TOOL)
        argv = [PYTHON, str(FAKE), "--scenario", scenario, "--log", str(self.log)]
        self.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(self.home))
        if prompt is not None:
            self.owner.call(4, "agent_prompt", tab_id=pane, text=prompt)
        return pane

    def entries(self, pane):
        return self.owner.call(4, "agent_transcript", tab_id=pane)

    def kinds(self, pane):
        return [e.get("kind") for e in self.entries(pane)["entries"]]

    def waiting(self, pane, seconds=5):
        def found():
            return any(
                e.get("kind") == "permission"
                and e.get("state", {}).get("state") == "waiting"
                for e in self.entries(pane)["entries"]
            )

        if not wait_for(found, seconds):
            raise Fail(
                f"no waiting permission within {seconds} s (kinds {self.kinds(pane)})"
            )

    def has_text(self, pane, seconds=5):
        if not wait_for(lambda: "text" in self.kinds(pane), seconds):
            raise Fail(
                f"no text in the transcript within {seconds} s (kinds {self.kinds(pane)})"
            )

    # the record

    def row(self, tab):
        return self.win.rows_by_tab().get(tab, {})

    def row_state(self, tab):
        row = self.row(tab)
        return row.get("state"), row.get("state_label")

    def mark(self, name, index=0):
        line = self.win.landmark_lines(name).get(index)
        return line if line and shown(line.get("box")) else None

    def status_text(self):
        line = self.mark("status-agents")
        return line.get("text") if line else None

    def changes(self):
        lines = self.win.landmark_lines("agent-change")
        return [lines[i] for i in sorted(lines) if shown(lines[i].get("box"))]

    def segments(self, group="tools"):
        return [c.get("label") for c in self.win.controls() if c.get("group") == group]

    def open_agents_tool(self):
        self.win.x("windowfocus", "--sync", self.win.wid)
        self.win.key("ctrl+shift+b")
        segment = wait_for(
            lambda: next(
                (
                    c
                    for c in self.win.controls()
                    if c.get("group") == "tools" and c.get("label") == "Agents"
                ),
                None,
            ),
            2,
        )
        if not segment:
            raise Fail(
                f"Ctrl+Shift+B showed no 'Agents' segment in group tools within 2 s ({self.segments()})"
            )
        self.win.click_box(segment["box"])
        self.win.away()

    def post_ai_on(self):
        win = self.win
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+comma")
        switch = wait_for(
            lambda: next(
                (
                    c
                    for c in (win.screen("settings") or {}).get("controls", [])
                    if c.get("kind") == "switch" and c.get("label") == "AI features"
                ),
                None,
            ),
            2,
        )
        if not switch:
            raise Fail("Ctrl+, showed no switch 'AI features' within 2 s")
        win.click_box(switch["box"])
        win.away()
        time.sleep(0.5)
        win.key("Escape")


def config_writer(work):
    """The kit's standard settings with side tabs and one agent tool, claude, and no acp_command: the agents here
    start through the owner API, so this gate does not depend on S5's settings."""
    work.mkdir(parents=True, exist_ok=True)
    path = work / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n"
        "  <restore_layout>false</restore_layout>\n"
        "  <tools_panel>off</tools_panel>\n"
        "  <command_input>editor</command_input>\n"
        "  <cursor_blink>off</cursor_blink>\n"
        "  <animations>false</animations>\n"
        "  <post_ai>false</post_ai>\n"
        f"{VERTICAL}"
        f"  <agents>\n    <agent><name>{TOOL}</name><command>{TOOL}</command></agent>\n  </agents>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


class TabsWindow(AgentWindow):
    """agent_kit.AgentWindow with this gate's settings file."""

    def __enter__(self):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-agent-tabs-"))
        log = self.work / "fake.log"
        env = {"SHELL": "/bin/bash", "PATH": FIXED_PATH, "FAKE_ACP_LOG": str(log)}
        self.win = SideWindow(
            self.work,
            self.app,
            {},
            fault=self.fault,
            extra_env=env,
            keep=self.keep,
            config_file=config_writer,
        )
        self.win.fake_log = log
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        if "using the default settings" in self.win.errors():
            raise Fail(
                f"the window refused the gate's settings: {self.win.errors()[-300:]}"
            )
        time.sleep(1.0)
        return self.win


def window():
    return TabsWindow(APP, fault=FAULT, keep=KEEP)


def expect(wrong, seconds, test, describe):
    """Waits up to `seconds` for `test()`; on a timeout adds `describe()` to `wrong`."""
    if not wait_for(test, seconds):
        wrong.append(describe())


# ---------------------------------------------------------------- the checks


def t1(a):
    pane = a.start(0, "ask-run", "Run the test")
    a.waiting(pane)
    wrong = []
    expect(
        wrong,
        1,
        lambda: (
            (a.row_state(0), a.row(0).get("agent"), a.row(0).get("mark"))
            == (("waiting", "needs you"), True, "C")
        ),
        lambda: (
            f"tab 0 row {a.row_state(0)}, agent {a.row(0).get('agent')}, mark {a.row(0).get('mark')!r}; "
            "want waiting/'needs you', agent, mark 'C'"
        ),
    )
    expect(
        wrong,
        1,
        lambda: a.status_text() == "Agents: 1 needs you",
        lambda: f"status-agents {a.status_text()!r}, want 'Agents: 1 needs you'",
    )
    check("T1", not wrong, "; ".join(wrong))


def t2(a):
    pane = a.start(0, a.scenario_file("working", WORKING_SCENARIO), "Go")
    a.has_text(pane)
    wrong = []
    expect(
        wrong,
        1,
        lambda: a.row_state(0) == ("working", "working"),
        lambda: f"tab 0 row {a.row_state(0)}, want working/'working'",
    )
    expect(
        wrong,
        1,
        lambda: a.status_text() == "Agents: 1 working",
        lambda: f"status-agents {a.status_text()!r}, want 'Agents: 1 working'",
    )
    check("T2", not wrong, "; ".join(wrong))


def t3(a):
    tab = a.win.new_tab()
    if tab != 1:
        raise Fail(f"the new tab has index {tab}, want 1")
    pane = a.start(1, "echo-prompt")
    first = a.win.control(7000)
    if not first:
        raise Fail("no side-tab row control 7000 for tab 0")
    a.win.click_box(first["box"])
    a.win.away()
    if not wait_for(lambda: a.win.workspace().get("active") == 0, 2):
        raise Fail(
            f"a click on row 7000 left the active tab {a.win.workspace().get('active')}, want 0"
        )
    a.owner.call(4, "agent_prompt", tab_id=pane, text="hello")
    if not wait_for(lambda: (a.kinds(pane) or [None])[-1] == "turn_end", 5):
        raise Fail(f"tab 1's turn did not end within 5 s (kinds {a.kinds(pane)})")
    wrong = []
    expect(
        wrong,
        1,
        lambda: (a.row_state(1), a.row(1).get("unread")) == (("done", "done"), True),
        lambda: (
            f"tab 1 row {a.row_state(1)}, unread {a.row(1).get('unread')}; want done/'done', unread"
        ),
    )
    expect(
        wrong,
        1,
        lambda: a.status_text() is None,
        lambda: f"status-agents {a.status_text()!r}, want absent",
    )
    second = a.win.control(7001)
    if not second:
        wrong.append("no side-tab row control 7001 for tab 1")
    else:
        a.win.click_box(second["box"])
        a.win.away()
        expect(
            wrong,
            1,
            lambda: (
                (a.row_state(1), a.row(1).get("unread")) == (("done", "done"), False)
            ),
            lambda: (
                f"after its row was clicked tab 1 row {a.row_state(1)}, unread {a.row(1).get('unread')}; "
                "want done/'done', not unread"
            ),
        )
    check("T3", not wrong, "; ".join(wrong))


def t4(a):
    pane = a.start(0, "crash", "Build it")
    if not wait_for(
        lambda: any(
            e.get("kind") == "stopped" and e.get("exit") == 1
            for e in a.entries(pane)["entries"]
        ),
        3,
    ):
        raise Fail(f"no stopped entry with exit 1 within 3 s (kinds {a.kinds(pane)})")
    wrong = []
    expect(
        wrong,
        1,
        lambda: a.row_state(0) == ("failed", "exit 1"),
        lambda: f"tab 0 row {a.row_state(0)}, want failed/'exit 1'",
    )
    expect(
        wrong,
        1,
        lambda: a.status_text() is None,
        lambda: f"status-agents {a.status_text()!r}, want absent",
    )
    check("T4", not wrong, "; ".join(wrong))


def t5(a):
    first = a.start(0, "ask-run", "Run the test")
    a.waiting(first)
    if a.win.new_tab() != 1:
        raise Fail("the new tab is not tab 1")
    second = a.start(1, a.scenario_file("working", WORKING_SCENARIO), "Go")
    a.has_text(second)
    want = f"Agents: 1 needs you{SEP}1 working"
    wrong = []
    # The window must have seen both panes first: a count read before it saw the second could match by chance.
    settled = wait_for(
        lambda: (
            a.row_state(0) == ("waiting", "needs you")
            and a.row_state(1) == ("working", "working")
        ),
        2,
    )
    if not settled:
        wrong.append(
            f"rows tab 0 {a.row_state(0)}, tab 1 {a.row_state(1)}; want waiting/needs you, working/working"
        )
    else:
        seen = []
        deadline = time.monotonic() + HOLD
        while time.monotonic() < deadline:
            seen.append(a.status_text())
            time.sleep(0.05)
        if any(text != want for text in seen):
            wrong.append(
                f"status-agents over {HOLD} s read {sorted(set(map(str, seen)))}, want only {want!r}"
            )
    check("T5", not wrong, "; ".join(wrong))


def turn_waiting_with_tool(a):
    pane = a.start(0, "turn", "Show how many panes need you")
    a.waiting(pane)
    a.open_agents_tool()
    return pane


def t6(a):
    turn_waiting_with_tool(a)
    want = {
        "file": "main_window/status.rs",
        "added": 6,
        "removed": 1,
        "text": f"main_window/status.rs +6 {MINUS}1",
    }

    def first():
        changes = a.changes()
        return (
            changes
            and {k: changes[0].get(k) for k in want} == want
            and len(changes) == 1
        )

    wrong = []
    expect(
        wrong,
        2,
        first,
        lambda: (
            f"agent-change rows {[{k: c.get(k) for k in want} for c in a.changes()]}, want exactly [{want}]"
        ),
    )
    check("T6", not wrong, "; ".join(wrong))


def t7(a):
    pane = turn_waiting_with_tool(a)

    def info(state):
        line = a.mark("agent-pane-info")
        return bool(line) and line.get("agent") == TOOL and line.get("state") == state

    def describe(state):
        line = a.mark("agent-pane-info")
        got = {k: line.get(k) for k in ("agent", "state")} if line else None
        return f"agent-pane-info {got}, want agent {TOOL!r}, state {state!r}"

    wrong = []
    expect(wrong, 2, lambda: info("needs you"), lambda: describe("needs you"))
    a.owner.call(
        4, "agent_answer", tab_id=pane, permission_id="t3", option_id="allow_once"
    )
    if not wait_for(lambda: (a.kinds(pane) or [None])[-1] == "turn_end", 5):
        wrong.append(
            f"the turn did not end within 5 s of the answer (kinds {a.kinds(pane)})"
        )
    expect(wrong, 2, lambda: info("done"), lambda: describe("done"))
    check("T7", not wrong, "; ".join(wrong))


def t8(a):
    pane = a.start(0, "ask-run", "Run the test")
    a.waiting(pane)
    pid = a.entries(pane)["pid"]
    a.open_agents_tool()
    before = a.owner.call(3, "permission_get", tab_id=pane)["allow_agent"]
    switches = wait_for(
        lambda: [
            c
            for c in a.win.controls()
            if c.get("kind") == "switch"
            and str(c.get("label", "")).startswith("Agent access to ")
        ],
        2,
    )
    wrong = []
    if not switches or len(switches) != 1:
        wrong.append(
            f"{len(switches or [])} switches labelled 'Agent access to ...', want 1"
        )
    else:
        a.win.click_box(switches[0]["box"])
        a.win.away()
        expect(
            wrong,
            1,
            lambda: (
                a.owner.call(3, "permission_get", tab_id=pane)["allow_agent"]
                == (not before)
            ),
            lambda: f"allow_agent still {before} 1 s after the switch was clicked",
        )
        reply = a.entries(pane)
        still = any(
            e.get("kind") == "permission"
            and e.get("state", {}).get("state") == "waiting"
            for e in reply["entries"]
        )
        if reply["pid"] != pid or not still:
            wrong.append(
                f"after the switch the agent has pid {reply['pid']} (was {pid}), permission waiting {still}"
            )
    check("T8", not wrong, "; ".join(wrong))


def t9(a):
    turn_waiting_with_tool(a)
    if not wait_for(lambda: a.row_state(0) == ("waiting", "needs you"), 2):
        raise Fail(
            f"before Post-AI tab 0 row is {a.row_state(0)}, want waiting/'needs you'"
        )
    a.post_ai_on()

    def gone():
        return (
            a.row_state(0) == ("", "")
            and a.row(0).get("agent") is False
            and a.status_text() is None
            and a.mark("agent-pane-info") is None
            and not a.changes()
            and "Agents" not in a.segments()
        )

    wrong = []
    expect(
        wrong,
        2,
        gone,
        lambda: (
            f"in Post-AI mode tab 0 row {a.row_state(0)} agent {a.row(0).get('agent')}, status-agents "
            f"{a.status_text()!r}, agent-pane-info {bool(a.mark('agent-pane-info'))}, agent-change {len(a.changes())}, "
            f"tools segments {a.segments()}; want '', '', not an agent, and none of the rest"
        ),
    )
    check("T9", not wrong, "; ".join(wrong))


def t10(a):
    first = a.start(0, "ask-run", "Run the test")
    a.waiting(first)
    if a.win.new_tab() != 1:
        raise Fail("the new tab is not tab 1")
    second = a.start(1, "ask-run", "Run the test")
    a.waiting(second)
    want = "Agents: 2 need you"
    wrong = []
    if not wait_for(lambda: a.row_state(0) == a.row_state(1) == ("waiting", "needs you"), 2):
        wrong.append(f"rows tab 0 {a.row_state(0)}, tab 1 {a.row_state(1)}; want both waiting/needs you")
    else:
        seen = []
        deadline = time.monotonic() + HOLD
        while time.monotonic() < deadline:
            seen.append(a.status_text())
            time.sleep(0.05)
        if any(text != want for text in seen):
            wrong.append(f"status-agents over {HOLD} s read {sorted(set(map(str, seen)))}, want only {want!r}")
    check("T10", not wrong, "; ".join(wrong))


CHECKS = {
    "T1": t1,
    "T2": t2,
    "T3": t3,
    "T4": t4,
    "T5": t5,
    "T6": t6,
    "T7": t7,
    "T8": t8,
    "T9": t9,
    "T10": t10,
}


def main():
    if unknown := [ONLY] if ONLY and ONLY not in CHECKS else []:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(CHECKS)}", file=sys.stderr)
        return 2
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            with window() as win:
                CHECKS[number](Agents(win))
        except (Fail, OSError, ValueError, KeyError, TypeError) as error:
            check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
