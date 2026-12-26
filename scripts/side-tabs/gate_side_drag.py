#!/usr/bin/env python3
"""Gate for moving tabs and projects in the side tabs: by dragging and by Ctrl+Shift+Page Up and Page Down.

Built to the approved tab-reorder mockup and its Rules (Marc,
2026-12-05, Y172 A) and the gate list designs/side-tab-drag-gates.md, with the key choice fixed (Y173 A):
Ctrl+Shift+PageUp and PageDown move a tab or a project one place, from a pane or from the side tabs, and a program in
the pane no longer gets those two keys while the side tabs are on.

Usage: gate_side_drag.py [--app PATH] [--only D1,K1,...] [--fault NAME] [--keep]

Each check opens its own window (side_window.SideWindow, scale 1 unless the check says 1.5): tab_style vertical,
tab_groups project, side tab lines graph, tools panel off, animations off, restore_layout false unless the check
says otherwise. The pointer is driven with xdotool: press, moves of 4 px with 10 ms pauses, release. The gate reads
the control record, the owner API and, for the pointer's shape, the X server (cursor_shape.py).

## What the window records (the contract this gate reads; new fields are marked new)

- `side-tab-row` (as RECORD.md): drawn rows give `"text"` (the tab's name, escaped), `"group"` (its project's label)
  and `"tab"`. New: `"moving": true` on the row being dragged and on its pane rows, false or absent otherwise.
- `side-tab-group` (as RECORD.md): `"project"`, `"folded"`. New: `"moving": true` on a header being dragged.
- New: landmark `side-tabs-list` (index 0): the list's visible box (below the Filter field).
- New: landmark `side-drop-line` (index 0): its box while the drop line shows, box [0,0,0,0] otherwise.
- New: landmark `side-drag` (index 0) while a drag runs (the pointer pressed on a row or header and moved more than
  4 px): its box the card that follows the pointer, `"kind"` `tab` or `project`, `"text"` the dragged tab's name or
  project's label (escaped) and `"allowed"` (true while a release would move something); box [0,0,0,0] otherwise.
- New: each project header is a control, kind `list-row`, group `side-tabs`, label its project's label, in the arrow
  keys' order with the tab rows (paint order), so Up from a project's first tab row gives its header the keyboard.
  A control holding the keyboard has `state` `focus` (RECORD.md). Tab rows are `list-row` controls labelled with the
  tab's name, as today.
- New: palette rows "Move tab up", "Move tab down", "Move project up", "Move project down"; the two tab rows have
  `keys` Ctrl+Shift+PageUp and Ctrl+Shift+PageDown (compared without spaces and case).

## Fixture

Three git repositories in the fixture home, ~/A, ~/B and ~/C (one commit each). The window's first tab and five new
ones (Ctrl+Shift+T) are moved with `cd` and named through the owner API (v3 tab_rename) A1, A2 | B1, B2, B3 | C1.
Projects other than the shown tab's start folded (Y79), so each folded header is opened with a click.
S0 (setup): within 20 s the headers in paint order are A, B, C, the rows A1 A2 B1 B2 B3 C1, and the server's tab
order (workspace_get's groups, by name) the same; without it every check fails as "setup".

"rows" below means the drawn side-tab-rows' texts in paint order (top to bottom), "headers" the drawn
side-tab-groups' projects in paint order, "the server" the names of workspace_get's groups in order. "Unchanged" means
rows, headers and the server are as at the start of the check, read 1 s after the last action.

## Checks and expected results (fixed before the build)

  D1 tab-down      B1 dragged and released on the lower half of B3's row: within 1 s rows A1 A2 B2 B3 B1 C1 and the
                   server in the same order; the shown tab (workspace_get active) is the one shown before the drag.
                   Run at scale 1 and at 1.5 (D1 and D1@1.5).
  D2 tab-up        B3 dragged and released on the upper half of B1's row: rows A1 A2 B3 B1 B2 C1.
  D3 drop-line     B1 dragged; held over the lower half of B3's row: exactly one side-drop-line, its height 2 x scale
                   px, its top within 1 px of (B3's row bottom - height/2), its left and width within 1 px of B3's
                   row's; at scale 1 its middle pixel blue (B >= R + 40 and B >= G + 20; the mockup's --route blue).
                   Held over the upper half of B2's row: the line's top within 1 px of (B2's row top - height/2).
                   After the release: no line. A second press on B1 moved 3 px and released: no side-drag and no
                   line at any time, and within 1 s the shown tab is B1 (a click shows the tab, as today).
                   Run at scale 1 and at 1.5.
  D4 esc-cancels   B1 dragged over B3's lower half, the line showing, Escape with the button held: within 0.5 s no
                   line and no side-drag; the release over B3 then: unchanged, and the shown tab is still the one
                   shown before (the release neither drops nor selects B3).
  D5 focus-lost    as D4, but the window loses the keyboard (X focus to none) instead of Escape: within 0.5 s no line
                   and no side-drag; after the release, unchanged.
  D6 other-project A1 dragged and held over the middle of B2's row, then of C's header, then 40 px below C1's row
                   (the empty list), then over the "Filter tabs" field: at each, no line, side-drag's allowed false
                   and the pointer OperationNotAllowed; released over B2: unchanged.
  D7 own-row       B2 dragged and held over the middle of its own row: no line, allowed false; released: unchanged.
                   C1 (the only tab of C) dragged over its own row: the same.
  D8 header-down   A's header dragged and released on the lower half of C1's row: headers B, C, A; rows B1 B2 B3 C1
                   A1 A2; the server B1 B2 B3 C1 A1 A2.
  D9 header-up     C's header dragged and released on the upper half of A's header: headers C, A, B; rows C1 A1 A2
                   B1 B2 B3.
  D10 header-line  A's header dragged and held over the lower half of B2's row, then of B3's row: the line's top
                   within 1 px of a gap between projects (B3's row bottom or C's header top, minus height/2) each
                   time, never between two of B's rows.
  D11 folded       B folded and then A folded (by clicks on their headers), then A's header dragged below C1 as in
                   D8: headers B, C, A; A and B still folded, C still open; the server B1 B2 B3 C1 A1 A2.
  D12 what-shows   during D1's drag, held over B3's lower half: B1's row has moving true and no other row has;
                   side-drag has kind "tab", text "B1", allowed true and a box within 48 px of the pointer; the
                   pointer is ClosedHand. After the release: no side-drag, no row moving, and the pointer, over a
                   row, PointingHand.
  O1 other-last    a seventh tab in ~/plain (no repository, so in Other), named O1: headers A, B, C, Other. Other's
                   header pressed and moved 40 px up: no side-drag; released: unchanged. A's header dragged and held
                   40 px below O1's row: no line; released: unchanged.
  F1 filter        "B" typed into "Filter tabs": B1 dragged onto B3's lower half: no side-drag at any time and, once
                   the filter is cleared with Escape, unchanged. With the filter holding "B" again, B1's row clicked
                   and Ctrl+Shift+PageDown: unchanged after the filter is cleared.
  F2 folded-shown  B folded; a bell in B2 (printf '\\a' through the owner API), so B2's row still shows: B2's row
                   dragged onto A1's row and onto the place below C1: no side-drag at any time; unchanged.
  G1 flat          a window with tab_groups none: C1 dragged and released on the upper half of A1's row: rows C1 A1 A2
                   B1 B2 B3 and the server the same.
  K1 key-tab       a click on B1's row (it gets the keyboard), then Ctrl+Shift+PageDown twice: rows A1 A2 B2 B3 B1 C1;
                   a third: unchanged from that (B1 stays last in B, never in C); Ctrl+Shift+PageUp three times: the
                   start order again, and a fourth: unchanged. After each step the server's order equals the rows.
  K2 key-header    a click on A1's row, then Up: A's header control has state focus. Ctrl+Shift+PageDown: headers
                   B, A, C; Ctrl+Shift+PageUp: A, B, C; Ctrl+Shift+PageUp again: A, B, C. Then Enter: within 1 s A's
                   header has folded true; Space: folded false (a key on a focused header folds it as a click does).
  K3 key-pane      B2 shown and its pane running `cat -v` (typed through the owner API), the pane clicked (it has the
                   keyboard): Ctrl+Shift+PageDown moves B2 one place (rows A1 A2 B1 B3 B2 C1), and 1 s later the
                   pane's text holds no "[5;6~" or "[6;6~" (the program did not get the key).
  K4 top-tabs      a window with tab_style horizontal: the same keys in a pane running `cat -v` reach the program
                   (the pane's text holds "[6;6~" within 2 s) and the server's order is unchanged.
  K5 palette       the palette (Ctrl+Shift+P) with "move" typed lists rows labelled "Move tab up", "Move tab down",
                   "Move project up" and "Move project down"; the tab rows' keys are Ctrl+Shift+PageUp and
                   Ctrl+Shift+PageDown. B1 shown, "Move tab down" chosen (Return on that row): rows A1 A2 B2 B1 B3 C1.
  N1 numbers       after K1's first two moves (rows A1 A2 B2 B3 B1 C1), Ctrl+3 shows B2 and Ctrl+5 shows B1.
  N2 new-at-end    after D8's order (headers B, C, A): a new tab (Ctrl+Shift+T) moved to ~/B and named B4: rows B1 B2
                   B3 B4 C1 A1 A2; a new tab moved to a new repository ~/D and named D1: headers B, C, A, D.
  R1 reattach      D8's drop, then the window closed (its process only) and a new window started on the same
                   socket: within 10 s headers B, C, A and rows B1 B2 B3 C1 A1 A2.
  R2 server-restart  restore_layout true; D1's and D8's drops, then the window and the session server stopped, and a
                   new window started (a new server, restoring the layout): within 15 s headers B, C, A and rows B2 B3
                   B1 C1 A1 A2, and the server in that order.
  R5 crash         R1's headers B, C, A, then the window's process killed (SIGKILL, as a crash: it closes nothing
                   itself): within 13 s (the 10 s grace after the server sees the hangup, and 3 s) the server's
                   windows_list has that window's group closed; then a new window started on the same socket: within
                   10 s headers B, C, A and rows B1 B2 B3 C1 A1 A2.
  R3 outside       the owner API's v3 workspace_set moving C1's group to the front: within 1 s headers C, A, B.
  R4 empty-project a project with no tab draws no header, and Other is last: restore_layout true; D1's and D8's drops;
                   then the window and the server stopped, .bashrc ending in `cd ~/plain` (every restored shell starts
                   in its saved folder and then leaves for ~/plain, outside any repository), and a new window started
                   (a new server): once all six rows are drawn with group Other (15 s at most), 1 s later the headers
                   are exactly [Other].
  L2 escaped       B2's shell moved to ~/B/<"b" + ESC + BEL + U+202E + "-two"> and its name cleared, so the tab goes
                   by that folder's name (tab_rename itself saves no such characters, docs/agent-api.md): its row's
                   text holds exactly 3 U+FFFD and no character below U+0020; dragged onto B3's lower half: B2's row is now after B3's; side-drag's text during
                   the drag holds exactly 3 U+FFFD and no character below U+0020.
  L3 edge-scroll   38 more tabs in B (opened, moved and named through the owner API, B4 to B41), the list scrolled to
                   its end: B41 dragged and held within 12 px of the list's top edge (landmark side-tabs-list, the
                   list's visible box below the Filter field): within 8 s of scroll steps (a step is 30 ms and one
                   frame, so within 266 frames, however long each takes) B1's row is drawn clear of the 24 px
                   edge zone (over a row inside it the pointer would scroll on);
                   then moved 120 px below the edge (the scroll stops), and, once the drop line stands at B1's top,
                   released on B1's upper half: B41 is the first row of B.

## Planted faults (BOLTTY_CONTROL_FAULT in the window), each with the checks it must fail

  drag-crosses-projects  a tab dropped on another project's row moves there                    D6
  drag-esc-ignored       Escape leaves the drag going and the release drops                     D4
  focus-loss-ignored     losing the keyboard leaves the drag going and the release drops        D5
  drop-line-off-by-one   the line drawn one row below where the drop lands                      D3 D10
  order-not-kept         a drop changes only the window's copy, never the server's order        D1 R1 R2
  header-drops-inside    a header can land inside another project's rows                       D10
  folds-lost-on-move     moving a project opens it                                              D11
  drag-shows-tab         a drag shows the dragged tab                                           D1
  other-draggable        Other's header can be dragged                                          O1
  filter-ignored         tabs move while the filter holds text                                  F1
  key-crosses-projects   Ctrl+Shift+PageDown past a project's last tab moves it into the next  K1
  pane-key-to-program    from a pane the keys go to the program and move nothing                K3
  top-tabs-key-eaten     with top tabs the keys are taken from the program                     K4
  no-edge-scroll         the list does not scroll at its edge during a drag                     L3
  empty-project-shown    a project whose tabs all left it keeps its header                      R4
  signal-keeps-window-open  a window ended by a signal (SIGTERM) leaves without closing its group  R1 R2 R4
  wait-hangup-unseen     the server sees a window's hangup only when its long wait ends          R5

Prints "PASS <check>" or "FAIL <check>: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import base64
import os
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
sys.path.insert(0, str(REPO / "scripts"))
import cursor_shape
from chrome_harness import Fail, RealWindow, private_folder
from side_window import SideWindow, edge_scroll, make_repo, steady

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg(
        "--app",
        os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")),
    )
).resolve()
FAULT = arg("--fault")
ONLY = {n.strip() for n in (arg("--only") or "").split(",") if n.strip()}
KEEP = "--keep" in ARGS

CHECKS = (
    "D1", "D1@1.5", "D2", "D3", "D3@1.5", "D4", "D5", "D6", "D7", "D8", "D9", "D10", "D11", "D12",
    "O1", "F1", "F2", "G1", "K1", "K2", "K3", "K4", "K5", "N1", "N2", "R1", "R2", "R3", "R4", "R5", "L2", "L3",
)  # fmt: skip
FAULTS = {
    "drag-crosses-projects": {"D6"},
    "drag-esc-ignored": {"D4"},
    "focus-loss-ignored": {"D5"},
    "drop-line-off-by-one": {"D3", "D3@1.5", "D10"},
    "order-not-kept": {"D1", "D1@1.5", "R1", "R2"},
    "header-drops-inside": {"D10"},
    "folds-lost-on-move": {"D11"},
    "drag-shows-tab": {"D1", "D1@1.5"},
    "other-draggable": {"O1"},
    "filter-ignored": {"F1"},
    "key-crosses-projects": {"K1"},
    "pane-key-to-program": {"K3"},
    "top-tabs-key-eaten": {"K4"},
    "no-edge-scroll": {"L3"},
    "empty-project-shown": {"R4"},
    "signal-keeps-window-open": {"R1", "R2", "R4"},
    "wait-hangup-unseen": {"R5"},
}
CRASH_CLOSED_S = 13
START = ["A1", "A2", "B1", "B2", "B3", "C1"]
PROJECTS = {"A": ["A1", "A2"], "B": ["B1", "B2", "B3"], "C": ["C1"]}
DOWN, UP = "ctrl+shift+Next", "ctrl+shift+Prior"
STEP_PX, STEP_PAUSE = 4, 0.01
SETTLE = 1.0
NEAR_CARD = 48
EDGE = 12
# The window scrolls the list while the pointer is this close to its top or bottom edge.
SCROLL_ZONE = 24
# A folder inside B whose name holds ESC, BEL and U+202E: tab_rename saves names without such characters
# (docs/agent-api.md), so the untrusted text comes in as a tab's automatic title, its folder's name.
UNTRUSTED = "b\x1b\x07\u202e-two"
ABSENT = [0, 0, 0, 0]
results: dict[str, bool] = {}


def report(check: str, wrong: list[str], note: str = "") -> None:
    results[check] = not wrong
    if wrong:
        print(f"FAIL {check}: {'; '.join(wrong[:6])}", flush=True)
    else:
        print(f"PASS {check}{': ' + note if note else ''}", flush=True)


def stopped(error: BaseException) -> str:
    frame = (
        traceback.extract_tb(error.__traceback__)[-1] if error.__traceback__ else None
    )
    return f"stopped: {error!r}" + (
        f" at {Path(frame.filename).name}:{frame.lineno}" if frame else ""
    )


def wait(test: Callable[[], object], seconds: float, step: float = 0.1) -> object:
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def settings(**changes: object) -> dict:
    base = {
        "tab_style": "vertical",
        "tab_groups": "project",
        "side_tab_lines": "graph",
        "tools_panel": "off",
        "command_input": "classic",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        "theme": "dark",
    }
    base.update(changes)
    return base


# ---------------------------------------------------------------- the window


class DragWindow(SideWindow):
    """A SideWindow with the fixture's repositories, at `scale`."""

    def __init__(self, work: Path, config: dict, scale: float = 1.0) -> None:
        self.pointer: cursor_shape.Pointer | None = None
        if scale == 1:
            super().__init__(work, APP, config, fault=FAULT, keep=KEEP)
        else:
            self.extra_env = {"GPUI_X11_SCALE_FACTOR": f"{scale:g}"}
            self.args, self.ask_ai, self.config_file, self.screen_size = (
                [],
                False,
                None,
                None,
            )
            RealWindow.__init__(self, scale, work, APP, config, FAULT, KEEP)
        self.pointer = cursor_shape.Pointer(self.env["DISPLAY"], SHAPES)

    def _start(self) -> None:
        home = self.work / "home"
        for name in ("A", "B", "C", "D"):
            make_repo(home / name, "main")
        (home / "plain").mkdir(exist_ok=True)
        (home / "B" / UNTRUSTED).mkdir(exist_ok=True)
        (home / "untrusted.txt").write_text(
            str(home / "B" / UNTRUSTED), encoding="utf-8"
        )
        # The harness's .bashrc ends in `cd ~/HIH`, which would move every restored shell out of its project after a
        # server restart (R2); the fixture moves each shell with its own cd instead.
        rc = home / ".bashrc"
        rc.write_text(
            rc.read_text(encoding="utf-8").replace("cd ~/HIH\n", ""), encoding="utf-8"
        )
        super()._start()

    def close(self) -> None:
        if self.pointer is not None:
            self.pointer.close()
            self.pointer = None
        super().close()

    # -------- reading

    def drawn(self, name: str) -> list[dict]:
        lines = self.landmark_lines(name)
        found = [
            line for line in lines.values() if line.get("box") not in (None, ABSENT)
        ]
        return sorted(found, key=lambda line: (line["box"][1], line["box"][0]))

    def rows(self) -> list[str]:  # type: ignore[override]
        return [line.get("text", "") for line in self.drawn("side-tab-row")]

    def row(self, name: str) -> dict:
        found = next(
            (line for line in self.drawn("side-tab-row") if line.get("text") == name),
            None,
        )
        if found is None:
            raise Fail(f"no drawn row {name!r}; rows {self.rows()}")
        return found

    def headers(self) -> list[str]:
        return [line.get("project", "") for line in self.drawn("side-tab-group")]

    def header(self, project: str) -> dict:
        found = next(
            (
                line
                for line in self.drawn("side-tab-group")
                if line.get("project") == project
            ),
            None,
        )
        if found is None:
            raise Fail(f"no drawn header {project!r}; headers {self.headers()}")
        return found

    def server_order(self) -> list[str]:
        return [g.get("name") or "" for g in self.workspace()["groups"]]

    def active_name(self) -> str:
        space = self.workspace()
        return space["groups"][space["active"]].get("name") or ""

    def line(self) -> list[int] | None:
        found = self.drawn("side-drop-line")
        return found[0]["box"] if found else None

    def drag_info(self) -> dict | None:
        found = self.drawn("side-drag")
        return found[0] if found else None

    def state(self) -> tuple[list[str], list[str], list[str]]:
        return self.rows(), self.headers(), self.server_order()

    # -------- the pointer

    def to(self, x: float, y: float) -> None:
        self.x("mousemove", "--window", self.wid, str(int(x)), str(int(y)))

    def press(self, box: list[int]) -> tuple[float, float]:
        x, y = box[0] + box[2] / 2, box[1] + box[3] / 2
        self.to(x, y)
        time.sleep(0.15)
        self.x("mousedown", "1")
        time.sleep(0.05)
        return x, y

    def glide(
        self, start: tuple[float, float], end: tuple[float, float]
    ) -> tuple[float, float]:
        """Moves from start to end in steps of 4 px, 10 ms apart."""
        (x0, y0), (x1, y1) = start, end
        steps = max(1, int(max(abs(x1 - x0), abs(y1 - y0)) / STEP_PX))
        for i in range(1, steps + 1):
            self.to(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps)
            time.sleep(STEP_PAUSE)
        time.sleep(0.3)
        return end

    def release(self) -> None:
        self.x("mouseup", "1")
        time.sleep(0.2)

    def drag(self, box: list[int], target: tuple[float, float]) -> tuple[float, float]:
        """Presses in the middle of box and glides to target, the button held; returns where the pointer is."""
        return self.glide(self.press(box), target)

    # -------- the keyboard and the API

    def name_tab(self, index: int, name: str) -> None:
        pane = self.pane_of(index)
        self.owner.call(3, "tab_rename", tab_id=pane, name=name)

    def type_in(self, index: int, text: str) -> None:
        self.owner.call(
            3,
            "input",
            tab_id=self.pane_of(index),
            data=base64.b64encode(text.encode()).decode(),
        )

    def cd(self, index: int, folder: str) -> None:
        self.type_in(index, f"cd ~/{folder}\n")
        pane = self.pane_of(index)
        if not wait(lambda: self.cwd(pane).endswith("/" + folder), 10):
            raise Fail(f"tab {index} did not reach ~/{folder}")

    def open_tab(self, folder: str, name: str) -> None:
        count = len(self.workspace()["groups"])
        self.focus_window()
        self.key("ctrl+shift+t")
        if not wait(lambda: len(self.workspace()["groups"]) > count, 10):
            raise Fail("Ctrl+Shift+T opened no tab")
        index = next(
            i for i, g in enumerate(self.workspace()["groups"]) if not g.get("name")
        )
        self.cd(index, folder)
        self.name_tab(index, name)

    def index_of(self, name: str) -> int:
        return next(
            i for i, g in enumerate(self.workspace()["groups"]) if g.get("name") == name
        )

    def side_control(self, label: str) -> dict | None:
        return next(
            (
                c
                for c in self.controls()
                if c.get("group") == "side-tabs" and c.get("label") == label
            ),
            None,
        )

    def shape(self) -> str:
        if self.pointer is None:
            raise Fail("no pointer reader")
        return self.pointer.shape()


