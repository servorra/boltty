#!/usr/bin/env python3
"""Gates SP1 to SP5: the side tabs and the tools panel each on the left or the right, in a chosen order (editor-plan.md
13.3 and 13.6).

Usage: gate_side_panels.py [--app PATH] [--fault NAME] [--only SP1|...|SP5] [--keep]

Each window is boltty-gpui (built with control-faults) in the side tabs harness (side_window.SideWindow: scratch HOME
and XDG folders) at scale 1, so device px are logical px, with font_family "JetBrains Mono" at font_size 16 (cell
9.6 px, gate_font_fallback.py's JETBRAINS_CELL) and the tools panel on.

Config keys: side_tabs_side "left" | "right" (default left; counts only with tab_style vertical), tools_panel_side
"auto" | "left" | "right" (default auto: right with side tabs, left with top tabs), side_panel_order "tabs-outside" |
"tools-outside" (default tabs-outside; counts only when both panels share a side, naming the one at the window's
edge).

Record contract: today's landmarks side-tabs (the column's box), tools-panel (the panel's box, absent while it is put
away) and pane (each pane's outer box), and the title bar's icon-buttons "Side tabs" (with side tabs) and "Tools
panel" (both, once each panel has a toggle on its own side). Settings > General's Layout group: rows "Tabs" (segments
Top, Side), "Side tabs" (segments Left, Right; group row:side_tabs_side), "Tools panel" (a menu of Auto, Left, Right;
group row:tools_panel_side), "On the same side" (segments "Tabs at the edge", "Tools at the edge"; group
row:side_panel_order; its segments enabled false and cursor "not-allowed" while the panels are on different sides) and
"Group by project". A changed row has a "Reset to default" button in its group.

Widths, fixed before the run: a panel is 236 wide (tokens SIDE_COLUMN_WIDTH; the tools panel has the same width), the
folded side column 52, a divider 1. A panel at the window's left edge sits at x 0 and the next one at 237; at the
right edge it ends at W and the next one ends at W - 237. The pane starts after the last left panel and its divider,
and ends before the first right panel's divider. A pane keeps 60 columns: 60 x 9.6 + 2 x 12 (PANE_PADDING) = 600 px.

Expected results:
  SP1 default   W 2000, side tabs: side-tabs x 0, tools-panel x 1764 (ends at 2000), the pane from 237 to 1763.
                Top tabs, tools_panel_side auto: tools-panel x 0, no side-tabs, the pane from 237.
  SP2 each side W 2000, side tabs, all 8 combinations of side_tabs_side x tools_panel_side (left, right) x
                side_panel_order: side-tabs and tools-panel at the x the table below gives, the pane between them.
                  tabs left,  tools right: tabs 0,    tools 1764, pane 237..1763 (order makes no difference)
                  tabs right, tools left:  tabs 1764, tools 0,    pane 237..1763
                  both left,  tabs-outside: tabs 0, tools 237, pane 474..2000
                  both left,  tools-outside: tools 0, tabs 237, pane 474..2000
                  both right, tabs-outside: tabs 1764, tools 1527, pane 0..1526
                  both right, tools-outside: tools 1764, tabs 1527, pane 0..1526
                The title bar's "Side tabs" button's centre is left of W/2 exactly when the side tabs are on the left,
                and "Tools panel"'s exactly when the tools panel is.
  SP3 give way  for each of the 4 side combinations (tabs-outside): at W 1064 (both panels open would leave the pane
                1064 - 474 = 590 < 600 px, the side column alone 827): no tools-panel, side-tabs 236 wide; at W 800
                (the side column alone would leave 563): no tools-panel, side-tabs 52 wide. The pane is at least 600
                wide in each.
  SP4 Settings  side tabs, Settings > General: "On the same side"'s segments are enabled false with cursor
                "not-allowed" (panels apart). "Right" clicked in row:side_tabs_side: within 2 s side-tabs is at x
                1764 and tools-panel at 1527 (both right, tabs-outside), and the order row's segments are enabled
                true; "Tools at the edge" clicked: tools-panel at 1764, side-tabs at 1527. "Reset to default" in
                row:side_tabs_side: the config file no longer holds side_tabs_side and side-tabs is back at x 0.
  SP5 bad value tools_panel_side "top" with top tabs: the window starts, its stderr holds
                `tools_panel_side must be "left", "right" or "auto"`, and the tools panel is at x 0 (auto).

Planted faults (BOLTTY_CONTROL_FAULT; each must fail exactly its check): tools-left-default SP1, order-ignored SP2,
give-way-by-side SP3, order-row-live SP4, side-unchecked SP5.

Prints one "PASS SPn name" or "FAIL SPn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
PANEL, FOLDED, DIVIDER = 236, 52, 1
TALL = 900
NEEDED = 600
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "startup_animation": False,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
    "font_family": "JetBrains Mono",
    "font_size": 16,
    "tools_panel": "on",
}
NAMES = {"SP1": "default", "SP2": "each-side", "SP3": "give-way", "SP4": "settings", "SP5": "bad-value"}
FAULTS = {
    "tools-left-default": "SP1",
    "order-ignored": "SP2",
    "give-way-by-side": "SP3",
    "order-row-live": "SP4",
    "side-unchecked": "SP5",
}
BAD_MESSAGE = 'tools_panel_side must be "left", "right" or "auto"'
results = {}


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wait(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def expected(width, tabs, tools, order):
    """{"tabs": x, "tools": x, "pane": (left, right)} for a window `width` wide with both panels open."""
    left, right = [], []
    sides = {"tabs": tabs, "tools": tools}
    outside = "tabs" if order == "tabs-outside" else "tools"
    for name in sorted(sides, key=lambda n: n != outside):  # the outside one first
        (left if sides[name] == "left" else right).append(name)
    xs, cursor = {}, 0
    for name in left:
        xs[name] = cursor
        cursor += PANEL + DIVIDER
    end = width
    for name in right:
        xs[name] = end - PANEL
        end -= PANEL + DIVIDER
    xs["pane"] = (cursor, end)
    return xs


class Window:
    def __init__(self, width, **config):
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = width, TALL
        self.width = width
        self.root = Path(tempfile.mkdtemp(prefix="boltty-panels-"))
        self.win = SideWindow(self.root, APP, {**CONFIG, **config}, fault=FAULT, extra_env={"SHELL": "/bin/bash"},
                              keep=KEEP)
        chrome_harness.until(lambda: self.win.screen("main-window"), "the window draws", 20)
        time.sleep(1)

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.root, ignore_errors=True)

    def box(self, name):
        line = self.win.landmark_lines(name).get(0)
        box = (line or {}).get("box")
        return box if box and any(box) else None

    def pane(self):
        return self.box("pane")

    def layout(self):
        """{"tabs": x, "tools": x, "pane": (left, right)} as drawn; None for a panel not drawn."""
        tabs, tools, pane = self.box("side-tabs"), self.box("tools-panel"), self.pane()
        return {
            "tabs": tabs and tabs[0],
            "tools": tools and tools[0],
            "pane": pane and (pane[0], pane[0] + pane[2]),
        }

    def controls(self, screen="main-window"):
        return (self.win.screen(screen) or {}).get("controls", [])

    def control(self, label, screen="main-window", group=None):
        return next(
            (c for c in self.controls(screen) if c.get("label") == label and (group is None or c.get("group") == group)),
            None,
        )

    def click(self, control):
        x, y, w, h = control["box"]
        self.win.move(x + w / 2, y + h / 2)
        time.sleep(0.15)
        self.win.x("click", "1")
        time.sleep(0.4)


def story(number, width, body, **config):
    wrong = []
    w = None
    try:
        w = Window(width, **config)
        body(w, wrong)
    except (Fail, chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    finally:
        if w is not None:
            w.close()
    return wrong


def compare(w, want, what):
    got = wait(lambda: w.layout() if w.layout() == want else None, 3) or w.layout()
    return [] if got == want else [f"{what}: drawn {got}, want {want}"]


def toggles(w, tabs, tools):
    """The title bar's toggles sit on their panel's side."""
    wrong = []
    for label, side in (("Side tabs", tabs), ("Tools panel", tools)):
        if side is None:
            continue
        button = w.control(label)
        if button is None:
            wrong.append(f"no title bar button {label!r}")
            continue
        x = button["box"][0] + button["box"][2] / 2
        if (x < w.width / 2) != (side == "left"):
            wrong.append(f"the {label!r} button at x {x:.0f} is not on the {side}")
    return wrong


# ---------------------------------------------------------------- the checks


def sp1():
    def side(w, wrong):
        wrong += compare(w, expected(2000, "left", "right", "tabs-outside"), "side tabs by default")

    def top(w, wrong):
        tools = wait(lambda: w.box("tools-panel"), 3)
        if tools is None or tools[0] != 0 or w.box("side-tabs") is not None:
            wrong.append(f"top tabs, auto: tools-panel {tools}, side-tabs {w.box('side-tabs')}; want tools at x 0")
        pane = w.pane()
        if pane is None or pane[0] != PANEL + DIVIDER:
            wrong.append(f"top tabs: the pane {pane}, want it from {PANEL + DIVIDER}")

    wrong = story("SP1", 2000, side, tab_style="vertical")
    wrong += story("SP1", 2000, top, tab_style="horizontal", tools_panel_side="auto")
    check("SP1", not wrong, "; ".join(wrong))


def sp2():
    wrong = []
    for tabs in ("left", "right"):
        for tools in ("left", "right"):
            for order in ("tabs-outside", "tools-outside"):
                what = f"tabs {tabs}, tools {tools}, {order}"

                def body(w, wrong, tabs=tabs, tools=tools, order=order, what=what):
                    wrong += compare(w, expected(2000, tabs, tools, order), what)
                    wrong += [f"{what}: {t}" for t in toggles(w, tabs, tools)]

                wrong += story("SP2", 2000, body, tab_style="vertical", side_tabs_side=tabs, tools_panel_side=tools,
                               side_panel_order=order)
    check("SP2", not wrong, "; ".join(wrong))


def sp3():
    wrong = []
    for tabs in ("left", "right"):
        for tools in ("left", "right"):
            for width, folded in ((1064, False), (800, True)):
                what = f"tabs {tabs}, tools {tools}, W {width}"

                def body(w, wrong, what=what, folded=folded):
                    def settled():
                        side = w.box("side-tabs")
                        return side if side and w.box("tools-panel") is None else None

                    side = wait(settled, 3)
                    want = FOLDED if folded else PANEL
                    if side is None or side[2] != want:
                        wrong.append(f"{what}: tools-panel {w.box('tools-panel')}, side-tabs {w.box('side-tabs')}; "
                                     f"want no tools panel and the side column {want} wide")
                    pane = w.pane()
                    if pane is None or pane[2] < NEEDED:
                        wrong.append(f"{what}: the pane {pane}, want at least {NEEDED} wide")

                wrong += story("SP3", width, body, tab_style="vertical", side_tabs_side=tabs, tools_panel_side=tools)
    check("SP3", not wrong, "; ".join(wrong))


def sp4():
    def body(w, wrong):
        w.win.x("windowfocus", "--sync", w.win.wid)
        w.win.key("ctrl+comma")
        page = wait(lambda: w.control("General", "settings", "settings-pages"), 5)
        if page is None:
            raise Fail("Settings has no General page")
        w.click(page)

        def order_segments():
            return [c for c in w.controls("settings") if c.get("group") == "row:side_panel_order"
                    and c.get("kind") == "segment"]

        segments = wait(order_segments, 3)
        if not segments:
            raise Fail("Settings > General has no 'On the same side' segments (group row:side_panel_order)")
        if any(c.get("enabled") is not False or c.get("cursor") != "not-allowed" for c in segments):
            wrong.append(f"panels apart: order segments {[(c.get('label'), c.get('enabled'), c.get('cursor')) for c in segments]}, "
                         "want disabled with the not-allowed cursor")
        right = w.control("Right", "settings", "row:side_tabs_side")
        if right is None:
            raise Fail("no 'Right' segment in row:side_tabs_side")
        w.click(right)
        want = expected(2000, "right", "right", "tabs-outside")
        got = wait(lambda: w.layout() if w.layout()["tabs"] == want["tabs"] and w.layout()["tools"] == want["tools"]
                   else None, 2)
        if got is None:
            wrong.append(f"side tabs to the right: drawn {w.layout()}, want tabs {want['tabs']}, tools {want['tools']}")
        if not wait(lambda: order_segments() and all(c.get("enabled") is True for c in order_segments()), 2):
            wrong.append("both panels on the right: the order row's segments are not enabled")
        edge = w.control("Tools at the edge", "settings", "row:side_panel_order")
        if edge is None:
            wrong.append("no 'Tools at the edge' segment")
        else:
            w.click(edge)
            want = expected(2000, "right", "right", "tools-outside")
            if not wait(lambda: w.layout()["tools"] == want["tools"] and w.layout()["tabs"] == want["tabs"], 2):
                wrong.append(f"tools at the edge: drawn {w.layout()}, want tools {want['tools']}, tabs {want['tabs']}")
        reset = w.control("Reset to default", "settings", "row:side_tabs_side")
        if reset is None:
            wrong.append("no Reset to default on the changed Side tabs row")
        else:
            w.click(reset)
            time.sleep(0.6)
            config = json.loads(Path(w.win.config_path).read_text())
            if "side_tabs_side" in config:
                wrong.append(f"after Reset the config still holds side_tabs_side {config['side_tabs_side']!r}")
            if not wait(lambda: w.layout()["tabs"] == 0, 2):
                wrong.append(f"after Reset: side-tabs at {w.layout()['tabs']}, want 0")

    wrong = story("SP4", 2000, body, tab_style="vertical")
    check("SP4", not wrong, "; ".join(wrong))


def sp5():
    def body(w, wrong):
        tools = wait(lambda: w.box("tools-panel"), 3)
        if tools is None or tools[0] != 0:
            wrong.append(f"tools-panel {tools}, want x 0 (auto with top tabs)")
        if BAD_MESSAGE not in w.win.errors():
            wrong.append(f"stderr does not hold {BAD_MESSAGE!r}: {w.win.errors()[-200:]!r}")

    wrong = story("SP5", 2000, body, tab_style="horizontal", tools_panel_side="top")
    check("SP5", not wrong, "; ".join(wrong))


CHECKS = {"SP1": sp1, "SP2": sp2, "SP3": sp3, "SP4": sp4, "SP5": sp5}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty-gpui at {APP}")
        return 1
    chosen = [ONLY] if ONLY else ([FAULTS[FAULT]] if FAULT else list(CHECKS))
    for number in chosen:
        CHECKS[number]()
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
