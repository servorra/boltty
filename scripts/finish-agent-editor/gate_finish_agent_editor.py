#!/usr/bin/python3
"""Gate for the finish of the agent view and the editor: findings 2 to 7, 13 and 14 of the 2.3.0 review shots.

One real window at scale 2 (1600 x 1000 logical, the tools panel on, Graphite dark), with a HOME made for the run:
~/atlas-api, a git repository whose working tree has a changed file (src/limits.rs), a changed test file
(tests/routes.rs), a deleted file (README.md) and an untracked one (notes.txt). A stand-in coding agent (the agent
view's fake ACP agent) runs in the first tab's pane in Blocks on the scenario TOOLS below: four tool rows (search,
read, edit, execute), then two edits that wait for an answer, so the pane needs you and offers "Review 2 changes".

Usage: gate_finish_agent_editor.py --app PATH [--fault NAME] [--only CHECK] [--keep]

The record contract is scripts/finish-agent-editor/CONTRACT.md. Expected results, fixed before the run:

  FA1 tool rows         The four agent-row controls, in order, have tool_kind search, read, edit, execute; each has a
                        non-empty icon box; the four icon_name values are all different. verb and target are
                        ("Searched", "Limiter"), ("Read", "src/routes.rs"), ("Edited", "src/limits.rs"), ("Ran",
                        "cargo test -j 8"); target_family is "JetBrains Mono" (the terminal font). In the pixels:
                        the verb's box holds at least 6 pixels within 18 per channel of muted_foreground #a3a3a3 and
                        none within 18 of foreground #f7f7f7; the target's box holds at least 6 within 18 of
                        #f7f7f7. No side border: on each row's middle line, the pixels at its left and right edge
                        are within 6 per channel of the pane's background 6 px outside the row. Fault
                        tool-rows-boxed.
  FA2 one message field The field "Message Coding agent": on its middle line, from 24 px left of its box to 6 px into
                        it, and on a column 40 px in from its right end, from 24 px above it to 6 px into it, at
                        most one border line is drawn (a pixel at least 10 brighter or darker than both neighbours),
                        and where there is one it is the field's own edge (its box's first or second pixel). Fault
                        message-field-double-ring.
  FA3 compose hides the With the compose box open (Ctrl+Shift+Enter; landmark compose-box drawn), the main window lists
      message field     no control of kind field whose label starts "Message "; after Escape (compose-box gone) the
                        field "Message Coding agent" is listed again. Fault message-field-with-compose.
  FA4 title bar         The Compose button's height equals the agent-switcher landmark's (the Blocks | Terminal
                        plate) and their vertical centres are within 1 px; the plate holds both segments. While the
                        pane needs you, landmark agent-needs-you (index 0) has text "Needs you", a box no taller than
                        the switcher plate and at least 32 px (16 logical) high, centred on it within 1 px, and a
                        plate: the pixel 3 px in from its left edge on its middle line differs by at least 6 in some
                        channel from the title bar 4 px left of the chip. No control is labelled "Needs you".
                        Fault compose-taller-than-switcher.
  FA5 change colours    With the Changes tool shown, each change-file landmark's status_box, added_box and removed_box
                        (where drawn, not [0,0,0,0]) hold at least 6 pixels within 20 per channel of the colour for
                        it and none within 20 of the other two: added #4ec27a and removed #f0716a, modified #5e9cf0
                        (Graphite dark's ANSI 2, 1 and 4, the editor gutter's added, removed and changed colours).
                        The status letter takes the modified colour for M, added for A and U, removed for D. Rows:
                        src/limits.rs M (+1 and -1 drawn), tests/routes.rs M (+3, no removed), README.md D (removed
                        drawn), notes.txt U. Fault change-colours-plain.
  FA6 review text       In the editor's review bar (landmark editor-review-bar, index 0): text is "Coding agent
                        proposed 2 edits in 2 files". At every width: shown is text, or a prefix of it that ends at a
                        word's end followed by "…" (U+2026), never a cut word; position_shown is position or its
                        numbers form ("1 stale · 1 waiting" gives "1 · 1", "Edit 1 of 2" gives "1/2");
                        position_tooltip is position while the numbers form is drawn, else ""; a cut text comes
                        only with the numbers form (the position words give way first); text_box ends at or before
                        position_box starts, position_box at or before "Reject all" starts, and the accept button
                        ("Accept all others" while a stale edit is listed, as 2.3.0 labels it, else "Accept all")
                        inside the bar's box (1 px); each button's label_box lies inside its box and is as wide (1 px) as
                        in the 2600 window. Position "1 stale · 1 waiting" (the src/limits.rs edit is stale from the
                        start): at 2600 wide shown is text and position_shown is position; at 1600 and 1370 the rules
                        above (at 1370 the whole text and the whole position words do not both fit, so the order in
                        which they give way shows);
                        at 1100 (the editor pane 313 px) position_shown is "1 · 1", shown ends with "…", and the
                        pointer resting on position_box draws a tooltip surface within 3 s. Then the first hunk
                        band's Reject (group editor-hunk-0): position becomes "1 rejected · 1 stale"; at 2600
                        everything whole again, at 1100 position_shown "1 · 1", shown cut, the tooltip on hover.
                        Faults review-text-mid-word,
                        review-position-never-shrinks, review-text-cut-first, review-position-no-tooltip,
                        review-buttons-lose-labels.
  FA7 editor tabs       The two tab controls of group editor-tabs share top, height and radius, and the space from
                        each box's left to its label's left is equal within 1 px. The active tab (checked) is marked
                        by its plate alone: on its middle line, the pixel at its left edge is within 6 per channel of
                        the plate 6 px in, and that plate differs by at least 6 from the strip 4 px inside the
                        strip's right end; the inactive tab's inside (6 px in) is within 6 of that strip colour.
                        Fault editor-tab-pill-border.
  FA8 block duration    In a second tab, after `true` ran (one block), with the pointer over the title bar: no
                        meta-text landmark text of the focused pane holds a bare duration (a number and ms or s not
                        after "took "). With the pointer on the block (the pane-text landmark's first row): some
                        meta-text text holds a duration ("took N ms" or "N ms"). Fault duration-bare.

FA6 runs last but one: its Reject answers the agent's first edit, which no later check reads.

Prints one "PASS FAn name" or "FAIL FAn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). With --fault,
the check the fault is planted for must fail; the gate says so and exits 1 either way.
"""