def build_fixture(win: DragWindow, grouped: bool = True) -> None:
    """S0: the six tabs of the docstring, named, in order (without headers when tab_groups is none)."""
    win.cd(0, "A")
    win.name_tab(0, "A1")
    for folder, name in (
        ("A", "A2"),
        ("B", "B1"),
        ("B", "B2"),
        ("B", "B3"),
        ("C", "C1"),
    ):
        win.open_tab(folder, name)
    heads = ["A", "B", "C"] if grouped else []
    if grouped:
        # Projects other than the shown tab's start folded (Y79); a click on a header opens it in place.
        wait(lambda: win.headers() == heads, 10)
        for project in heads:
            if win.header(project).get("folded"):
                win.click_box(win.header(project)["box"])
                win.away()
                if not wait(lambda p=project: win.header(p).get("folded") is False, 2):
                    raise Fail(f"setup: {project} did not open")
    ok = wait(
        lambda: (
            win.rows() == START
            and win.headers() == heads
            and win.server_order() == START
        ),
        20,
    )
    if not ok:
        raise Fail(
            f"setup: rows {win.rows()}, headers {win.headers()}, server {win.server_order()}"
        )
    win.focus_window()
    win.away()
    time.sleep(0.5)


def unchanged(win: DragWindow, before: tuple) -> list[str]:
    time.sleep(SETTLE)
    now = win.state()
    return (
        []
        if now == before
        else [
            f"changed: rows {now[0]}, headers {now[1]}, server {now[2]} (were {before})"
        ]
    )


