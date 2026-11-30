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
                              tool, edit, ask, stopped, queued: a prompt typed during a turn, sent when it ends), "text" (the row's first line, at most 200 characters) and
                              "tail" (its last line, at most 200 characters); rows out of view are written absent
  landmark agent-card         one per card drawn (an edit's diff card, a permission card), index in reading order,
                              "kind" "edit" or "ask"; landmark agent-card-header the same card's header band
  landmark agent-prompt       index 0, the prompt box, with "text" (its text, lines joined with "\\n") and
                              "takes_keys" (true while it has the keyboard)
  landmark agent-terminal     index 0 while the Terminal side shows: its text area, "text" the whole transcript as
                              the Terminal side shows it (Y45 A); written absent on the Blocks side. Also "row_tops"
                              (the top of each line of "text" drawn in view, device px below the box's top, in line
                              order from the first line shown: "first", its index in "text"'s lines) and "left" (the
                              x of the text's first column, device px in the window), so a gate can drag over lines
  landmark agent-tool-output  one per opened tool row, index the row's place among the tool rows: the output's area
                              (its padding included), with "lines" (every line the row draws, in order, as drawn:
                              masked, control bytes as their pictures, tabs as spaces), "more" (the cut row's text,
                              "Show N more lines", or "" when the whole output shows) and "row_tops" (the top of each
                              drawn line in view, device px below the box's top); written absent while the row is shut
  controls (main-window)      group agent-strip: segments "Blocks" and "Terminal" (axis horizontal, "checked" on the
                              side shown); group agent-turn: one control per tool row, of kind "agent-row" (it opens and
                              closes the row; 30 high as the mockup draws it, a kind of its own since the
                              rulebook's list-row is 24);
                              group agent-ask: one button per option of the waiting permission, label the agent's
                              option name, in the agent's order; the prompt box: a control of kind "field" inside the
                              agent-prompt box; group agent-terminal, while the Terminal side shows: a button "Copy all"
                              (it puts the whole transcript on the clipboard); a drag over the Terminal side's text
                              selects it, and Ctrl+Shift+C copies the selection
Absent means a landmark line with box [0,0,0,0], as RECORD.md says.

Expected results, fixed before the run (d is the scale: device px = logical px x d; seconds are the longest wait):
  B1 sizes          at scale 1 and 1.5, "turn" prompted through the API, once its permission's buttons show (5 s):
                    agent-strip 40d high; every tool row (agent-row kind tool) as high as the
                    "agent-row" control kind's token says, 30d, with its corner radius, 8d (scripts/window-chrome/
                    rulebook-tokens.json, from the mockup's .tool), and every control of group agent-turn of kind
                    "agent-row"; every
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
                    "Run the test" (5 s). Once the card shows, the prompt box still has the keyboard (takes_keys true;
                    Y48 A); `hello` typed and Enter queue it: within 2 s an agent-row of kind "queued" with text
                    "hello" shows and the prompt box's text is "", and 2 s later the log still holds exactly one prompt
                    and 0 permission responses. A click on "Allow once" ends the turn; within 5 s the log's prompts are
                    exactly ["Run the test", "hello"], no queued row is left and an agent-row of kind "you" holds
                    "hello". This follows ACP (one prompt turn at a time) and the approved mockup ("sent when the
                    current step ends"); an earlier version of B4 expected the second prompt sent at once.
  B5 always-scope   "ask-scope": a click on "Always allow cargo test" gives 1 response, optionId allow_always (2 s).
                    The agent's second request, `cargo test; rm -rf ~`, then shows a card again (its buttons in
                    agent-ask, and an agent-row of kind ask whose text holds "rm -rf ~", 3 s), and 5 s later the log
                    still holds exactly 1 response. Boltty keeps no allow list; only the agent decides what its
                    allow_always covers.
  B6 post-ai        "turn", its card showing; Post-AI mode switched on in Settings (Ctrl+, a click on "AI features",
                    on by default, so the click turns AI off; Marc renamed the switch on 2026-11-29; Escape): within 2 s no control in agent-strip, agent-turn or agent-ask, no agent-* landmark shown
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
  B11 tabs-steady   the window's two tabs (the harness opens a second), the first made active with a click and the
                    layout settled (1.2 s unchanged): "ask-run" is started and prompted through the API on the second
                    tab's pane (not shown), so its agent waits on a card and that tab takes the needs-you dot. Once
                    the transcript holds the waiting permission (5 s) and two status ticks have passed (2.5 s), every
                    title-bar tab's box is exactly what it was before the agent started, and the second tab's pixels
                    changed (the dot was drawn). A tab that grows or moves when a dot comes or goes slides the tabs
                    under a press at the next status tick (the B2 misfire of 2026-11-26).
  B12 terminal-copy "turn", its card showing; a click on the Terminal segment, then on the text area. With L the
                    agent-terminal "text" split at "\n" and a the index of the line that is exactly "I'll find where the
                    status line counts the tabs.": a drag from 1 device px right of "left" on line a (3 px below its
                    row_top) to 4 px inside the box's right edge on line a+1, then Ctrl+Shift+C, puts exactly L[a]
                    + "\n" + L[a+1] on the clipboard. Then a click on "Copy all" (group agent-terminal) puts exactly
                    the agent-terminal "text" on it, its trailing newline included. The clipboard is read the way a
                    person pastes: Ctrl+Tab to the harness's second tab, `cat > ~/clip-N.txt` there, Ctrl+Shift+V, two
                    Ctrl+D; the file holds the clipboard (Y45 A: the transcript is copyable as plain text).
  B13 tool-output   "tool-output" prompted through the API ("Report"): a click on the agent-turn control whose label
                    ends "make report" opens the row; within 2 s agent-tool-output 0 shows with "lines" exactly the
                    first 200 lines of the output as drawn (masked, the plan's display rule: ESC, BEL and the other
                    bytes below 0x20 as their U+2400 pictures, a tab as spaces to the next multiple of 8 columns,
                    counted in characters from the line's start), that is "out 001", "token " and 40 "*" (the masker's
                    stars for the token), "␛[31mred␛[0m bell␇ a" with 4 spaces and "b", then "out 004" to
                    "out 200"; "more" exactly "Show 50 more lines" (cut like a long diff: the first 200 lines and a row
                    for the rest); its first row 6 px below the box's top and the next rows 18 px apart (the mockup's
                    .out: padding 6px 0, 12 px text, line height 1.55; the window's 18 px agent line), +-1 device px;
                    on a screenshot, the area's ground (its commonest colour) the pane's background, graphite-dark
                    #141414 within 3 a channel, and its brightest ink in the first line within 24 a channel of the
                    terminal's foreground #f7f7f7 (the mockup's --term, the terminal text colour); and no line holds
                    "ghp_" or a character below 0x20.

Prints one "PASS Bn name" or "FAIL Bn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go in BOLTTY_CONTROL_FAULT (a boltty-gpui built with the control-faults feature), one per check:
  agent-strip-39 B1, agent-card-out-of-tab-order B2, approval-on-focus B3, card-steals-focus B4,
  queued-prompt-sent-at-once B4, always-allow-prefix-match B5, postai-shows-agent-strip B6, terminal-side-empty B7,
  agent-redraw-all-rows B8, crash-keeps-card B9, shift-enter-sends B10, tab-dot-shifts B11 (a tab takes the dot's
  room only while its dot shows), terminal-copy-wrong B12 (the selection's copy and Copy all leave out their last
  line), tool-output-raw B13 (an opened tool row draws its output as sent: unmasked, control bytes kept, uncut).
The design gate (scripts/window-chrome/gate-design-tokens.py) runs unchanged beside this one: its check 1 reads every
file in crates/boltty-gpui/src, the agent view's included, for sizes and colours not taken from the tokens.
"""

import base64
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
# The agent view's tool row as a control kind of its own (the mockup's .tool, 30 high, radius 8): the controls gate and
# B1 read the same token.
AGENT_ROW = json.loads((CHROME / "rulebook-tokens.json").read_text())["controls"]["agent-row"]
TOOL_ROW_H, TOOL_ROW_R = AGENT_ROW["height"]["px"], AGENT_ROW["radius"]["px"]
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
    "B11": "tabs-steady",
    "B12": "terminal-copy",
    "B13": "tool-output",
}
FAULTS = {
    "agent-strip-39": "B1",
    "agent-card-out-of-tab-order": "B2",
    "approval-on-focus": "B3",
    "card-steals-focus": "B4",
    "queued-prompt-sent-at-once": "B4",
    "always-allow-prefix-match": "B5",
    "postai-shows-agent-strip": "B6",
    "terminal-side-empty": "B7",
    "agent-redraw-all-rows": "B8",
    "crash-keeps-card": "B9",
    "shift-enter-sends": "B10",
    "tab-dot-shifts": "B11",
    "terminal-copy-wrong": "B12",
    "tool-output-raw": "B13",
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
                if c.get("kind") == "switch" and c.get("label") == "AI features"
            ),
            None,
        ),
        2,
    )
    if not switch:
        raise Fail("Ctrl+, showed no switch 'AI features' within 2 s")
    view.click(switch["box"])
    win.away()
    time.sleep(0.5)
    win.key("Escape")


# ---------------------------------------------------------------- pixels


def corner_radius(image, box, expected):
    """The top-left corner radius of `box`, fitted to its pixels: coverage of the shape against the ground just left
    of it, the shape's outermost grey (its border, else its fill) and its fill both counting whole. A shape with no
    fill of its own (its inside is the ground, as a tool row at rest: a 1 px edge only) is fitted by its edge alone:
    counting its fill would count the ground outside the rounded corner too, and every corner would read square."""
    x, y, w, h = (int(v) for v in box)
    grey = image.mean(axis=2)
    base = grey[y + h // 2, max(0, x - 3)]
    edge = grey[y + h // 2, x]
    fill = grey[y + h // 2, x + 3]
    if abs(edge - base) < 6 and abs(fill - base) < 6:
        return None
    outer = edge if abs(edge - base) >= 6 else fill
    cov = np.clip((grey - base) / (outer - base), 0, 1)
    if abs(fill - base) >= 6:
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
                if row["box"][3] != TOOL_ROW_H * d:
                    wrong.append(f"@{d:g} tool row {row['box']}, want {TOOL_ROW_H * d:g} high")
                radius = corner_radius(image, row["box"], TOOL_ROW_R * d)
                if not near(radius, TOOL_ROW_R * d):
                    wrong.append(f"@{d:g} tool row radius {radius}, want {TOOL_ROW_R * d:g}")
            kinds = sorted({c.get("kind") for c in view.controls("agent-turn")})
            if kinds != ["agent-row"]:
                wrong.append(f"@{d:g} the agent-turn controls are of kinds {kinds}, want ['agent-row']")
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
        queued = wait_for(lambda: any(r.get("kind") == "queued" and r.get("text") == "hello" for r in view.rows()), 2)
        if not queued:
            wrong.append(
                f"no queued row 'hello' within 2 s (rows {[(r.get('kind'), r.get('text')) for r in view.rows()]})"
            )
        if (view.prompt_box() or {}).get("text") != "":
            wrong.append(f"after queuing, the prompt box holds {(view.prompt_box() or {}).get('text')!r}, want ''")
        time.sleep(2)
        if view.prompts() != ["Run the test"]:
            wrong.append(f"during the turn the prompts are {view.prompts()}, want only ['Run the test']")
        if view.responses():
            wrong.append(f"Enter in the prompt box answered the card: {view.responses()}")
        if not wrong:
            view.click_label("agent-ask", "Allow once")
            sent = wait_for(lambda: view.prompts() == ["Run the test", "hello"], 5)
            if not sent:
                wrong.append(
                    f"5 s after the turn's answer the prompts are {view.prompts()}, want ['Run the test', 'hello']"
                )
            rows = view.rows()
            if any(r.get("kind") == "queued" for r in rows):
                wrong.append("a queued row is left after the prompt was sent")
            if not any(r.get("kind") == "you" and r.get("text") == "hello" for r in rows):
                wrong.append(
                    f"no 'you' row 'hello' after it was sent ({[(r.get('kind'), r.get('text')) for r in rows]})"
                )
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


def title_tabs(view):
    """{id: box} of the title-bar tabs, and their controls left to right."""
    tabs = sorted((c for c in view.controls() if c.get("kind") == "tab"), key=lambda c: c["box"][0])
    return {c["id"]: c["box"] for c in tabs}, tabs


def settled(view, quiet=1.2, timeout=10.0):
    """True once the title-bar tabs' boxes have stayed the same for `quiet` s."""
    last, since = title_tabs(view)[0], time.monotonic()
    deadline = since + timeout
    while time.monotonic() < deadline:
        time.sleep(0.1)
        now = title_tabs(view)[0]
        if now != last:
            last, since = now, time.monotonic()
        elif time.monotonic() - since >= quiet:
            return True
    return False


def b11():
    view = AgentView()
    try:
        win = view.win
        _, tabs = title_tabs(view)
        if len(tabs) < 2:
            raise Fail(f"the window has {len(tabs)} title-bar tab(s), want 2")
        first, second = tabs[0], tabs[1]
        if not first.get("checked"):
            view.click(first["box"])
            win.away()
            if not wait_for(lambda: title_tabs(view)[1][0].get("checked"), 3):
                raise Fail("a click on the first tab did not make it active")
        if not settled(view):
            raise Fail("the title-bar tabs never stayed put for 1.2 s before the agent started")
        before, tabs = title_tabs(view)
        second = tabs[1]
        x, y, w, h = second["box"]
        look_before = win.shot("b11-before")[y : y + h, x : x + w].copy()
        workspace = win.owner.call(3, "workspace_get")
        pane = workspace["groups"][1]["focus"]
        win.owner.call(3, "agent_tool_set", tab_id=pane, name=TOOL)
        argv = [PYTHON, str(FAKE), "--scenario", "ask-run", "--log", str(view.log)]
        win.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(win.work / "home/HIH"))
        win.owner.call(4, "agent_prompt", tab_id=pane, text="Run the test")

        def waiting():
            entries = win.owner.call(4, "agent_transcript", tab_id=pane)["entries"]
            return any(e.get("kind") == "permission" and e.get("state", {}).get("state") == "waiting" for e in entries)

        if not wait_for(waiting, 5):
            raise Fail("the second tab's agent holds no waiting permission within 5 s")
        time.sleep(2.5)
        after, _ = title_tabs(view)
        look_after = win.shot("b11-after")[y : y + h, x : x + w]
        wrong = []
        if after != before:
            wrong.append(f"the title-bar tabs moved when the dot came: {before} then {after}")
        if look_after.shape != look_before.shape or not np.any(np.abs(look_after - look_before) > 12):
            wrong.append("the second tab's pixels did not change: no needs-you dot was drawn to check against")
        check("B11", not wrong, "; ".join(wrong))
    finally:
        view.close()


def read_clipboard(view, name):
    """What the window's clipboard holds, pasted into `cat` in the harness's second tab: Ctrl+Tab to it, the reader
    typed through the owner API, Ctrl+Shift+V. None when nothing was written.

    The reader turns ICANON and echo off, because the Editor input takes a paste meant for a cooked read with echo
    on, and steps aside for a raw reader whose program is not on `line_input_programs`. With MIN 0 and TIME 30, a
    read that waits 3 s for a byte returns nothing, so `cat` ends 3 s after the paste. The tty is restored and a
    second file marks that the reader finished."""
    path = view.win.work / "home" / name
    path.unlink(missing_ok=True)
    tabs = [t["tab_id"] for t in view.win.owner.call(1, "list_tabs")["tabs"]]
    other = next((tab for tab in tabs if tab != view.pane), None)
    if other is None:
        raise Fail("the harness's second tab is missing")
    view.win.key("ctrl+Tab")
    time.sleep(0.8)

    def send(data):
        view.win.owner.call(3, "input", tab_id=other, data=base64.b64encode(data).decode())

    done = path.with_name(name + ".done")
    done.unlink(missing_ok=True)
    send(f"stty -icanon -echo min 0 time 30; cat > ~/{name}; stty sane; touch ~/{name}.done\r".encode())
    time.sleep(0.8)
    view.win.key("ctrl+shift+v")
    wait_for(done.exists, 10)
    view.win.key("ctrl+Tab")
    time.sleep(0.8)
    return path.read_text(encoding="utf-8", errors="replace") if path.exists() else None


def b12():
    view = AgentView()
    wrong = []
    try:
        view.start("turn", "Show how many panes need you")
        view.card_waiting(["Accept", "Always accept edits", "Reject"])
        view.click_label("agent-strip", "Terminal")
        terminal = wait_for(lambda: view.marks("agent-terminal").get(0), 2)
        if not terminal:
            check("B12", False, "no agent-terminal landmark within 2 s of choosing Terminal")
            return
        view.click(terminal["box"])
        terminal = view.marks("agent-terminal").get(0) or terminal
        text = terminal.get("text") or ""
        lines = text.split("\n")
        say = "I'll find where the status line counts the tabs."
        tops, left, first = terminal.get("row_tops"), terminal.get("left"), terminal.get("first", 0)
        if say not in lines or not isinstance(tops, list) or not isinstance(left, (int, float)):
            check("B12", False, f"agent-terminal lacks the line {say!r}, row_tops or left ({sorted(terminal)})")
            return
        a = lines.index(say)
        x, y, w, _ = terminal["box"]
        if not (first <= a and a + 1 - first < len(tops)):
            check("B12", False, f"lines {a} and {a + 1} are not both in view (row_tops from line {first})")
            return
        view.win.move(left + 1, y + tops[a - first] + 3)
        time.sleep(0.2)
        view.win.x("mousedown", "1")
        time.sleep(0.1)
        view.win.move(x + w - 4, y + tops[a + 1 - first] + 3)
        time.sleep(0.2)
        view.win.x("mouseup", "1")
        time.sleep(0.3)
        view.win.key("ctrl+shift+c")
        time.sleep(0.4)
        want = lines[a] + "\n" + lines[a + 1]
        got = read_clipboard(view, "clip-1.txt")
        if got != want:
            wrong.append(f"the selection copied {got!r}, want {want!r}")
        view.click_label("agent-terminal", "Copy all")
        time.sleep(0.4)
        got = read_clipboard(view, "clip-2.txt")
        if got != text:
            wrong.append(f"Copy all copied {len(got or '')} characters ({(got or '')[-60:]!r}), want the {len(text)} of "
                         f"the Terminal side's text ({text[-60:]!r})")
        check("B12", not wrong, "; ".join(wrong))
    except Fail as error:
        check("B12", False, str(error))
    finally:
        view.close()


def displayed(raw):
    """A line as the plan's display rule draws it (written here apart from the window's code): ESC, BEL and every
    other character below 0x20 as its U+2400 picture, DEL as U+2421, a tab as spaces to the next multiple of 8."""
    out, column = [], 0
    for char in raw:
        if char == "\t":
            stop = (column // 8 + 1) * 8
            out.append(" " * (stop - column))
            column = stop
            continue
        if ord(char) < 0x20:
            char = chr(0x2400 + ord(char))
        elif char == "\x7f":
            char = "\u2421"
        out.append(char)
        column += 1
    return "".join(out)


def tool_output_expected():
    raw = [f"out {i:03}" for i in range(1, 251)]
    raw[1] = "token " + "*" * 40  # the masker's stars for "ghp_" and 36 "A"
    raw[2] = "\x1b[31mred\x1b[0m bell\x07 a\tb"
    return [displayed(line) for line in raw[:200]], "Show 50 more lines"


def b13():
    view = AgentView()
    wrong = []
    try:
        view.start("tool-output", "Report")
        row = wait_for(
            lambda: next(
                (c for c in view.controls("agent-turn") if (c.get("label") or "").endswith("make report")), None
            ),
            5,
        )
        if not row:
            check("B13", False, f"no agent-turn control ending 'make report' within 5 s ({view.labels('agent-turn')})")
            return
        view.click(row["box"])
        view.win.away()
        output = wait_for(lambda: view.marks("agent-tool-output").get(0), 2)
        if not output:
            check("B13", False, "no agent-tool-output landmark within 2 s of opening the row")
            return
        want_lines, want_more = tool_output_expected()
        lines = output.get("lines")
        if lines != want_lines:
            diff = next(
                (i for i, (a, b) in enumerate(zip(lines or [], want_lines)) if a != b),
                min(len(lines or []), len(want_lines)),
            )
            got_line = (lines or [None] * (diff + 1))[diff] if lines and diff < len(lines) else None
            want_line = want_lines[diff] if diff < len(want_lines) else None
            wrong.append(f"{len(lines or [])} lines; line {diff + 1} is {got_line!r}, want {want_line!r}")
        if output.get("more") != want_more:
            wrong.append(f"more {output.get('more')!r}, want {want_more!r}")
        bad = [line for line in (lines or []) if "ghp_" in line or any(ord(c) < 0x20 for c in line)]
        if bad:
            wrong.append(f"lines holding the token or a control byte: {bad[:2]!r}")
        tops = output.get("row_tops") or []
        if not tops or abs(tops[0] - 6) > 1:
            wrong.append(f"first row {tops[:1]} px below the box's top, want 6 +-1")
        gaps = [b - a for a, b in itertools.pairwise(tops[:6])]
        if not gaps or any(abs(gap - 18) > 1 for gap in gaps):
            wrong.append(f"rows {gaps} px apart, want 18 +-1")
        image = view.win.shot("b13-output")
        x, y, w, h = output["box"]
        area = image[y : y + h, x : x + w].reshape(-1, 3)
        colours, counts = np.unique(area, axis=0, return_counts=True)
        ground = colours[counts.argmax()]
        if np.abs(ground - np.array([0x14, 0x14, 0x14])).max() > 3:
            wrong.append(f"the output's ground is {tuple(int(v) for v in ground)}, want (20, 20, 20) within 3")
        if tops:
            band = image[y + tops[0] : y + tops[0] + 18, x : x + w].reshape(-1, 3)
            ink = band[band.sum(axis=1).argmax()]
            if np.abs(ink - np.array([0xF7, 0xF7, 0xF7])).max() > 24:
                wrong.append(f"the first line's brightest ink is {tuple(int(v) for v in ink)}, want (247, 247, 247) "
                             "within 24")
        check("B13", not wrong, "; ".join(wrong))
    except Fail as error:
        check("B13", False, str(error))
    finally:
        view.close()


CHECKS = {
    "B1": b1,
    "B2": b2,
    "B3": b3,
    "B4": b4,
    "B5": b5,
    "B6": b6,
    "B7": b7,
    "B8": b8,
    "B9": b9,
    "B10": b10,
    "B11": b11,
    "B12": b12,
    "B13": b13,
}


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