import json
import os
import re
import shutil
import sys
import tempfile
import time
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
sys.path.insert(0, str(SCRIPTS))
for part in ("window-chrome", "side-tabs", "agent-view"):
    sys.path.insert(0, str(SCRIPTS / part))

import boltty_gate_app
import chrome_harness
import side_window
from chrome_harness import Fail, RealWindow, until

# Private displays from :300 up, away from every desktop display.
boltty_gate_app.DISPLAY_FIRST, boltty_gate_app.DISPLAY_LAST = 300, 399

SCALE = 2
WIDTH, HEIGHT = 1600, 1000
NARROW, WIDE = 1100, 2600
# Between WIDTH and NARROW: too narrow for the whole text beside the whole position words, wide enough that the
# position words must give way before the text is cut.
MIDDLE = 1370
PYTHON = "/usr/bin/python3"
FAKE = SCRIPTS / "agent-view" / "fake_acp_agent.py"
AGENT = "Coding agent"
SCREEN = "main-window"

# Graphite dark (assets/themes/graphite-dark.json).
FOREGROUND, MUTED = (0xF7, 0xF7, 0xF7), (0xA3, 0xA3, 0xA3)
ADDED, REMOVED, MODIFIED = (0x4E, 0xC2, 0x7A), (0xF0, 0x71, 0x6A), (0x5E, 0x9C, 0xF0)
STATUS_COLOUR = {"M": MODIFIED, "A": ADDED, "U": ADDED, "D": REMOVED}
TERMINAL_FONT = "JetBrains Mono"

ROUTES = (
    "use crate::limits::Limiter;\n\npub fn router() -> Router {\n    Router::new()\n"
    '        .route("/search", search)\n        .route("/health", health)\n}\n\n'
    'fn search(request: Request) -> Response {\n    let query = request.query("q");\n'
    "    Response::json(index().find(query))\n}\n"
)
LIMITS = (
    "/// A fixed window of requests per client.\npub struct Limiter {\n    per_minute: u32,\n}\n\n"
    "impl Limiter {\n    pub fn new() -> Self {\n        Limiter { per_minute: 600 }\n    }\n}\n"
)
FILES = {
    "Cargo.toml": '[package]\nname = "atlas-api"\nversion = "0.4.0"\nedition = "2024"\n',
    "README.md": "# atlas-api\n\nSearch API.\n",
    "src/routes.rs": ROUTES,
    "src/limits.rs": LIMITS,
    "tests/routes.rs": "#[test]\nfn search_returns_matches() {}\n",
}
# The working tree's changes after the first commit, and what the Changes tool lists for each.
EXPECTED_ROWS = {
    "src/limits.rs": ("M", True, True),
    "tests/routes.rs": ("M", True, False),
    "README.md": ("D", False, True),
    "notes.txt": ("U", None, False),
}


def tool(ident, kind, title, output):
    return [
        {"tool": {"id": ident, "kind": kind, "title": title, "status": "in_progress"}},
        {"tool_update": {"id": ident, "status": "completed", "output": output}},
    ]


def answers():
    return [{"optionId": kind, "name": name, "kind": kind} for kind, name in (("allow_once", "Accept"),
                                                                           ("reject_once", "Reject"))]