def lower_half(box: list[int]) -> tuple[float, float]:
    return box[0] + box[2] / 2, box[1] + box[3] * 0.75


def upper_half(box: list[int]) -> tuple[float, float]:
    return box[0] + box[2] / 2, box[1] + box[3] * 0.25


def middle(box: list[int]) -> tuple[float, float]:
    return box[0] + box[2] / 2, box[1] + box[3] / 2


def bottom(box: list[int]) -> int:
    return box[1] + box[3]


# ---------------------------------------------------------------- checks


def d1(win: DragWindow) -> list[str]:
    shown = win.active_name()
    win.drag(win.row("B1")["box"], lower_half(win.row("B3")["box"]))
    win.release()
    want = ["A1", "A2", "B2", "B3", "B1", "C1"]
    wrong = []
    if not wait(lambda: win.rows() == want, 1):
        wrong.append(f"rows {win.rows()}, want {want}")
    if win.server_order() != want:
        wrong.append(f"the server {win.server_order()}, want {want}")
    if win.active_name() != shown:
        wrong.append(f"the shown tab is {win.active_name()}, was {shown}")
    return wrong


def d2(win: DragWindow) -> list[str]:
    win.drag(win.row("B3")["box"], upper_half(win.row("B1")["box"]))
    win.release()
    want = ["A1", "A2", "B3", "B1", "B2", "C1"]
    return (
        []
        if wait(lambda: win.rows() == want, 1)
        else [f"rows {win.rows()}, want {want}"]
    )


