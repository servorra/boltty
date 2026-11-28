#!/usr/bin/env python3
"""Gate for the agent view's Blocks view in boltty-gpui (plan S4; Marc, Y41 C, Y45 A, Y48 A): the strip, the rows,
the cards, the prompt box and the Blocks/Terminal switch, drawn by the window from an ACP agent's transcript.

Usage: gate_agent_view.py [--app PATH] [--fault NAME] [--only B1|B2|...] [--keep]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb in the window chrome
harness (chrome_harness.RealWindow, with the controls gate's config: one pane, the dark theme, no animation), one
fresh window per check. The agent is the fake ACP agent (README.md here), started on the window's first pane through
the owner API exactly as S2's gate fixes it, so this gate needs neither S5's Agent mode nor a picker:

    agent_tool_set {tab_id, name: "claude"}                      (the pane's tool name, as the picker sets it)
    agent_start    {tab_id, argv: [python3, fake_acp_agent.py, --scenario S, --log <work>/fake.log], cwd}
    agent_prompt   {tab_id, text}                                 (where a check sends the prompt itself)

The window shows the pane in Blocks once its server tab has an ACP agent.

Record contract (to go into scripts/window-chrome/RECORD.md), written by the focused agent pane:
  landmark agent-strip        one per pane showing a strip, index in the panes' reading order, "text" the pane's
                              tool name (shared with S7's strip)
  landmark agent-row          one per row drawn on screen, index in reading order from 0, with "kind" (you, say,
                              tool, edit, ask, stopped), "text" (the row's first line, at most 200 characters) and
                              "tail" (its last line, at most 200 characters); rows out of view are written absent
  landmark agent-card         one per card drawn (an edit's diff card, a permission card), index in reading order,
                              "kind" "edit" or "ask"; landmark agent-card-header the same card's header band
  landmark agent-prompt       index 0, the prompt box, with "text" (its text, lines joined with "\\n") and
                              "takes_keys" (true while it has the keyboard)
  landmark agent-terminal     index 0 while the Terminal side shows: its text area, "text" the whole transcript as
                              the Terminal side shows it (Y45 A); written absent on the Blocks side
  controls (main-window)      group agent-strip: segments "Blocks" and "Terminal" (axis horizontal, "checked" on the
                              side shown); group agent-turn: one control per tool row (it opens and closes the row);
                              group agent-ask: one button per option of the waiting permission, label the agent's
                              option name, in the agent's order; the prompt box: a control of kind "field" inside the
                              agent-prompt box
Absent means a landmark line with box [0,0,0,0], as RECORD.md says.

Expected results, fixed before the run (d is the scale: device px = logical px x d; seconds are the longest wait):
  B1 sizes          at scale 1 and 1.5, "turn" prompted through the API, once its permission's buttons show (5 s):
                    agent-strip 40d high; every tool row (agent-row kind tool) 30d high with corner radius 8d; every
                    card's corner radius 10d and its header 36d high; between two rows drawn one after the other
                    10d; the prompt box's corner radius 10d and its left, right and bottom edges 12d inside the
                    pane landmark's. Heights exactly (record boxes are whole device px, every height x 1.5 is whole, and
                    +-1 would let a 39 px strip pass; a box is the outer box, borders and dividers included); gaps
                    and insets +-1 device px (positions snap); radii +-1 device px, fitted to the top-left corner's
                    pixels as the design gate fits the pane's.
  B2 controls       the controls gate (scripts/window-chrome/gate-controls.py, imported, its checks unchanged) on the
                    main window at scale 1 and 1.5 with "ask-run" waiting for its answer: first the agent controls
                    must be there (segments Blocks and Terminal in agent-strip; buttons "Allow once", "Always allow
                    cargo test", "Deny" in agent-ask; a field inside agent-prompt), then every check of the gate
                    passes for that screen: record, whole pixels, heights, radius, focus ring, colours, hit boxes,
                    release, tab order in reading order (strip, rows, card, prompt box), arrows, Enter and Space.
                    The harmless control it fires is the Blocks segment, already chosen.
  B3 click-only     "ask-run": once the card shows, Tab is pressed until a control of agent-ask has the keyboard
                    (at most 80 times); it is "Allow once"; 5 s later the log holds 0 permission responses. A click
                    on "Allow once" then gives exactly 1 response, optionId allow_once, within 2 s, and one activate
                    line for "Allow once" via "release". A second prompt ("Again", API) brings a new card; Tab to it
                    as before and Enter give a 2nd response, allow_once, and an activate line via "key".
  B4 prompt-enter   "ask-run": a click in the prompt box, `Run the test` typed and Enter: the log's first prompt is
                    "Run the test" (5 s). Once the card shows, the prompt box still has the keyboard (takes_keys true);
                    `hello` typed and Enter: the log's prompts are exactly ["Run the test", "hello"] and it holds 0
                    permission responses (Y48 A).
  B5 always-scope   "ask-scope": a click on "Always allow cargo test" gives 1 response, optionId allow_always (2 s).
                    The agent's second request, `cargo test; rm -rf ~`, then shows a card again (its buttons in
                    agent-ask, and an agent-row of kind ask whose text holds "rm -rf ~", 3 s), and 5 s later the log
                    still holds exactly 1 response. Boltty keeps no allow list; only the agent decides what its
                    allow_always covers.
  B6 post-ai        "turn", its card showing; Post-AI mode switched on in Settings (Ctrl+, a click on "Post-AI mode",
                    Escape): within 2 s no control in agent-strip, agent-turn or agent-ask, no agent-* landmark shown
                    (strip, row, card, card header, prompt, terminal), no segment "Agent" (group command-mode) and
                    no segment "Agents" (group tools); Ctrl+Shift+G writes no agent-picker screen with controls in
                    1 s; Ctrl+Shift+P's palette lists no row whose label holds "agent" (any case).
  B7 terminal-side  "turn", its card showing; a click on the Terminal segment: within 2 s the agent-terminal landmark
                    shows and its text holds "Searched status-count" and
                    "+    let waiting = self.panes_needing_you(cx);".
  B8 flood          "flood" prompted through the API: an agent-row whose tail is "flood-end" shows within 2 s of the
                    fake's last line (the log's last "out" time), and among the frames drawn after the first second
                    of the flood (the frame trace's draw lines) none took over 50 ms.
  B9 crash          "crash" prompted through the API: within 3 s an agent-row of kind stopped with text
                    "claude stopped (exit 1)" shows, and no control of agent-ask and no agent-card is shown.
  B10 multi-line    "echo-prompt": in the prompt box `line one`, Shift+Enter, then the box's text is "line one\\n" and
                    the log holds no prompt (1 s); `line two` and Enter: the log's prompt is "line one\\nline two".

Prints one "PASS Bn name" or "FAIL Bn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go in BOLTTY_CONTROL_FAULT (a boltty-gpui built with the control-faults feature), one per check:
  agent-strip-39 B1, agent-card-out-of-tab-order B2, approval-on-focus B3, card-steals-focus B4,
  always-allow-prefix-match B5, postai-shows-agent-strip B6, terminal-side-empty B7, agent-redraw-all-rows B8,
  crash-keeps-card B9, shift-enter-sends B10.
The design gate (scripts/window-chrome/gate-design-tokens.py) runs unchanged beside this one: its check 1 reads every
file in crates/boltty-gpui/src, the agent view's included, for sizes and colours not taken from the tokens.
"""