TOOLS = [
    {"say": "I'll put the rate limit on the search route."},
    *tool("t1", "search", "Limiter", "src/limits.rs\nsrc/routes.rs\n"),
    *tool("t2", "read", "src/routes.rs", "lines 1 to 12"),
    *tool("t3", "edit", "src/limits.rs", "600 to 120 requests a minute"),
    *tool("t4", "execute", "cargo test -j 8", "test result: ok. 6 passed; 0 failed\n"),
    {"say": "Two changes: the check in search, and a lower limit."},
    {"diff": {"id": "e1", "title": "src/routes.rs", "path": "{cwd}/src/routes.rs", "status": "pending",
              "old": ROUTES.splitlines(),
              "new": ROUTES.replace('    let query', "    if !limiter().allow(request.client()) {\n"
                                    "        return Response::too_many_requests();\n    }\n    let query")
              .splitlines()}},
    {"diff": {"id": "e2", "title": "src/limits.rs", "path": "{cwd}/src/limits.rs", "status": "pending",
              "old": LIMITS.splitlines(), "new": LIMITS.replace("600", "120").splitlines()}},
    {"ask": {"tool": "e1", "title": "Edit src/routes.rs", "kind": "edit", "wait": "background", "options": answers()}},
    {"ask": {"tool": "e2", "title": "Edit src/limits.rs", "kind": "edit", "wait": "background", "options": answers()}},
    {"await_asks": True},
]
ROWS = [("search", "Searched", "Limiter"), ("read", "Read", "src/routes.rs"), ("edit", "Edited", "src/limits.rs"),
        ("execute", "Ran", "cargo test -j 8")]
REVIEW_TEXT = "Coding agent proposed 2 edits in 2 files"
# The review bar's position words: the edit to src/limits.rs is stale from the start (the working tree already holds
# its new lines) and the one to src/routes.rs waits; the first hunk band's Reject then rejects the waiting one.
WAITING, COUNTS = "1 stale · 1 waiting", "1 rejected · 1 stale"
REVIEW_BUTTONS = ("Reject all", "Accept all", "Accept all others")


def accept_label(position):
    """The bar's accept button for these position words: "Accept all others" while a stale edit is listed (2.3.0's
    review bar, editor_review.rs, and scripts/editor/gate_review.py), else "Accept all"."""
    return "Accept all others" if "stale" in position else "Accept all"
BARE_DURATION = re.compile(r"(?<!took )(?<![\w.])\d+(?:\.\d+)? ?(?:ms|s)\b")
ANY_DURATION = re.compile(r"\d+(?:\.\d+)? ?(?:ms|s)\b")

NAMES = {
    "FA1": "tool rows",
    "FA2": "one message field",
    "FA3": "compose hides the message field",
    "FA4": "title bar",
    "FA5": "change colours",
    "FA6": "review text",
    "FA7": "editor tabs",
    "FA8": "block duration",
}
FAULTS = {
    "tool-rows-boxed": "FA1",
    "message-field-double-ring": "FA2",
    "message-field-with-compose": "FA3",
    "compose-taller-than-switcher": "FA4",
    "change-colours-plain": "FA5",
    "review-text-mid-word": "FA6",
    "review-position-never-shrinks": "FA6",
    "review-text-cut-first": "FA6",
    "review-position-no-tooltip": "FA6",
    "review-buttons-lose-labels": "FA6",
    "editor-tab-pill-border": "FA7",
    "duration-bare": "FA8",
}


# ---------------------------------------------------------------- the window