def line_at(win: DragWindow, edge: int, row: dict, label: str) -> list[str]:
    box = win.line()
    if box is None:
        return [f"{label}: no side-drop-line"]
    height = round(2 * win.scale)
    wrong = []
    if len(win.drawn("side-drop-line")) != 1:
        wrong.append(f"{label}: {len(win.drawn('side-drop-line'))} drop lines")
    if box[3] != height:
        wrong.append(f"{label}: the line is {box[3]} px high, want {height}")
    if abs(box[1] - (edge - height / 2)) > 1:
        wrong.append(
            f"{label}: the line's top {box[1]}, want {edge - height / 2:g} within 1"
        )
    if abs(box[0] - row["box"][0]) > 1 or abs(box[2] - row["box"][2]) > 1:
        wrong.append(
            f"{label}: the line spans x {box[0]} width {box[2]}, the row x {row['box'][0]} width {row['box'][2]}"
        )
    return wrong


def d3(win: DragWindow) -> list[str]:
    b3, b2 = win.row("B3"), win.row("B2")
    win.drag(win.row("B1")["box"], lower_half(b3["box"]))
    wrong = line_at(win, bottom(b3["box"]), b3, "over B3's lower half")
    if win.scale == 1 and win.line():
        box = win.line()
        image = win.shot("d3")
        r, g, b = (int(v) for v in image[box[1] + box[3] // 2, box[0] + box[2] // 2])
        if not (b >= r + 40 and b >= g + 20):
            wrong.append(f"the line's middle pixel is ({r},{g},{b}), not blue")
    win.glide(lower_half(b3["box"]), upper_half(b2["box"]))
    wrong += line_at(win, b2["box"][1], b2, "over B2's upper half")
    win.release()
    if wait(lambda: win.line() is None, 1) is False or win.line() is not None:
        wrong.append("the line still shows after the release")
    time.sleep(SETTLE)
    # A press moved 3 px is a click.
    start = win.press(win.row("B1")["box"])
    seen = []
    for step in range(1, 4):
        win.to(start[0], start[1] + step)
        time.sleep(0.1)
        seen.append((win.line(), win.drag_info()))
    win.release()
    if any(line or info for line, info in seen):
        wrong.append(f"a press moved 3 px started a drag: {seen}")
    if not wait(lambda: win.active_name() == "B1", 1):
        wrong.append(f"the 3 px click did not show B1 (shown {win.active_name()})")
    return wrong


def d4(win: DragWindow, cancel: Callable[[DragWindow], None], label: str) -> list[str]:
    before, shown = win.state(), win.active_name()
    win.drag(win.row("B1")["box"], lower_half(win.row("B3")["box"]))
    wrong = [] if win.line() else ["no line before the cancel"]
    cancel(win)
    if not wait(lambda: win.line() is None and win.drag_info() is None, 0.5):
        wrong.append(f"0.5 s after {label} the line or side-drag still shows")
    win.release()
    wrong += unchanged(win, before)
    if win.active_name() != shown:
        wrong.append(f"the release showed {win.active_name()} (was {shown})")
    return wrong


def d6(win: DragWindow) -> list[str]:
    before = win.state()
    field = next(
        (
            c
            for c in win.controls()
            if c.get("kind") == "field" and c.get("label") == "Filter tabs"
        ),
        None,
    )
    targets = [
        ("B2's row", middle(win.row("B2")["box"])),
        ("C's header", middle(win.header("C")["box"])),
        (
            "the empty list",
            (middle(win.row("C1")["box"])[0], bottom(win.row("C1")["box"]) + 40),
        ),
    ]
    if field:
        targets.append(("the filter", middle(field["box"])))
    else:
        targets.append(("the filter", (0.0, 0.0)))
    wrong = [] if field else ['no "Filter tabs" field']
    at = win.press(win.row("A1")["box"])
    for label, point in targets:
        if point == (0.0, 0.0):
            continue
        at = win.glide(at, point)
        info = win.drag_info()
        if win.line():
            wrong.append(f"over {label}: a drop line")
        if not info or info.get("allowed") is not False:
            wrong.append(f"over {label}: side-drag {info}, want allowed false")
        shape = win.shape()
        if shape != "OperationNotAllowed":
            wrong.append(f"over {label}: the pointer is {shape}")
    win.glide(at, middle(win.row("B2")["box"]))
    win.release()
    return wrong + unchanged(win, before)


def d7(win: DragWindow) -> list[str]:
    wrong = []
    for name in ("B2", "C1"):
        before = win.state()
        box = win.row(name)["box"]
        start = win.press(box)
        win.glide(start, (start[0], start[1] - 8))
        win.glide((start[0], start[1] - 8), middle(box))
        info = win.drag_info()
        if win.line():
            wrong.append(f"{name} over its own row: a drop line")
        if not info or info.get("allowed") is not False:
            wrong.append(
                f"{name} over its own row: side-drag {info}, want allowed false"
            )
        win.release()
        wrong += unchanged(win, before)
    return wrong


def header_down(win: DragWindow) -> None:
    win.drag(win.header("A")["box"], lower_half(win.row("C1")["box"]))
    win.release()


def d8(win: DragWindow) -> list[str]:
    header_down(win)
    want_rows, want_heads = ["B1", "B2", "B3", "C1", "A1", "A2"], ["B", "C", "A"]
    wrong = []
    if not wait(lambda: win.headers() == want_heads and win.rows() == want_rows, 1):
        wrong.append(f"headers {win.headers()}, rows {win.rows()}")
    if win.server_order() != want_rows:
        wrong.append(f"the server {win.server_order()}")
    return wrong


def d9(win: DragWindow) -> list[str]:
    win.drag(win.header("C")["box"], upper_half(win.header("A")["box"]))
    win.release()
    want = ["C1", "A1", "A2", "B1", "B2", "B3"]
    ok = wait(lambda: win.headers() == ["C", "A", "B"] and win.rows() == want, 1)
    return [] if ok else [f"headers {win.headers()}, rows {win.rows()}"]


def d10(win: DragWindow) -> list[str]:
    b3, c = win.row("B3"), win.header("C")
    height = round(2 * win.scale)
    gaps = [bottom(b3["box"]) - height / 2, c["box"][1] - height / 2]
    wrong = []
    at = win.press(win.header("A")["box"])
    for name in ("B2", "B3"):
        at = win.glide(at, lower_half(win.row(name)["box"]))
        box = win.line()
        if box is None:
            wrong.append(f"over {name}'s lower half: no drop line")
        elif not any(abs(box[1] - gap) <= 1 for gap in gaps):
            wrong.append(
                f"over {name}'s lower half: the line's top {box[1]}, not at the gap between B and C {gaps}"
            )
    win.key("Escape")
    win.release()
    return wrong


def click_header(win: DragWindow, project: str) -> None:
    win.click_box(win.header(project)["box"])
    win.away()


def d11(win: DragWindow) -> list[str]:
    for project in ("B", "A"):
        click_header(win, project)
        if not wait(lambda p=project: win.header(p).get("folded") is True, 2):
            raise Fail(f"setup: {project} did not fold")
    target = win.header("C")["box"]
    c_rows = win.drawn("side-tab-row")
    if c_rows:
        target = max((line["box"] for line in c_rows), key=lambda b: b[1])
    win.drag(win.header("A")["box"], lower_half(target))
    win.release()
    wrong = []
    if not wait(lambda: win.headers() == ["B", "C", "A"], 1):
        wrong.append(f"headers {win.headers()}")
    folds = {p: win.header(p).get("folded") for p in ("A", "B", "C")}
    if folds != {"A": True, "B": True, "C": False}:
        wrong.append(f"folded {folds}")
    if win.server_order() != ["B1", "B2", "B3", "C1", "A1", "A2"]:
        wrong.append(f"the server {win.server_order()}")
    return wrong


def d12(win: DragWindow) -> list[str]:
    at = win.drag(win.row("B1")["box"], lower_half(win.row("B3")["box"]))
    wrong = []
    moving = [
        line.get("text") for line in win.drawn("side-tab-row") if line.get("moving")
    ]
    if moving != ["B1"]:
        wrong.append(f"rows marked moving {moving}, want ['B1']")
    info = win.drag_info()
    if not info or (info.get("kind"), info.get("text"), info.get("allowed")) != (
        "tab",
        "B1",
        True,
    ):
        wrong.append(f"side-drag {info}")
    elif info.get("box"):
        x, y, w, h = info["box"]
        far = max(x - at[0], at[0] - (x + w), y - at[1], at[1] - (y + h), 0)
        if far > NEAR_CARD:
            wrong.append(f"the card {info['box']} is {far:g} px from the pointer {at}")
    shape = win.shape()
    if shape != "ClosedHand":
        wrong.append(f"the pointer during the drag is {shape}")
    win.release()
    time.sleep(SETTLE)
    if win.drag_info() or any(line.get("moving") for line in win.drawn("side-tab-row")):
        wrong.append("side-drag or a moving row after the release")
    win.to(*middle(win.row("A1")["box"]))
    time.sleep(0.3)
    shape = win.shape()
    if shape != "PointingHand":
        wrong.append(f"the pointer over a row after the release is {shape}")
    return wrong


def o1(win: DragWindow) -> list[str]:
    win.open_tab("plain", "O1")
    if not wait(
        lambda: win.headers() == ["A", "B", "C", "Other"] and "O1" in win.rows(), 5
    ):
        raise Fail(f"setup: headers {win.headers()}, rows {win.rows()}")
    before = win.state()
    wrong = []
    start = win.press(win.header("Other")["box"])
    win.glide(start, (start[0], start[1] - 40))
    if win.drag_info():
        wrong.append(f"Other's header started a drag: {win.drag_info()}")
    win.release()
    wrong += unchanged(win, before)
    below = (middle(win.row("O1")["box"])[0], bottom(win.row("O1")["box"]) + 40)
    win.drag(win.header("A")["box"], below)
    if win.line():
        wrong.append(f"a drop line below Other: {win.line()}")
    win.release()
    return wrong + unchanged(win, before)


def filter_field(win: DragWindow) -> dict:
    field = next(
        (
            c
            for c in win.controls()
            if c.get("kind") == "field" and c.get("label") == "Filter tabs"
        ),
        None,
    )
    if field is None:
        raise Fail('no "Filter tabs" field')
    return field


def f1(win: DragWindow) -> list[str]:
    before = win.state()
    win.click_box(filter_field(win)["box"])
    win.type("B")
    time.sleep(0.5)
    wrong = []
    at = win.press(win.row("B1")["box"])
    target = lower_half(win.row("B3")["box"])
    seen = False
    for point in (target,):
        at = win.glide(at, point)
        seen = seen or bool(win.drag_info())
    win.release()
    if seen:
        wrong.append("a drag started while the filter holds text")
    win.click_box(filter_field(win)["box"])
    win.key("Escape")
    wrong += unchanged(win, before)
    win.click_box(filter_field(win)["box"])
    win.type("B")
    time.sleep(0.5)
    win.click_box(win.row("B1")["box"])
    win.key(DOWN)
    time.sleep(0.5)
    win.click_box(filter_field(win)["box"])
    win.key("Escape")
    now = unchanged(win, before)
    if now:
        wrong.append("the key moved a tab while the filter held text: " + now[0])
    return wrong


def f2(win: DragWindow) -> list[str]:
    click_header(win, "B")
    if not wait(lambda: win.header("B").get("folded") is True, 2):
        raise Fail("setup: B did not fold")
    win.type_in(win.index_of("B2"), "printf '\\a'\n")
    if not wait(lambda: "B2" in win.rows(), 5):
        raise Fail(f"setup: B2's row does not show after the bell; rows {win.rows()}")
    before = win.state()
    wrong = []
    for target in (
        middle(win.row("A1")["box"]),
        (middle(win.row("C1")["box"])[0], bottom(win.row("C1")["box"]) + 30),
    ):
        win.drag(win.row("B2")["box"], target)
        if win.drag_info():
            wrong.append(
                f"a folded project's shown row started a drag: {win.drag_info()}"
            )
        win.release()
    return wrong + unchanged(win, before)


def g1(win: DragWindow) -> list[str]:
    win.drag(win.row("C1")["box"], upper_half(win.row("A1")["box"]))
    win.release()
    want = ["C1", "A1", "A2", "B1", "B2", "B3"]
    wrong = []
    if not wait(lambda: win.rows() == want, 1):
        wrong.append(f"rows {win.rows()}")
    if win.server_order() != want:
        wrong.append(f"the server {win.server_order()}")
    return wrong


def press_keys(win: DragWindow, key: str, times: int) -> None:
    for _ in range(times):
        win.key(key)
        time.sleep(0.3)


def k1(win: DragWindow) -> list[str]:
    win.click_box(win.row("B1")["box"])
    win.away()
    wrong = []
    steps = [
        (DOWN, 2, ["A1", "A2", "B2", "B3", "B1", "C1"]),
        (DOWN, 1, ["A1", "A2", "B2", "B3", "B1", "C1"]),
        (UP, 3, START),
        (UP, 1, START),
    ]
    for key, times, want in steps:
        press_keys(win, key, times)
        if not wait(lambda w=want: win.rows() == w, 1):
            wrong.append(f"after {key} x{times}: rows {win.rows()}, want {want}")
            break
        # The list groups by project, so a tab moved past its project's end still shows under it; the server's order
        # tells whether it moved into the next project.
        if win.server_order() != want:
            wrong.append(
                f"after {key} x{times}: the server {win.server_order()}, want {want}"
            )
            break
    return wrong


def k2(win: DragWindow) -> list[str]:
    win.click_box(win.row("A1")["box"])
    win.away()
    win.key("Up")
    if not wait(lambda: (win.side_control("A") or {}).get("state") == "focus", 1):
        return [f"Up from A1's row: A's header control is {win.side_control('A')}"]
    wrong = []
    for key, want in (
        (DOWN, ["B", "A", "C"]),
        (UP, ["A", "B", "C"]),
        (UP, ["A", "B", "C"]),
    ):
        win.key(key)
        if not wait(lambda w=want: win.headers() == w, 1) or (
            time.sleep(0.5) or win.headers() != want
        ):
            wrong.append(f"after {key}: headers {win.headers()}, want {want}")
            return wrong
    for key, want in (("Return", True), ("space", False)):
        win.key(key)
        if not wait(lambda w=want: win.header("A").get("folded") is w, 1):
            wrong.append(
                f"{key} on A's header: folded {win.header('A').get('folded')}, want {want}"
            )
    return wrong


def pane_point(win: DragWindow) -> tuple[float, float]:
    box = win.landmark_box("pane-text") or [int(0.6 * win.pw), int(0.4 * win.ph), 0, 0]
    return box[0] + max(box[2], 2) / 2, box[1] + max(box[3], 2) / 2


def k3(win: DragWindow) -> list[str]:
    index = win.index_of("B2")
    win.key(f"ctrl+{index + 1}")
    if not wait(lambda: win.active_name() == "B2", 2):
        raise Fail("setup: B2 not shown")
    win.type_in(index, "cat -v\n")
    time.sleep(1)
    win.to(*pane_point(win))
    win.x("click", "1")
    time.sleep(0.3)
    win.key(DOWN)
    want = ["A1", "A2", "B1", "B3", "B2", "C1"]
    wrong = []
    if not wait(lambda: win.rows() == want, 1):
        wrong.append(f"rows {win.rows()}, want {want}")
    time.sleep(1)
    text = win.pane_text(win.pane_of(win.index_of("B2")))
    if "[5;6~" in text or "[6;6~" in text:
        wrong.append("the program got the key")
    win.key("ctrl+c")
    return wrong


def k4(win: DragWindow) -> list[str]:
    before = win.server_order()
    index = win.workspace()["active"]
    win.type_in(index, "cat -v\n")
    time.sleep(1)
    win.to(*pane_point(win))
    win.x("click", "1")
    time.sleep(0.3)
    win.key(DOWN)
    wrong = []
    if not wait(lambda: "[6;6~" in win.pane_text(win.pane_of(index)), 2):
        wrong.append("the program did not get Ctrl+Shift+PageDown")
    time.sleep(SETTLE)
    if win.server_order() != before:
        wrong.append(f"the order changed to {win.server_order()}")
    win.key("ctrl+c")
    return wrong


def palette_rows(win: DragWindow) -> list[dict]:
    line = win.screen("palette") or {}
    return [c for c in line.get("controls", []) if c.get("kind") == "palette-row"]


def k5(win: DragWindow) -> list[str]:
    win.key(f"ctrl+{win.index_of('B1') + 1}")
    if not wait(lambda: win.active_name() == "B1", 2):
        raise Fail("setup: B1 not shown")
    win.focus_window()
    win.key("ctrl+shift+p")
    if not wait(lambda: win.screen("palette"), 3):
        raise Fail("setup: no palette")
    win.type("move")
    labels = ["Move tab up", "Move tab down", "Move project up", "Move project down"]
    wait(
        lambda: all(
            any(r.get("label") == lab for r in palette_rows(win)) for lab in labels
        ),
        2,
    )
    rows = {r.get("label"): r for r in palette_rows(win)}
    wrong = [f"no palette row {lab!r}" for lab in labels if lab not in rows]
    for lab, keys in (
        ("Move tab up", "ctrl+shift+pageup"),
        ("Move tab down", "ctrl+shift+pagedown"),
    ):
        got = str((rows.get(lab) or {}).get("keys", "")).replace(" ", "").lower()
        if lab in rows and got != keys:
            wrong.append(f"{lab!r} keys {rows[lab].get('keys')!r}")
    win.type(" tab down")
    if not wait(
        lambda: (
            palette_rows(win) and palette_rows(win)[0].get("label") == "Move tab down"
        ),
        2,
    ):
        wrong.append(
            f"'move tab down' typed: first row {[r.get('label') for r in palette_rows(win)][:3]}"
        )
        win.key("Escape")
        return wrong
    win.key("Return")
    want = ["A1", "A2", "B2", "B1", "B3", "C1"]
    if not wait(lambda: win.rows() == want, 1):
        wrong.append(f"rows {win.rows()}, want {want}")
    return wrong


def n1(win: DragWindow) -> list[str]:
    win.click_box(win.row("B1")["box"])
    win.away()
    press_keys(win, DOWN, 2)
    if not wait(lambda: win.rows() == ["A1", "A2", "B2", "B3", "B1", "C1"], 1):
        raise Fail(f"setup: rows {win.rows()}")
    wrong = []
    for number, name in ((3, "B2"), (5, "B1")):
        win.key(f"ctrl+{number}")
        if not wait(lambda n=name: win.active_name() == n, 1):
            wrong.append(f"Ctrl+{number} shows {win.active_name()}, want {name}")
    return wrong


def n2(win: DragWindow) -> list[str]:
    header_down(win)
    if not wait(lambda: win.headers() == ["B", "C", "A"], 1):
        raise Fail(f"setup: headers {win.headers()}")
    win.open_tab("B", "B4")
    wrong = []
    want = ["B1", "B2", "B3", "B4", "C1", "A1", "A2"]
    if not wait(lambda: win.rows() == want, 2):
        wrong.append(f"rows {win.rows()}, want {want}")
    win.open_tab("D", "D1")
    if not wait(lambda: win.headers() == ["B", "C", "A", "D"], 2):
        wrong.append(f"headers {win.headers()}, want B C A D")
    return wrong


def reopen(
    win: DragWindow, stop_server: bool, between: Callable[[], None] | None = None, crash: bool = False
) -> None:
    """Closes the window's process (and with stop_server its session server), runs `between` if given, then starts a
    new window on the same socket and folders. With `crash` the process is killed (SIGKILL) instead of terminated."""
    if win.pointer is not None:
        win.pointer.close()
        win.pointer = None
    for process in win.procs:
        if process.poll() is None:
            if crash and process is win.process:
                process.kill()
                process.wait(timeout=10)
                continue
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
    win.procs = []
    # A window refuses to open an existing frame trace, so the new one gets the file fresh. The control record starts
    # fresh too: a new window marks absent only what it drew itself, so the old window's last lines (headers it drew,
    # say) would otherwise still read as drawn.
    (win.work / "frames.csv").unlink(missing_ok=True)
    win.record_path.unlink(missing_ok=True)
    win._parsed, win._offset, win._partial = [], 0, b""
    if stop_server and win.server:
        try:
            os.kill(win.server, 15)
        except OSError:
            pass
        wait(lambda: not Path(f"/proc/{win.server}").exists(), 10)
        wait(lambda: not (win.work / "window.sock").exists(), 5)
    if between is not None:
        between()
    win._start()
    win.pointer = cursor_shape.Pointer(win.env["DISPLAY"], SHAPES)


def r4(win: DragWindow) -> list[str]:
    wrong = []
    # The order of R2's restart: a tab dropped and a project moved while every shell is in its project.
    win.drag(win.row("B1")["box"], lower_half(win.row("B3")["box"]))
    win.release()
    time.sleep(SETTLE)
    header_down(win)
    if not wait(lambda: win.headers() == ["B", "C", "A"], 1):
        raise Fail(f"setup: headers {win.headers()}")

    def into_plain() -> None:
        # Every restored shell starts in its saved folder, then .bashrc moves it to ~/plain, outside any repository.
        rc = win.work / "home/.bashrc"
        rc.write_text(rc.read_text(encoding="utf-8") + "cd ~/plain\n", encoding="utf-8")

    reopen(win, stop_server=True, between=into_plain)
    want = ["B2", "B3", "B1", "C1", "A1", "A2"]
    if not wait(
        lambda: (
            sorted(win.rows()) == sorted(want)
            and all(r.get("group") == "Other" for r in win.drawn("side-tab-row"))
        ),
        15,
    ):
        raise Fail(f"setup: the restored rows {win.rows()} are not all in Other")
    time.sleep(SETTLE)
    if win.headers() != ["Other"]:
        wrong.append(
            f"after the server restart: headers {win.headers()}, want ['Other']"
        )
    return wrong


def r1(win: DragWindow) -> list[str]:
    header_down(win)
    if not wait(lambda: win.headers() == ["B", "C", "A"], 1):
        raise Fail(f"setup: headers {win.headers()}")
    reopen(win, stop_server=False)
    want = ["B1", "B2", "B3", "C1", "A1", "A2"]
    ok = wait(lambda: win.headers() == ["B", "C", "A"] and win.rows() == want, 10)
    return (
        [] if ok else [f"after reattaching: headers {win.headers()}, rows {win.rows()}"]
    )


def r5(win: DragWindow) -> list[str]:
    header_down(win)
    if not wait(lambda: win.headers() == ["B", "C", "A"], 1):
        raise Fail(f"setup: headers {win.headers()}")
    windows = win.owner.call(3, "windows_list")["windows"]
    if len(windows) != 1:
        raise Fail(f"setup: windows {windows}")
    mine = windows[0]["id"]
    wrong = []

    def closed() -> bool:
        listed = win.owner.call(3, "windows_list")["windows"]
        return any(w["id"] == mine and w["state"] == "closed" for w in listed)

    def wait_closed() -> None:
        started = time.monotonic()
        if not wait(closed, CRASH_CLOSED_S):
            listed = win.owner.call(3, "windows_list")["windows"]
            wrong.append(f"{CRASH_CLOSED_S} s after the kill the windows are "
                         f"{[(w['id'], w['state']) for w in listed]}, want {mine} closed")
        else:
            print(f"measured R5: {mine} closed {time.monotonic() - started:.1f} s after the kill", flush=True)

    reopen(win, stop_server=False, between=wait_closed, crash=True)
    want = ["B1", "B2", "B3", "C1", "A1", "A2"]
    if not wait(lambda: win.headers() == ["B", "C", "A"] and win.rows() == want, 10):
        wrong.append(f"after the crash and a new window: headers {win.headers()}, rows {win.rows()}")
    return wrong


def r2(win: DragWindow) -> list[str]:
    win.drag(win.row("B1")["box"], lower_half(win.row("B3")["box"]))
    win.release()
    time.sleep(SETTLE)
    header_down(win)
    time.sleep(SETTLE)
    reopen(win, stop_server=True)
    want = ["B2", "B3", "B1", "C1", "A1", "A2"]
    ok = wait(lambda: win.headers() == ["B", "C", "A"] and win.rows() == want, 15)
    wrong = (
        []
        if ok
        else [f"after the server restart: headers {win.headers()}, rows {win.rows()}"]
    )
    if win.server_order() != want:
        wrong.append(f"the server {win.server_order()}")
    return wrong


def r3(win: DragWindow) -> list[str]:
    space = win.workspace()
    groups = space["groups"]
    c = next(i for i, g in enumerate(groups) if g.get("name") == "C1")
    groups = [groups[c]] + groups[:c] + groups[c + 1 :]
    active = next(
        i
        for i, g in enumerate(groups)
        if g.get("name") == space["groups"][space["active"]].get("name")
    )
    win.owner.call(
        3, "workspace_set", revision=space.get("revision"), groups=groups, active=active
    )
    return (
        []
        if wait(lambda: win.headers() == ["C", "A", "B"], 1)
        else [f"headers {win.headers()}"]
    )


def clean_text(text: str) -> bool:
    return text.count("\ufffd") == 3 and not any(ord(ch) < 0x20 for ch in text)


def l2(win: DragWindow) -> list[str]:
    index = win.index_of("B2")
    win.type_in(index, 'cd "$(cat ~/untrusted.txt)"\n')
    win.owner.call(3, "tab_rename", tab_id=win.pane_of(index), name=None)
    if not wait(lambda: any(clean_text(t) for t in win.rows()), 5):
        return [f"the renamed row's text: {[t for t in win.rows() if t not in START]}"]
    name = next(t for t in win.rows() if clean_text(t))
    wrong = []
    win.drag(win.row(name)["box"], lower_half(win.row("B3")["box"]))
    info = win.drag_info() or {}
    if not clean_text(info.get("text", "")):
        wrong.append(f"side-drag's text {info.get('text')!r}")
    win.release()
    rows = win.rows()
    if not wait(lambda: win.rows().index(name) == win.rows().index("B3") + 1, 1):
        wrong.append(f"rows {rows}")
    return wrong


def l3(win: DragWindow) -> list[str]:
    home = win.work / "home"
    shell = win.owner.call(3, "shell_defaults")["argv"]
    for n in range(4, 42):
        tab = win.owner.call(1, "open_tab", allow_agent=False)["tab_id"]
        win.owner.call(1, "run", tab_id=tab, argv=shell, cwd=str(home / "B"))
        win.owner.call(3, "tab_rename", tab_id=tab, name=f"B{n}")
    if not wait(
        lambda: "B41" in [g.get("name") for g in win.workspace()["groups"]], 20
    ):
        raise Fail("setup: B41 not opened")
    space = win.workspace()
    side = win.drawn("side-tab-row")[0]["box"]
    for _ in range(80):
        win.x(
            "mousemove",
            "--window",
            win.wid,
            str(int(side[0] + side[2] / 2)),
            str(int(win.ph * 0.6)),
        )
        win.x("click", "5")
    if not wait(lambda: "B41" in win.rows(), 5):
        raise Fail(
            f"setup: B41's row not drawn after scrolling; rows {win.rows()[-5:]}"
        )
    shown = win.drawn("side-tabs-list")
    if not shown:
        raise Fail("setup: no side-tabs-list landmark")
    list_top = shown[0]["box"][1]
    at = win.drag(win.row("B41")["box"], (side[0] + side[2] / 2, list_top + EDGE / 2))
    wrong = []

    def places() -> list[tuple[str, int]]:
        return [(line.get("text", ""), line["box"][1]) for line in win.drawn("side-tab-row")]

    # Clear of the edge zone, not only of the edge: a pointer over a row inside the zone would scroll it away again.
    clear = list_top + SCROLL_ZONE
    late = edge_scroll(win, lambda: any(name == "B1" and y >= clear for name, y in places()), places, 8)
    if late:
        wrong.append(f"B1's row was not scrolled into view at the top edge: {late}")
        win.key("Escape")
        win.release()
        return wrong
    # Out of the edge zone, so the scroll stops; B1's row is read once the rows stand still.
    at = win.glide(at, (side[0] + side[2] / 2, list_top + 120))
    steady(places)
    aim = win.glide(at, upper_half(win.row("B1")["box"]))
    # The window has taken in the last move once its drop line stands at B1's top.
    if not wait(lambda: abs((win.line() or [0, -99])[1] - win.row("B1")["box"][1]) <= 2, 10, 0.05):
        wrong.append(
            f"the drop line is not at B1's top: {win.line()}, B1 {win.row('B1')['box']}, list top {list_top}, "
            f"pointer {aim}, drag {win.drag_info()}, rows {places()[:6]}"
        )
    win.release()
    b_rows = [t for t in win.rows() if t.startswith("B")]
    if not wait(lambda: [t for t in win.rows() if t.startswith("B")][:1] == ["B41"], 2):
        wrong.append(f"the first rows of B: {b_rows[:3]}")
    del space
    return wrong


# ---------------------------------------------------------------- running


def run(
    check: str,
    body: Callable[[DragWindow], list[str]],
    config: dict | None = None,
    fixture: bool = True,
) -> None:
    if ONLY and check not in ONLY:
        return
    scale = 1.5 if check.endswith("@1.5") else 1.0
    work = Path(tempfile.mkdtemp(prefix="boltty-drag-"))
    win = None
    try:
        private_folder(work)
        win = DragWindow(work, config or settings(), scale)
        if fixture:
            build_fixture(
                win, grouped=(config or {}).get("tab_groups", "project") != "none"
            )
        report(check, body(win))
    except Fail as error:
        report(
            check, [str(error) if str(error).startswith("setup") else stopped(error)]
        )
    except (
        OSError,
        KeyError,
        IndexError,
        ValueError,
        TypeError,
        StopIteration,
        subprocess.SubprocessError,
    ) as error:
        report(check, [stopped(error)])
    finally:
        if win is not None:
            try:
                win.close()
            except Exception as error:  # noqa: BLE001 - closing must never hide the result
                print(f"note: closing the window: {error!r}", file=sys.stderr)
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


SHAPES: cursor_shape.Shapes


def main() -> int:
    global SHAPES
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    unknown = ONLY - set(CHECKS)
    if unknown:
        print(f"FAIL: unknown checks {sorted(unknown)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no window binary at {APP}")
        return 2
    cursor_shape.pin_theme()
    SHAPES = cursor_shape.Shapes()
    plan: list[tuple[str, Callable[[DragWindow], list[str]], dict | None]] = [
        ("D1", d1, None),
        ("D1@1.5", d1, None),
        ("D2", d2, None),
        ("D3", d3, None),
        ("D3@1.5", d3, None),
        ("D4", lambda w: d4(w, lambda x: x.key("Escape"), "Escape"), None),
        ("D5", lambda w: d4(w, lambda x: x.unfocus(), "losing the keyboard"), None),
        ("D6", d6, None),
        ("D7", d7, None),
        ("D8", d8, None),
        ("D9", d9, None),
        ("D10", d10, None),
        ("D11", d11, None),
        ("D12", d12, None),
        ("O1", o1, None),
        ("F1", f1, None),
        ("F2", f2, None),
        ("G1", g1, settings(tab_groups="none")),
        ("K1", k1, None),
        ("K2", k2, None),
        ("K3", k3, None),
        ("K4", k4, settings(tab_style="horizontal")),
        ("K5", k5, None),
        ("N1", n1, None),
        ("N2", n2, None),
        ("R1", r1, None),
        ("R2", r2, settings(restore_layout=True)),
        ("R3", r3, None),
        ("R4", r4, settings(restore_layout=True)),
        ("R5", r5, None),
        ("L2", l2, None),
        ("L3", l3, None),
    ]
    for check, body, config in plan:
        fixture = check not in ("K4",)
        run(check, body, config, fixture)
    chosen = [c for c in CHECKS if not ONLY or c in ONLY]
    for check in chosen:
        if check not in results:
            report(check, ["not reached"])
    passed = all(results[c] for c in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