import importlib.util
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
CHROME = HERE.parent / "window-chrome"
sys.path.insert(0, str(CHROME))
import itertools

from chrome_harness import Fail, RealWindow, until
from chrome_pixels import circle_fit_radius

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
PYTHON = "/usr/bin/python3"
FAKE = HERE / "fake_acp_agent.py"
TOOL = "claude"
SCREEN = "main-window"
AGENT_GROUPS = ("agent-strip", "agent-turn", "agent-ask")
AGENT_LANDMARKS = ("agent-strip", "agent-row", "agent-card", "agent-card-header", "agent-prompt", "agent-terminal")
ASK_RUN_OPTIONS = ["Allow once", "Always allow cargo test", "Deny"]
WAITING_LINE = "+    let waiting = self.panes_needing_you(cx);"

NAMES = {
    "B1": "sizes",
    "B2": "controls",
    "B3": "click-only",
    "B4": "prompt-enter",
    "B5": "always-scope",
    "B6": "post-ai",
    "B7": "terminal-side",
    "B8": "flood",
    "B9": "crash",
    "B10": "multi-line",
}
FAULTS = {
    "agent-strip-39": "B1",
    "agent-card-out-of-tab-order": "B2",
    "approval-on-focus": "B3",
    "card-steals-focus": "B4",
    "always-allow-prefix-match": "B5",
    "postai-shows-agent-strip": "B6",
    "terminal-side-empty": "B7",
    "agent-redraw-all-rows": "B8",
    "crash-keeps-card": "B9",
    "shift-enter-sends": "B10",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def wait_for(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


# ---------------------------------------------------------------- the controls gate, imported


def controls_gate():
    """scripts/window-chrome/gate-controls.py as a module, its arguments those of a run at scales 1 and 1.5."""
    saved = sys.argv
    sys.argv = [str(CHROME / "gate-controls.py"), "--scales", "1,1.5", *(["--keep"] if KEEP else [])]
    try:
        spec = importlib.util.spec_from_file_location("gate_controls", CHROME / "gate-controls.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    finally:
        sys.argv = saved
    return module


GC = controls_gate()

# ---------------------------------------------------------------- the window and its record


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


class AgentView:
    """One window at `scale` with the fake agent on its first pane."""

    def __init__(self, scale=1):
        self.root = Path(tempfile.mkdtemp(prefix="boltty-agent-blocks-"))
        self.win = RealWindow(scale, self.root, APP, GC.CONFIG, FAULT, KEEP)
        until(lambda: self.win.screen(SCREEN), "the window draws", 20)
        time.sleep(1)
        self.log = self.win.work / "fake.log"
        self.pane = self.win.first_pane()

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.root, ignore_errors=True)

    # the agent

    def start(self, scenario, prompt=None):
        owner = self.win.owner
        owner.call(3, "agent_tool_set", tab_id=self.pane, name=TOOL)
        argv = [PYTHON, str(FAKE), "--scenario", scenario, "--log", str(self.log)]
        owner.call(4, "agent_start", tab_id=self.pane, argv=argv, cwd=str(self.win.work / "home/HIH"))
        if not wait_for(lambda: self.strips(), 3):
            raise Fail("no agent-strip within 3 s of agent_start: the pane did not turn to Blocks")
        if prompt is not None:
            owner.call(4, "agent_prompt", tab_id=self.pane, text=prompt)

    def fake_lines(self):
        if not self.log.exists():
            return []
        out = []
        for line in self.log.read_text(encoding="utf-8", errors="replace").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                continue
        return out

    def responses(self):
        lines = self.fake_lines()
        asked = {
            line["msg"]["id"]
            for line in lines
            if line.get("dir") == "out" and line.get("msg", {}).get("method") == "session/request_permission"
        }
        return [
            (line["msg"].get("result") or {}).get("outcome")
            for line in lines
            if line.get("dir") == "in"
            and "msg" in line
            and "method" not in line["msg"]
            and line["msg"].get("id") in asked
        ]

    def prompts(self):
        return [
            "".join(b.get("text", "") for b in line["msg"]["params"].get("prompt", []) if b.get("type") == "text")
            for line in self.fake_lines()
            if line.get("dir") == "in" and line.get("msg", {}).get("method") == "session/prompt"
        ]

    def last_sent(self):
        sent = [line["t"] for line in self.fake_lines() if line.get("dir") == "out"]
        return sent[-1] if sent else None

    # the record

    def marks(self, name):
        """{index: line} of the landmarks `name` shown now."""
        return {i: line for i, line in landmark_lines(self.win, name).items() if shown(line.get("box"))}

    def strips(self):
        return self.marks("agent-strip")

    def rows(self):
        return [line for _, line in sorted(self.marks("agent-row").items())]

    def controls(self, group=None):
        line = self.win.screen(SCREEN)
        found = line.get("controls", []) if line else []
        return [c for c in found if group is None or c.get("group") == group]

    def labels(self, group):
        return [c.get("label") for c in self.controls(group)]

    def focused(self):
        line = self.win.screen(SCREEN) or {}
        ident = line.get("focus")
        return next((c for c in line.get("controls", []) if c.get("id") == ident), None)

    def activations(self):
        return self.win.activations(SCREEN)

    def prompt_box(self):
        return self.marks("agent-prompt").get(0)

    def click(self, box):
        x, y, w, h = box
        self.win.move(x + w / 2, y + h / 2)
        time.sleep(0.15)
        self.win.x("click", "1")
        time.sleep(0.3)

    def click_label(self, group, label):
        control = next((c for c in self.controls(group) if c.get("label") == label), None)
        if control is None:
            raise Fail(f"no control {label!r} in {group} (it has {self.labels(group)})")
        self.click(control["box"])
        self.win.away()

    def tab_to(self, group, presses=80):
        """Tab until a control of `group` has the keyboard; that control, or None."""
        for _ in range(presses):
            focused = self.focused()
            if focused and focused.get("group") == group:
                return focused
            self.win.key("Tab")
        focused = self.focused()
        return focused if focused and focused.get("group") == group else None

    def card_waiting(self, options=ASK_RUN_OPTIONS, seconds=5):
        if not wait_for(lambda: self.labels("agent-ask") == options, seconds):
            raise Fail(f"no card with buttons {options} within {seconds} s (agent-ask: {self.labels('agent-ask')})")


def landmark_lines(win, name):
    """{index: line}: the last landmark line written for each index of `name`."""
    latest = {}
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == name:
            latest[line.get("index", 0)] = line
    return latest


def post_ai_on(view):
    win = view.win
    win.key("ctrl+comma")
    switch = wait_for(
        lambda: next(
            (
                c
                for c in (win.screen("settings") or {}).get("controls", [])
                if c.get("kind") == "switch" and c.get("label") == "Post-AI mode"
            ),
            None,
        ),
        2,
    )
    if not switch:
        raise Fail("Ctrl+, showed no switch 'Post-AI mode' within 2 s")
    view.click(switch["box"])
    win.away()
    time.sleep(0.5)
    win.key("Escape")


# ---------------------------------------------------------------- pixels


def corner_radius(image, box, expected):
    """The top-left corner radius of `box`, fitted to its pixels: coverage of the shape against the ground just left
    of it, the shape's outermost grey (its border, else its fill) and its fill both counting whole."""
    x, y, w, h = (int(v) for v in box)
    grey = image.mean(axis=2)
    base = grey[y + h // 2, max(0, x - 3)]
    edge = grey[y + h // 2, x]
    fill = grey[y + h // 2, x + 3]
    if abs(edge - base) < 6 and abs(fill - base) < 6:
        return None
    outer = edge if abs(edge - base) >= 6 else fill
    cov = np.clip((grey - base) / (outer - base), 0, 1)
    cov[np.abs(grey - fill) <= 3] = 1
    cov[np.abs(grey - edge) <= 3] = 1
    try:
        return circle_fit_radius(cov, x, y, y + h // 2, x + w // 2, int(3 * expected) + 4, 2 * expected)
    except ValueError:
        return None


# ---------------------------------------------------------------- the checks


def b1():
    wrong = []
    for scale in (1, 1.5):
        view = AgentView(scale)
        try:
            view.start("turn", "Show how many panes need you")
            view.card_waiting(["Accept", "Always accept edits", "Reject"])
            time.sleep(0.5)
            d = scale
            image = view.win.shot("b1")
            near = lambda got, want: got is not None and abs(got - want) <= 1
            strip = view.strips().get(0)
            if not strip or strip["box"][3] != 40 * d:
                wrong.append(f"@{d:g} strip {strip and strip['box']}, want {40 * d:g} high")
            rows = view.rows()
            tools = [r for r in rows if r.get("kind") == "tool"]
            if not tools:
                wrong.append(f"@{d:g} no tool rows (kinds {[r.get('kind') for r in rows]})")
            for row in tools:
                if row["box"][3] != 30 * d:
                    wrong.append(f"@{d:g} tool row {row['box']}, want {30 * d:g} high")
                radius = corner_radius(image, row["box"], 8 * d)
                if not near(radius, 8 * d):
                    wrong.append(f"@{d:g} tool row radius {radius}, want {8 * d:g}")
            for above, below in itertools.pairwise(rows):
                gap = below["box"][1] - (above["box"][1] + above["box"][3])
                if not near(gap, 10 * d):
                    wrong.append(
                        f"@{d:g} gap {gap} between {above.get('kind')} and {below.get('kind')} rows, want {10 * d:g}"
                    )
            cards = view.marks("agent-card")
            headers = view.marks("agent-card-header")
            if not cards:
                wrong.append(f"@{d:g} no agent-card")
            for index, card in cards.items():
                radius = corner_radius(image, card["box"], 10 * d)
                if not near(radius, 10 * d):
                    wrong.append(f"@{d:g} card {index} radius {radius}, want {10 * d:g}")
                header = headers.get(index)
                if not header or header["box"][3] != 36 * d:
                    wrong.append(f"@{d:g} card {index} header {header and header['box']}, want {36 * d:g} high")
            prompt = view.prompt_box()
            pane = (landmark_lines(view.win, "pane").get(0) or {}).get("box")
            if not prompt or not shown(pane):
                wrong.append(f"@{d:g} prompt box {prompt and prompt['box']}, pane {pane}")
            else:
                px, py, pw, ph = prompt["box"]
                ax, ay, aw, ah = pane
                for side, got in (("left", px - ax), ("right", ax + aw - px - pw), ("bottom", ay + ah - py - ph)):
                    if not near(got, 12 * d):
                        wrong.append(f"@{d:g} prompt box {side} inset {got}, want {12 * d:g}")
                radius = corner_radius(image, prompt["box"], 10 * d)
                if not near(radius, 10 * d):
                    wrong.append(f"@{d:g} prompt box radius {radius}, want {10 * d:g}")
        finally:
            view.close()
    check("B1", not wrong, "; ".join(wrong[:5]))


def b2():
    failed_before = len(GC.FAILED)

    def open_agent_view(win):
        view = ATTACHED[win]
        if view.labels("agent-ask") == ASK_RUN_OPTIONS:
            return
        view.start("ask-run", "Run the test")
        view.card_waiting()
        strip = sorted(view.labels("agent-strip"))
        if strip != ["Blocks", "Terminal"]:
            raise Fail(f"agent-strip has {strip}, want the segments Blocks and Terminal")
        prompt = view.prompt_box()
        fields = [c for c in view.controls() if c.get("kind") == "field"]
        if not prompt or not any(
            prompt["box"][0] <= c["box"][0]
            and c["box"][0] + c["box"][2] <= prompt["box"][0] + prompt["box"][2]
            and prompt["box"][1] <= c["box"][1]
            and c["box"][1] + c["box"][3] <= prompt["box"][1] + prompt["box"][3]
            for c in fields
        ):
            raise Fail(f"no field control inside the agent-prompt box ({prompt and prompt['box']})")
        win.away()

    spec = {"record": SCREEN, "open": open_agent_view, "close": None, "container": None, "harmless": "Blocks"}
    wrong = []
    for scale in (1, 1.5):
        GC.use_expected(scale, GC.THEME)
        view = AgentView(scale)
        ATTACHED[view.win] = view
        try:
            try:
                open_agent_view(view.win)
            except Fail as error:
                wrong.append(f"@{scale:g} {error}")
                continue
            GC.Screen(view.win, "agent-view", spec).run()
        finally:
            ATTACHED.pop(view.win, None)
            view.close()
    wrong += [str(line) for line in GC.FAILED[failed_before:]]
    check("B2", not wrong, "; ".join(wrong[:4]))


ATTACHED = {}


def b3():
    view = AgentView()
    try:
        view.start("ask-run", "Run the test")
        view.card_waiting()
        focused = view.tab_to("agent-ask")
        wrong = []
        if not focused or focused.get("label") != "Allow once":
            wrong.append(f"Tab reached {focused and focused.get('label')!r} in agent-ask first, want 'Allow once'")
        time.sleep(5)
        if view.responses():
            wrong.append(f"a card with the keyboard answered by itself: {view.responses()}")
        if not wrong:
            before = len(view.activations())
            view.click_label("agent-ask", "Allow once")
            got = wait_for(lambda: view.responses(), 2)
            if got != [{"outcome": "selected", "optionId": "allow_once"}]:
                wrong.append(f"after the click the responses are {view.responses()}, want one allow_once")
            fired = [a for a in view.activations()[before:] if a.get("label") == "Allow once"]
            if [a.get("via") for a in fired] != ["release"]:
                wrong.append(f"the click's activate lines are {fired}, want one via release")
            view.win.owner.call(4, "agent_prompt", tab_id=view.pane, text="Again")
            view.card_waiting()
            before = len(view.activations())
            focused = view.tab_to("agent-ask")
            if not focused or focused.get("label") != "Allow once":
                wrong.append(f"on the second card Tab reached {focused and focused.get('label')!r}")
            else:
                view.win.key("Return")
                wait_for(lambda: len(view.responses()) == 2, 2)
                if view.responses()[1:] != [{"outcome": "selected", "optionId": "allow_once"}]:
                    wrong.append(f"after Enter the responses are {view.responses()}, want a second allow_once")
                fired = [a for a in view.activations()[before:] if a.get("label") == "Allow once"]
                if [a.get("via") for a in fired] != ["key"]:
                    wrong.append(f"Enter's activate lines are {fired}, want one via key")
        check("B3", not wrong, "; ".join(wrong))
    finally:
        view.close()


def type_in_prompt(view, text, enter=True):
    view.win.type(text)
    time.sleep(0.2)
    if enter:
        view.win.key("Return")


def b4():
    view = AgentView()
    try:
        view.start("ask-run")
        prompt = wait_for(view.prompt_box, 3)
        if not prompt:
            raise Fail("no agent-prompt landmark within 3 s")
        view.click(prompt["box"])
        type_in_prompt(view, "Run the test")
        wrong = []
        if not wait_for(lambda: view.prompts() == ["Run the test"], 5):
            wrong.append(f"after typing and Enter the prompts are {view.prompts()}, want ['Run the test']")
        view.card_waiting()
        time.sleep(0.5)
        box = view.prompt_box() or {}
        if box.get("takes_keys") is not True:
            wrong.append(f"when the card came the prompt box lost the keyboard (takes_keys {box.get('takes_keys')})")
        type_in_prompt(view, "hello")
        wait_for(lambda: len(view.prompts()) >= 2, 3)
        time.sleep(1)
        if view.prompts() != ["Run the test", "hello"]:
            wrong.append(f"the prompts are {view.prompts()}, want ['Run the test', 'hello']")
        if view.responses():
            wrong.append(f"Enter in the prompt box answered the card: {view.responses()}")
        check("B4", not wrong, "; ".join(wrong))
    finally:
        view.close()


def b5():
    view = AgentView()
    try:
        view.start("ask-scope", "Run the tests")
        view.card_waiting()
        view.click_label("agent-ask", "Always allow cargo test")
        wrong = []
        if wait_for(lambda: view.responses(), 2) != [{"outcome": "selected", "optionId": "allow_always"}]:
            wrong.append(f"after Always allow the responses are {view.responses()}, want one allow_always")
        second = wait_for(
            lambda: (
                view.labels("agent-ask") == ASK_RUN_OPTIONS
                and any(r.get("kind") == "ask" and "rm -rf ~" in (r.get("text") or "") for r in view.rows())
            ),
            3,
        )
        if not second:
            wrong.append(
                f"no card for `cargo test; rm -rf ~` within 3 s (agent-ask {view.labels('agent-ask')}, "
                f"rows {[(r.get('kind'), r.get('text')) for r in view.rows()]})"
            )
        time.sleep(5)
        if len(view.responses()) != 1:
            wrong.append(f"the second request was answered without a click: {view.responses()}")
        check("B5", not wrong, "; ".join(wrong))
    finally:
        view.close()


def b6():
    view = AgentView()
    try:
        view.start("turn", "Show how many panes need you")
        view.card_waiting(["Accept", "Always accept edits", "Reject"])
        post_ai_on(view)
        wrong = []

        def gone():
            return not any(view.controls(g) for g in AGENT_GROUPS) and not any(view.marks(n) for n in AGENT_LANDMARKS)

        if not wait_for(gone, 2):
            wrong.append(
                f"2 s after Post-AI: controls {[(g, view.labels(g)) for g in AGENT_GROUPS if view.controls(g)]}, "
                f"landmarks {[n for n in AGENT_LANDMARKS if view.marks(n)]}"
            )
        for kind, label, group in (("segment", "Agent", "command-mode"), ("segment", "Agents", "tools")):
            if any(c.get("kind") == kind and c.get("label") == label for c in view.controls(group)):
                wrong.append(f"the {label} segment ({group}) is still listed")
        view.win.key("ctrl+shift+g")
        time.sleep(1)
        if (view.win.screen("agent-picker") or {}).get("controls"):
            wrong.append("Ctrl+Shift+G opened the agent picker")
            view.win.key("Escape")
        view.win.key("ctrl+shift+p")
        rows = wait_for(lambda: (view.win.screen("palette") or {}).get("controls"), 2) or []
        agent_rows = [c.get("label") for c in rows if "agent" in (c.get("label") or "").lower()]
        if not rows:
            wrong.append("Ctrl+Shift+P opened no palette to look in")
        elif agent_rows:
            wrong.append(f"the palette lists {agent_rows}")
        view.win.key("Escape")
        check("B6", not wrong, "; ".join(wrong))
    finally:
        view.close()


def b7():
    view = AgentView()
    try:
        view.start("turn", "Show how many panes need you")
        view.card_waiting(["Accept", "Always accept edits", "Reject"])
        view.click_label("agent-strip", "Terminal")
        terminal = wait_for(lambda: view.marks("agent-terminal").get(0), 2)
        wrong = []
        if not terminal:
            wrong.append("no agent-terminal landmark within 2 s of choosing Terminal")
        else:
            text = terminal.get("text") or ""
            for want in ("Searched status-count", WAITING_LINE):
                if want not in text:
                    wrong.append(f"the Terminal side's text lacks {want!r} ({text[:160]!r})")
        check("B7", not wrong, "; ".join(wrong))
    finally:
        view.close()


def draws(trace):
    """(time since the window started in s, draw time in s) of every frame drawn, from the frame trace."""
    out = []
    if not trace.exists():
        return out
    for line in trace.read_text().splitlines():
        parts = line.split(",")
        if parts[0] == "draw" and len(parts) == 3:
            try:
                out.append((int(parts[1]) / 1e6, int(parts[2]) / 1e6))
            except ValueError:
                continue
    return out


def b8():
    view = AgentView()
    try:
        trace = view.win.work / "frames.csv"
        view.start("flood")
        before = len(draws(trace))
        view.win.owner.call(4, "agent_prompt", tab_id=view.pane, text="Flood")
        shown_at = None
        deadline = time.monotonic() + 40
        while time.monotonic() < deadline:
            if any(r.get("tail") == "flood-end" for r in view.rows()):
                shown_at = time.time()
                break
            time.sleep(0.05)
        wrong = []
        last = view.last_sent()
        if shown_at is None:
            wrong.append("no row ending in 'flood-end' showed within 40 s")
        elif last is None or shown_at - last > 2.0:
            wrong.append(
                f"'flood-end' showed {shown_at - last if last else float('nan'):.2f} s after the fake's last line, want at most 2 s"
            )
        frames = draws(trace)[before:]
        if frames:
            start = frames[0][0]
            late = [cost for at, cost in frames if at >= start + 1.0]
            slow = max(late, default=0.0)
            if slow > 0.050:
                wrong.append(f"a frame after the first second took {slow * 1000:.1f} ms, want at most 50 ms")
        else:
            wrong.append("the frame trace holds no frames drawn during the flood")
        check("B8", not wrong, "; ".join(wrong))
    finally:
        view.close()


def b9():
    view = AgentView()
    try:
        view.start("crash", "Build it")
        stopped = wait_for(
            lambda: any(
                r.get("kind") == "stopped" and r.get("text") == f"{TOOL} stopped (exit 1)" for r in view.rows()
            ),
            3,
        )
        wrong = []
        if not stopped:
            wrong.append(
                f"no row 'claude stopped (exit 1)' within 3 s (rows {[(r.get('kind'), r.get('text')) for r in view.rows()]})"
            )
        if view.controls("agent-ask") or view.marks("agent-card"):
            wrong.append(
                f"the card is still there: agent-ask {view.labels('agent-ask')}, cards {list(view.marks('agent-card'))}"
            )
        check("B9", not wrong, "; ".join(wrong))
    finally:
        view.close()


def b10():
    view = AgentView()
    try:
        view.start("echo-prompt")
        prompt = wait_for(view.prompt_box, 3)
        if not prompt:
            raise Fail("no agent-prompt landmark within 3 s")
        view.click(prompt["box"])
        type_in_prompt(view, "line one", enter=False)
        view.win.key("shift+Return")
        time.sleep(1)
        wrong = []
        text = (view.prompt_box() or {}).get("text")
        if text != "line one\n":
            wrong.append(f"after Shift+Enter the prompt box holds {text!r}, want 'line one\\n'")
        if view.prompts():
            wrong.append(f"Shift+Enter sent {view.prompts()}")
        type_in_prompt(view, "line two")
        wait_for(lambda: view.prompts(), 3)
        if view.prompts() != ["line one\nline two"]:
            wrong.append(f"the prompts are {view.prompts()}, want ['line one\\nline two']")
        check("B10", not wrong, "; ".join(wrong))
    finally:
        view.close()


CHECKS = {"B1": b1, "B2": b2, "B3": b3, "B4": b4, "B5": b5, "B6": b6, "B7": b7, "B8": b8, "B9": b9, "B10": b10}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except (Fail, OSError, ValueError, KeyError, TypeError, IndexError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