def make_home(home):
    """The run's HOME: ~/atlas-api with its commit and working-tree changes, and a quiet bash."""
    folder = home / "atlas-api"
    for name, text in FILES.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    side_window.git(folder, "init", "-q", "-b", "main")
    side_window.git(folder, "add", "-A")
    side_window.git(folder, "commit", "-q", "-m", "Start")
    (folder / "src/limits.rs").write_text(LIMITS.replace("600", "120"), encoding="utf-8")
    with (folder / "tests/routes.rs").open("a", encoding="utf-8") as stream:
        stream.write("\n#[test]\nfn limiter_refuses_over_it() {}\n")
    (folder / "README.md").unlink()
    (folder / "notes.txt").write_text("limit: 120\n", encoding="utf-8")
    (home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\ncd ~/atlas-api\n", encoding="utf-8")
    return folder


side_window.make_fixtures = make_home


def config_writer(home):
    def write(work):
        path = work / "config.xml"
        command = f"{PYTHON} {FAKE}"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n  <restore_layout>false</restore_layout>\n"
            "  <tools_panel>on</tools_panel>\n  <command_input>editor</command_input>\n"
            "  <cursor_blink>off</cursor_blink>\n  <animations>false</animations>\n  <post_ai>false</post_ai>\n"
            "  <theme>dark</theme>\n  <tab_style>vertical</tab_style>\n  <tab_groups>project</tab_groups>\n"
            "  <compose_spell_check>false</compose_spell_check>\n"
            f"  <agents>\n    <agent><name>{AGENT}</name><command>{command}</command>"
            f"<acp_command>{command}</acp_command></agent>\n  </agents>\n</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


class Window(side_window.SideWindow):
    """A side-tabs gate window at scale 2 on a screen wide enough for the widest check."""

    def __init__(self, work, app, fault):
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = WIDTH, HEIGHT
        self.agent_log = work / "agent.log"
        self.extra_env = {"GPUI_X11_SCALE_FACTOR": str(SCALE), "SHELL": "/bin/bash", "PATH": "/usr/bin:/bin",
                          "USER": "dev", "LOGNAME": "dev", "HOSTNAME": "demo", "FAKE_ACP_LOG": str(self.agent_log)}
        self.args = []
        self.ask_ai = False
        self.config_file = config_writer(work)
        self.screen_size = f"{WIDE * SCALE + 200}x{HEIGHT * SCALE + 200}"
        RealWindow.__init__(self, SCALE, work, app, {}, fault, keep=True)

    def controls(self):
        line = self.screen(SCREEN)
        return line.get("controls", []) if line else []

    def find(self, label=None, kind=None, group=None):
        return [c for c in self.controls() if (label is None or c.get("label") == label)
                and (kind is None or c.get("kind") == kind) and (group is None or c.get("group") == group)]

    def drawn(self, name):
        """{index: line} of landmark `name` whose box is drawn."""
        return {i: line for i, line in self.landmark_lines(name).items() if any(line.get("box") or [0])}

    def resize(self, width):
        self.pw = width * SCALE
        self.x("windowsize", "--sync", self.wid, str(self.pw), str(self.ph))
        time.sleep(2.0)

    def start_agent(self):
        scenario = self.work / "tools.json"
        scenario.write_text(json.dumps({"about": "tools", "turns": [TOOLS], "stop_reason": "end_turn"}), "utf-8")
        pane = self.pane_of(0)
        until(lambda: self.cwd(pane).endswith("/atlas-api"), "the first pane in ~/atlas-api", 20)
        self.owner.call(3, "agent_tool_set", tab_id=pane, name=AGENT)
        argv = [PYTHON, str(FAKE), "--scenario", str(scenario), "--log", str(self.agent_log)]
        self.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=self.cwd(pane))
        time.sleep(1.5)
        self.owner.call(4, "agent_prompt", tab_id=pane, text="Rate limit the search route")
        until(lambda: len(self.find(kind="agent-row")) >= 4 and self.find("Review 2 changes"),
              "four tool rows and Review 2 changes", 40)
        time.sleep(1.5)
        self.rows_in_view()

    def rows_in_view(self):
        """Turns the wheel up over the Blocks until every tool row is drawn inside the agent's pane: the turn ends
        with its edits and questions, so the view follows them down past the rows."""
        pane = self.landmark_box("pane", 0)
        if not pane:
            raise Fail("no pane landmark")

        def inside():
            rows = self.find(kind="agent-row")
            # The pane's first 40 logical px are its title bar.
            return rows and all(r["box"][1] >= pane[1] + 40 * SCALE and r["box"][1] + r["box"][3] <= pane[1] + pane[3]
                                for r in rows)

        for _ in range(30):
            if inside():
                time.sleep(0.8)
                return
            self.wheel(pane[0] + pane[2] // 2, pane[1] + pane[3] // 3, 2, down=False)
            time.sleep(0.3)
        raise Fail("the tool rows cannot be scrolled into the pane")


# ---------------------------------------------------------------- pixels


def pixel(image, x, y):
    return tuple(int(v) for v in image[int(y), int(x)])


def near(a, b, tolerance):
    return all(abs(p - q) <= tolerance for p, q in zip(a, b, strict=True))


def count_near(image, box, colour, tolerance):
    x, y, w, h = box
    if w <= 0 or h <= 0:
        return 0
    area = image[y:y + h, x:x + w]
    return int(((abs(area - list(colour)) <= tolerance).all(axis=2)).sum())


def spikes(values):
    """Places where a value stands out by at least 10 from both neighbours: a one-pixel line."""

    def apart(a, b):
        return max(abs(p - q) for p, q in zip(a, b, strict=True))

    return [i for i in range(1, len(values) - 1)
            if apart(values[i], values[i - 1]) >= 10 and apart(values[i], values[i + 1]) >= 10]


def right(box):
    return box[0] + box[2]


def middle(box):
    return box[1] + box[3] / 2


# ---------------------------------------------------------------- the checks


def fa1(win, image):
    wrong = []
    rows = win.find(kind="agent-row")
    if len(rows) != len(ROWS):
        return [f"{len(rows)} agent rows, {len(ROWS)} expected"]
    if [r.get("tool_kind") for r in rows] != [kind for kind, _, _ in ROWS]:
        wrong.append(f"tool_kind {[r.get('tool_kind') for r in rows]}, expected {[k for k, _, _ in ROWS]}")
    names = [r.get("icon_name") for r in rows]
    if None in names or len(set(names)) != len(names):
        wrong.append(f"icon_name {names}: four different names expected")
    for row, (_, verb, target) in zip(rows, ROWS, strict=True):
        icon = row.get("icon") or [0, 0, 0, 0]
        if icon[2] <= 0 or icon[3] <= 0:
            wrong.append(f"{row['label']!r} has no icon box")
        if (row.get("verb"), row.get("target")) != (verb, target):
            wrong.append(f"{row['label']!r}: verb/target {row.get('verb')!r}/{row.get('target')!r}")
        if row.get("target_family") != TERMINAL_FONT:
            wrong.append(f"{row['label']!r}: target_family {row.get('target_family')!r}")
        verb_box, target_box = row.get("verb_box") or [0, 0, 0, 0], row.get("target_box") or [0, 0, 0, 0]
        muted, bright = count_near(image, verb_box, MUTED, 18), count_near(image, verb_box, FOREGROUND, 18)
        if muted < 6 or bright:
            wrong.append(f"{row['label']!r}: verb {muted} muted and {bright} foreground pixels")
        if count_near(image, target_box, FOREGROUND, 18) < 6:
            wrong.append(f"{row['label']!r}: the target is not drawn in the foreground colour")
        box = row["box"]
        y = int(middle(box))
        outside_left, outside_right = pixel(image, box[0] - 6, y), pixel(image, right(box) + 5, y)
        if not near(pixel(image, box[0], y), outside_left, 6) or not near(pixel(image, right(box) - 1, y),
                                                                            outside_right, 6):
            wrong.append(f"{row['label']!r} has a side border")
    return wrong


def fa2(win, image):
    found = win.find(f"Message {AGENT}", "field")
    if not found:
        return ["no field 'Message Coding agent'"]
    box = found[0]["box"]
    wrong = []
    y = int(middle(box))
    across = [pixel(image, x, y) for x in range(box[0] - 24, box[0] + 7)]
    lines = [box[0] - 24 + i for i in spikes(across)]
    column = right(box) - 40
    down = [pixel(image, column, yy) for yy in range(box[1] - 24, box[1] + 7)]
    lines_v = [box[1] - 24 + i for i in spikes(down)]
    for name, found_lines, edge in (("across", lines, box[0]), ("down", lines_v, box[1])):
        if len(found_lines) > 1 or any(line not in (edge, edge + 1) for line in found_lines):
            wrong.append(f"{name}: border lines at {found_lines}, the field's edge at {edge}")
    return wrong


def fa3(win):
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+Return")
    if not until(lambda: win.drawn("compose-box"), "the compose box", 6):
        return ["the compose box did not open"]
    time.sleep(1.0)
    wrong = []
    fields = [c["label"] for c in win.controls() if c.get("kind") == "field" and
              str(c.get("label", "")).startswith("Message ")]
    if fields:
        wrong.append(f"with the compose box open the main window lists {fields}")
    win.key("Escape")
    # Escape closes the box; where the keyboard is elsewhere, its Close button does the same.
    if not _closed(win):
        close = win.find("Close", group="compose")
        if close:
            win.click_box(close[0]["box"])
    try:
        until(lambda: not win.drawn("compose-box"), "the compose box closing", 6)
        until(lambda: win.find(f"Message {AGENT}", "field"), "the message field back", 6)
    except Fail as error:
        wrong.append(f"after Escape: {error}")
    return wrong


def _closed(win):
    """Whether the compose box went within 3 s of Escape."""
    end = time.monotonic() + 3
    while time.monotonic() < end:
        if not win.drawn("compose-box"):
            return True
        time.sleep(0.1)
    return False


def fa4(win, image):
    wrong = []
    compose = win.find("Compose", group="agent-strip")
    plate = (win.drawn("agent-switcher").get(0) or {}).get("box")
    segments = win.find(group="agent-strip", kind="segment")
    if not compose or not plate:
        return [f"Compose {'found' if compose else 'missing'}, agent-switcher {'drawn' if plate else 'missing'}"]
    box = compose[0]["box"]
    if box[3] != plate[3] or abs(middle(box) - middle(plate)) > 1:
        wrong.append(f"Compose {box} beside the switcher plate {plate}")
    if any(s["box"][0] < plate[0] or right(s["box"]) > right(plate) for s in segments) or len(segments) != 2:
        wrong.append("the plate does not hold Blocks and Terminal")
    chip = win.drawn("agent-needs-you").get(0)
    if not chip or chip.get("text") != "Needs you":
        return [*wrong, f"agent-needs-you: {chip}"]
    cbox = chip["box"]
    if cbox[3] > plate[3] or cbox[3] < 16 * SCALE or abs(middle(cbox) - middle(plate)) > 1:
        wrong.append(f"the chip {cbox} beside the plate {plate}")
    y = int(middle(cbox))
    inside, outside = pixel(image, cbox[0] + 3, y), pixel(image, cbox[0] - 4, y)
    if near(inside, outside, 5):
        wrong.append(f"the chip has no plate ({inside} inside, {outside} beside it)")
    if win.find("Needs you"):
        wrong.append("a control is labelled Needs you")
    return wrong


def fa5(win):
    segment = win.find("Changes", "segment", "tools")
    if not segment:
        return ["no Changes segment in the tools panel"]
    win.click_box(segment[0]["box"])
    until(lambda: len(win.drawn("change-file")) >= len(EXPECTED_ROWS), "the Changes rows", 10)
    win.away((int(win.pw * 0.5), 8))
    time.sleep(1.0)
    image = win.shot("changes")
    wrong = []
    rows = {line.get("path"): line for line in win.drawn("change-file").values()}
    colours = {"added": ADDED, "removed": REMOVED, "modified": MODIFIED}
    for path, (status, added, removed) in EXPECTED_ROWS.items():
        line = rows.get(path)
        if not line:
            wrong.append(f"no row {path}")
            continue
        if line.get("status") != status:
            wrong.append(f"{path}: status {line.get('status')!r}")
        parts = [("status_box", STATUS_COLOUR[status], True), ("added_box", ADDED, added),
                 ("removed_box", REMOVED, removed)]
        for field, colour, wanted in parts:
            box = line.get(field)
            if box is None:
                wrong.append(f"{path}: no {field}")
                continue
            if wanted is None:
                continue
            if bool(any(box)) != wanted:
                wrong.append(f"{path}: {field} {box}, {'drawn' if wanted else 'not drawn'} expected")
                continue
            if not wanted:
                continue
            own = count_near(image, box, colour, 20)
            others = sum(count_near(image, box, other, 20) for other in colours.values() if other != colour)
            if own < 6 or others:
                wrong.append(f"{path}: {field} has {own} pixels of its colour and {others} of the others")
    return wrong


def review_bar(win):
    return win.drawn("editor-review-bar").get(0)


def position_numbers(position):
    """The numbers form of the review bar's position words: "Edit k of N" and "k of N · against HEAD" become "k/N";
    counts such as "1 stale · 1 waiting" keep their numbers and separators, "1 · 1"."""
    found = re.fullmatch(r"(?:Edit )?(\d+) of (\d+)(?: · against HEAD)?", position)
    if found:
        return f"{found[1]}/{found[2]}"
    return " · ".join(part.split(" ")[0] for part in position.split(" · "))


def tooltip_after(win, start):
    """The box of the newest tooltip surface written after record line `start`, or None when none is drawn."""
    newest = None
    for line in win.records()[start:]:
        if line.get("record") == "surface" and line.get("name") == "tooltip":
            newest = line.get("box") or [0, 0, 0, 0]
    return newest if newest and any(newest) else None


def review_buttons(win):
    """{label: control} of the review bar's buttons."""
    return {c.get("label"): c for c in win.find(group="editor-review-bar") if c.get("label") in REVIEW_BUTTONS}


def fa6_at(win, width, position, expect, labels):
    """The bar at `width` with the position words `position`. `expect` is "whole" (nothing shrinks), "shrunk" (the
    numbers form and a cut text) or None (only the rules that hold at every width). `labels` holds the buttons'
    label widths drawn in the wide window, filled in when `expect` is "whole"."""
    win.resize(width)
    at = f"at {width} ({position})"
    until(lambda: review_bar(win), f"the review bar at {width}", 6)
    time.sleep(0.5)
    bar = review_bar(win)
    wrong = []
    text, shown = bar.get("text"), bar.get("shown")
    if text != REVIEW_TEXT:
        return [f"{at}: text {text!r}"]
    if bar.get("position") != position:
        return [f"{at}: position {bar.get('position')!r}"]
    if not isinstance(shown, str):
        return [f"{at}: no shown field"]
    numbers = position_numbers(position)
    drawn, tip = bar.get("position_shown"), bar.get("position_tooltip")
    if shown != text:
        prefix = shown[:-1]
        if not shown.endswith("…") or not prefix or not text.startswith(prefix) or \
                prefix != prefix.rstrip() or text[len(prefix)] != " ":
            wrong.append(f"{at}: shown {shown!r} is not a whole-word prefix and an ellipsis")
    if drawn not in (position, numbers):
        wrong.append(f"{at}: position_shown {drawn!r}, {position!r} or {numbers!r} expected")
    elif tip != (position if drawn == numbers else ""):
        wrong.append(f"{at}: position_tooltip {tip!r} while the position is drawn as {drawn!r}")
    if shown != text and drawn != numbers:
        wrong.append(f"{at}: the text is cut to {shown!r} while the position words are drawn whole ({drawn!r})")
    if expect == "whole" and (shown, drawn) != (text, position):
        wrong.append(f"{at}: shown {shown!r} and position_shown {drawn!r}, both whole expected")
    if expect == "shrunk" and (drawn != numbers or shown == text):
        wrong.append(f"{at}: position_shown {drawn!r} and shown {shown!r}: {numbers!r} and a cut text expected")
    text_box, position_box, bar_box = bar.get("text_box"), bar.get("position_box"), bar.get("box")
    buttons = review_buttons(win)
    accept_name = accept_label(position)
    if not text_box or not position_box or set(buttons) != {"Reject all", accept_name}:
        found = f"{at}: text_box {text_box}, position_box {position_box}, buttons {sorted(buttons)}"
        return [*wrong, f"{found}, want ['Reject all', {accept_name!r}]"]
    reject, accept = buttons["Reject all"]["box"], buttons[accept_name]["box"]
    if right(text_box) > position_box[0] or right(position_box) > reject[0] or right(accept) > right(bar_box) + 1:
        wrong.append(f"{at}: text {text_box}, position {position_box}, Reject all {reject}, {accept_name} {accept}, "
                     f"bar {bar_box}")
    for label, control in buttons.items():
        box, label_box = control["box"], control.get("label_box")
        if not label_box or label_box[0] < box[0] or right(label_box) > right(box):
            wrong.append(f"{at}: {label!r} label_box {label_box} in {box}")
            continue
        if expect == "whole":
            labels[label] = label_box[2]
        elif label in labels and abs(label_box[2] - labels[label]) > 1:
            wrong.append(f"{at}: {label!r} label {label_box[2]} px wide, {labels[label]} in the wide window")
    if expect == "shrunk" and drawn == numbers:
        start = len(win.records())
        win.move(position_box[0] + position_box[2] // 2, position_box[1] + position_box[3] // 2)
        try:
            until(lambda: tooltip_after(win, start), "a tooltip", 3)
        except Fail:
            wrong.append(f"{at}: the pointer on {numbers!r} for 3 s draws no tooltip")
        win.away((int(win.pw * 0.5), 8))
        time.sleep(0.5)
    return wrong


def reject_first(win):
    """Rejects the first hunk band's edit, so the position words become "1 rejected · 1 stale"."""
    reject = win.find("Reject", group="editor-hunk-0")
    if not reject:
        raise Fail("no Reject button in the first hunk band")
    win.click_box(reject[0]["box"])
    try:
        until(lambda: (review_bar(win) or {}).get("position") == COUNTS, f"the position {COUNTS!r}", 6)
    except Fail as error:
        raise Fail(f"after Reject the position is {(review_bar(win) or {}).get('position')!r}") from error
    win.away((int(win.pw * 0.5), 8))
    time.sleep(0.5)


def fa6(win):
    wrong, labels = [], {}
    for width, expect in ((WIDE, "whole"), (WIDTH, None), (MIDDLE, None), (NARROW, "shrunk")):
        wrong += fa6_at(win, width, WAITING, expect, labels)
    win.resize(WIDTH)
    try:
        reject_first(win)
    except Fail as error:
        return [*wrong, str(error)]
    for width, expect in ((WIDE, "whole"), (NARROW, "shrunk")):
        wrong += fa6_at(win, width, COUNTS, expect, labels)
    win.resize(WIDTH)
    return wrong


def fa7(win):
    win.away((int(win.pw * 0.5), 8))
    time.sleep(0.8)
    image = win.shot("tabs")
    tabs = win.find(kind="tab", group="editor-tabs")
    strip = (win.drawn("editor-tabs").get(0) or {}).get("box")
    if len(tabs) != 2 or not strip:
        return [f"{len(tabs)} editor tabs, strip {strip}"]
    wrong = []
    if len({(t["box"][1], t["box"][3], t.get("radius")) for t in tabs}) != 1:
        wrong.append(f"tops, heights or radii differ: {[(t['box'], t.get('radius')) for t in tabs]}")
    pads = [t["label_box"][0] - t["box"][0] for t in tabs if t.get("label_box")]
    if len(pads) != 2 or abs(pads[0] - pads[1]) > 1:
        wrong.append(f"label insets {pads}")
    active = [t for t in tabs if t.get("checked")]
    other = [t for t in tabs if not t.get("checked")]
    if len(active) != 1:
        return [*wrong, "no single active tab"]
    box = active[0]["box"]
    y = int(middle(box))
    edge, plate = pixel(image, box[0], y), pixel(image, box[0] + 6, y)
    strip_colour = pixel(image, right(strip) - 4, int(middle(strip)))
    if not near(edge, plate, 6):
        wrong.append(f"the active tab's edge {edge} differs from its plate {plate}")
    if near(plate, strip_colour, 5):
        wrong.append("the active tab has no plate")
    inactive = pixel(image, other[0]["box"][0] + 6, int(middle(other[0]["box"])))
    if not near(inactive, strip_colour, 6):
        wrong.append(f"the inactive tab is filled ({inactive}, strip {strip_colour})")
    return wrong


def fa8(win):
    win.x("windowfocus", "--sync", win.wid)
    tab = win.new_tab_in_project()
    win.send(tab, "true\r")
    until(lambda: win.drawn("meta-text"), "the block's meta-text landmark", 10)
    time.sleep(0.5)
    if any("text" not in line for line in win.drawn("meta-text").values()):
        return ["the meta-text landmarks have no text field"]
    win.away((int(win.pw * 0.5), 8))
    time.sleep(1.0)
    texts = [line.get("text", "") for line in win.drawn("meta-text").values()]
    wrong = [f"bare duration in {t!r}" for t in texts if BARE_DURATION.search(t)]
    first_row = win.landmark_box("pane-text")
    if not first_row or not any(first_row):
        return [*wrong, "no pane-text landmark"]
    win.move(first_row[0] + first_row[2] // 3, first_row[1] + first_row[3] // 2)
    time.sleep(1.2)
    texts = [line.get("text", "") for line in win.drawn("meta-text").values()]
    if not any(ANY_DURATION.search(t) for t in texts):
        wrong.append(f"with the pointer on the block no duration shows: {texts}")
    return wrong


def new_tab_in_project(self):
    count = len(self.workspace()["groups"])
    self.key("ctrl+shift+t")
    until(lambda: len(self.workspace()["groups"]) > count, "a new tab", 20)
    pane = self.pane_of(count)
    until(lambda: self.cwd(pane).endswith("/atlas-api"), "the new tab in ~/atlas-api", 20)
    time.sleep(1.0)
    return count


Window.new_tab_in_project = new_tab_in_project


# ---------------------------------------------------------------- the run


def run(app, fault, keep, only):
    results = {}

    def say(number, wrong):
        results[number] = not wrong
        print(f"PASS {number} {NAMES[number]}" if not wrong else f"FAIL {number} {NAMES[number]}: {'; '.join(wrong)}",
              flush=True)

    def attempt(number, function, *args):
        if only and number != only:
            return
        try:
            say(number, function(*args))
        except Exception as error:  # noqa: BLE001
            say(number, [f"{type(error).__name__}: {error}"])
            if os.environ.get("BOLTTY_GATE_TRACE"):
                traceback.print_exc()

    work = Path(tempfile.mkdtemp(prefix="boltty-finish-a-"))
    win = None
    try:
        win = Window(work, app, fault)
        until(lambda: win.screen(SCREEN), "the window draws", 20)
        time.sleep(1.0)
        win.start_agent()
        win.away((int(win.pw * 0.5), 8))
        time.sleep(1.0)
        image = win.shot("agent")
        attempt("FA1", fa1, win, image)
        attempt("FA2", fa2, win, image)
        attempt("FA4", fa4, win, image)
        attempt("FA3", fa3, win)
        attempt("FA5", fa5, win)
        if not only or only in ("FA6", "FA7"):
            review = win.find("Review 2 changes")
            if review:
                win.click_box(review[0]["box"])
                until(lambda: review_bar(win), "the editor's review bar", 10)
                time.sleep(1.0)
        attempt("FA7", fa7, win)
        attempt("FA6", fa6, win)
        attempt("FA8", fa8, win)
    except Exception as error:  # noqa: BLE001
        for number in NAMES:
            if number not in results and (not only or number == only):
                say(number, [f"the window could not be set up: {type(error).__name__}: {error}"])
    finally:
        if win is not None:
            win.close()
        if not keep:
            shutil.rmtree(work, ignore_errors=True)
        else:
            print(f"kept {work}", flush=True)
    return results


def main(argv):
    def arg(name, default=None):
        return argv[argv.index(name) + 1] if name in argv else default

    app = arg("--app")
    if not app:
        print("FAIL: --app PATH is required")
        return 1
    fault, only, keep = arg("--fault"), arg("--only"), "--keep" in argv
    if fault is not None and fault not in FAULTS:
        print(f"FAIL: unknown fault {fault!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if only is not None and only not in NAMES:
        print(f"FAIL: unknown check {only!r}")
        return 1
    if fault and not only:
        only = FAULTS[fault]
    results = run(Path(app).resolve(), fault, keep, only)
    passed = bool(results) and all(results.values())
    if fault:
        caught = results.get(FAULTS[fault]) is False
        print(f"{'PASS' if caught else 'FAIL'} fault {fault} {'caught' if caught else 'not caught'} by "
              f"{FAULTS[fault]}")
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
