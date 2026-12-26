#!/usr/bin/env python3
"""Gate for reaching side-tab rows that sit out of view in a tall list (12 projects, 70 panes).

Usage: gate_side_reach.py [--app PATH] [--only R1,R2,...] [--fault NAME] [--keep]

Fixture: one 1800 x 900 window, tab_style vertical, tab_groups project, tools panel off, animations off,
cursor blink off, change counts on, holding 58 tabs across 12 small dirty git repositories with 12 split tabs
(70 panes in all) and all 12 project headers unfolded. The unfolded list is roughly 4000 px tall inside a
~775 px side-tabs-list viewport, so most sections sit out of view.

Key named tabs:
  tab 0  (repo01, first tab)  FirstTab00
  tab 8  (repo02, 9th tab)    NinthTab08
  tab 57 (repo12, last tab)   LastTab57

Checks (expected values match 2.6.2):
  R1 tree-landmarks  all 12 headers, 58 tab rows and 24 split-pane rows are present with non-empty boxes in the
                     control record's landmarks and in main-window's side-tabs (70) and side-panes (24) controls.
  R2 arrows          clicking tab 0 and pressing Down reaches LastTab57 (control 7057); L and Shift+L step
                     side_tab_lines and restore it while focused there (changing drawn pixels); pressing Up walks
                     all the way back to repo01's header (control 8600) and Down returns to FirstTab00 (7000).
  R3 ctrl-number     after scrolling to the bottom so FirstTab00 and NinthTab08 are out of view (confirmed by
                     screenshot), Ctrl+9 activates tab 8 and Ctrl+1 activates tab 0, with their rows present in
                     landmarks and checked in controls.
  R4 filter          from the top (LastTab57 out of view), typing LastTab57 in the filter draws only tab 57's row
                     inside side-tabs-list (confirmed by screenshot); Enter activates tab 57, clears the filter,
                     and keeps all 12 headers, 58 rows and tab 57's checked control present.
  R5 f2-rename       (a) walking Down from tab 0 to LastTab57 and pressing F2 opens tab-rename-field with
                     LastTab57 selected, renames tab 57 to Renamed57 and keeps its section drawn;
                     (b) with LastTab57 scrolled into view, F2 opens tab-rename-field inside side-tabs-list
                     (confirmed by screenshot) and renames tab 57 to Visible57, and right-clicking opens
                     context-menu with "Rename tab" while keeping row 57 drawn.
  R6 show-active     from the top (LastTab57 out of view), choosing LastTab57 in the command palette activates
                     tab 57 with row 57 present in landmarks and checked in controls; scrolling to LastTab57 shows
                     its active highlight in the screenshot compared with tab 55 active.
  R7 drag-last       dragging repo01's header to the bottom edge of side-tabs-list auto-scrolls LastTab57 into
                     view within 25 s of scroll steps (a step is 30 ms and one frame, so within 833 frames, however
                     long each takes) while repo01 stays drawn with moving=true; dropping below LastTab57 moves repo01 to the
                     end in landmarks, server workspace order and the bottom screenshot.

Prints one "PASS Rn name" or "FAIL Rn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted fault
(--fault, a boltty built with control-faults): no-edge-scroll fails R7.
"""

from __future__ import annotations

import base64
import json
import os
import resource
import shutil
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

import numpy as np

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Fail, until
from gate_change_counts import committed, drawn, wait
from side_window import SideWindow, edge_scroll, steady

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))).resolve()
ONLY = set((arg("--only") or "").split(",")) - {""}
FAULT = arg("--fault")
KEEP = "--keep" in ARGS

WIN_W, WIN_H = 1800, 900
REPOS = 12
TABS = 58
SPLIT_TABS = {2, 7, 12, 17, 22, 27, 32, 37, 42, 47, 52, 56}
EXPECTED_PANES = 70
EXPECTED_PANE_ROWS = len(SPLIT_TABS) * 2
EXPECTED_SIDE_CONTROLS = REPOS + TABS

FILTER_ID = 6990
FIRST_ROW_ID = 7000
FIRST_HEAD_ID = 8600
LAST_TAB = TABS - 1
LAST_ROW_ID = FIRST_ROW_ID + LAST_TAB

NAMES = {
    "R1": "tree-landmarks",
    "R2": "arrows",
    "R3": "ctrl-number",
    "R4": "filter",
    "R5": "f2-rename",
    "R6": "show-active",
    "R7": "drag-last",
}

RESULTS: list[tuple[str, bool, str]] = []


def check(cid: str, ok: bool, why: str = "") -> None:
    RESULTS.append((cid, ok, why))
    name = NAMES[cid]
    if ok:
        print(f"PASS {cid} {name}", flush=True)
    else:
        print(f"FAIL {cid} {name}: {why}", flush=True)


def leaves(layout: dict[str, Any]) -> list[str]:
    if "Leaf" in layout:
        return [layout["Leaf"]]
    split = layout["Split"]
    return leaves(split["first"]) + leaves(split["second"])


def send_pane(win: SideWindow, pane_id: str, text: str) -> None:
    win.owner.call(3, "input", tab_id=pane_id, data=base64.b64encode(text.encode()).decode())


def make_repos(root: Path, count: int = REPOS) -> list[Path]:
    repos: list[Path] = []
    for i in range(1, count + 1):
        folder = committed(
            root / f"repo{i:02d}",
            {"README.md": f"repo {i}\n", "src/main.rs": "fn main() {}\n"},
        )
        (folder / "notes.txt").write_text("line 1\nline 2\nline 3\n", encoding="utf-8")
        repos.append(folder.resolve())
    return repos


def repo_for_tab(tab_idx: int) -> int:
    if tab_idx < 50:
        return tab_idx // 5
    return 10 + (tab_idx - 50) // 4


def unfold_all_bottom_up(win: SideWindow, want_headers: int, seconds: float = 25.0) -> int:
    deadline = time.monotonic() + seconds
    max_headers = 0
    while time.monotonic() < deadline:
        headers = [line for line in win.landmark_lines("side-tab-group").values() if drawn(line)]
        max_headers = max(max_headers, len(headers))
        folded = [h for h in headers if h.get("folded") is True]
        if folded:
            folded.sort(key=lambda h: h["box"][1], reverse=True)
            win.click_box(folded[0]["box"])
            time.sleep(0.25)
            continue
        if max_headers >= want_headers:
            time.sleep(0.6)
            again = [
                line
                for line in win.landmark_lines("side-tab-group").values()
                if drawn(line) and line.get("folded") is True
            ]
            if not again:
                return len(headers)
        time.sleep(0.2)
    return len([line for line in win.landmark_lines("side-tab-group").values() if drawn(line)])


def side_list_box(win: SideWindow) -> tuple[int, int, int, int]:
    box = win.landmark_box("side-tabs-list")
    if not box or box[2] <= 0 or box[3] <= 0:
        raise Fail(f"side-tabs-list landmark missing or empty: {box}")
    x0, y0, w, h = int(box[0]), int(box[1]), int(box[2]), int(box[3])
    return x0, y0, x0 + w, y0 + h


def grab_box(win: SideWindow, name: str, box: tuple[int, int, int, int]) -> np.ndarray:
    x0, y0, x1, y1 = box
    return np.asarray(win.shot(name))[y0:y1, x0:x1, :3].copy()


def diff_px(a: np.ndarray, b: np.ndarray) -> int:
    if a.shape != b.shape:
        return -1
    return int(np.count_nonzero(np.any(a != b, axis=2)))


def box_in_view(box: list[int] | None, list_box: tuple[int, int, int, int], pad: int = 10) -> bool:
    if not box or box[2] <= 0 or box[3] <= 0:
        return False
    _, y0, _, y1 = list_box
    return box[1] >= y0 - pad and box[1] + box[3] <= y1 + pad


def wheel_list(win: SideWindow, list_box: tuple[int, int, int, int], button: str, notches: int) -> None:
    x0, y0, x1, y1 = list_box
    cx, cy = (x0 + x1) // 2, (y0 + y1) // 2
    win.move(cx, cy)
    win.x("click", "--repeat", str(notches), "--delay", "2", button)
    time.sleep(0.45)


def scroll_to_top(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    for _ in range(5):
        if box_in_view((win.rows_by_tab().get(0) or {}).get("box"), list_box):
            return
        wheel_list(win, list_box, "4", 60)
        if wait(lambda: box_in_view((win.rows_by_tab().get(0) or {}).get("box"), list_box), 1.5, 0.1):
            return
    raise Fail(f"scrolled to top (tab 0 in view): row0={(win.rows_by_tab().get(0) or {}).get('box')}")


def scroll_to_bottom(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    for _ in range(5):
        if box_in_view((win.rows_by_tab().get(LAST_TAB) or {}).get("box"), list_box):
            return
        wheel_list(win, list_box, "5", 60)
        if wait(lambda: box_in_view((win.rows_by_tab().get(LAST_TAB) or {}).get("box"), list_box), 1.5, 0.1):
            return
    raise Fail(f"scrolled to bottom (tab 57 in view): row57={(win.rows_by_tab().get(LAST_TAB) or {}).get('box')}")


def main_controls(win: SideWindow) -> tuple[int | None, list[dict[str, Any]]]:
    scr = win.screen("main-window") or {}
    return scr.get("focus"), list(scr.get("controls", []))


def side_controls(win: SideWindow) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    _, ctrls = main_controls(win)
    st = [c for c in ctrls if c.get("group") == "side-tabs"]
    sp = [c for c in ctrls if c.get("group") == "side-panes"]
    return st, sp


def focused_control(win: SideWindow) -> tuple[int | None, dict[str, Any] | None]:
    fid, ctrls = main_controls(win)
    if fid is None:
        return None, None
    return fid, next((c for c in ctrls if c.get("id") == fid), None)


def latest_screens(win: SideWindow) -> dict[str, dict[str, Any]]:
    found: dict[str, dict[str, Any]] = {}
    for line in win.records():
        if line.get("record") == "screen" and line.get("screen"):
            found[str(line["screen"])] = line
    return found


def menu_items(win: SideWindow) -> list[str]:
    return [
        str(c.get("label"))
        for scr in latest_screens(win).values()
        for c in scr.get("controls", [])
        if c.get("kind") == "menu-item"
    ]


def ensure_tab_active(win: SideWindow, tab_idx: int, key: str) -> bool:
    for _ in range(3):
        win.focus_window()
        win.x("key", key)
        if wait(lambda: win.workspace()["active"] == tab_idx, 2.0, 0.1):
            time.sleep(0.35)
            return True
    return win.workspace()["active"] == tab_idx


def focus_row(win: SideWindow, tab_idx: int, ctrl_id: int) -> bool:
    for _ in range(4):
        row = win.rows_by_tab().get(tab_idx)
        if not row or not drawn(row):
            return False
        was_active = win.workspace()["active"] == tab_idx
        win.focus_window()
        win.click_box(row["box"])
        if not was_active:
            wait(lambda: win.workspace()["active"] == tab_idx, 2.0, 0.05)
            time.sleep(0.4)
            continue
        if wait(lambda: focused_control(win)[0] == ctrl_id, 1.2, 0.05):
            time.sleep(0.2)
            if focused_control(win)[0] == ctrl_id:
                return True
    return focused_control(win)[0] == ctrl_id


def focus_row0(win: SideWindow) -> bool:
    return focus_row(win, 0, FIRST_ROW_ID)


def click_pane(win: SideWindow) -> None:
    pbox = win.landmark_box("pane", 0)
    if pbox and pbox[2] > 0 and pbox[3] > 0:
        win.focus_window()
        win.click_box(pbox)
        time.sleep(0.25)


def step_arrows(win: SideWindow, key: str, target_id: int, steps: int = EXPECTED_SIDE_CONTROLS + 4) -> int | None:
    """Sends a rapid repeat of arrow keys at 12 ms cadence and waits for focus to settle on `target_id`."""
    win.x("key", "--repeat", str(steps), "--delay", "12", key)
    wait(lambda: focused_control(win)[0] == target_id, 4.0, 0.1)
    return focused_control(win)[0]


def config_line_style(win: SideWindow) -> str:
    data = json.loads(win.config_path.read_text(encoding="utf-8"))
    return str(data.get("side_tab_lines") or "graph")


def build_rig(work: Path) -> tuple[SideWindow, list[list[str]]]:
    repos = make_repos(work / "repos", REPOS)
    settings = {
        "tab_style": "vertical",
        "tab_groups": "project",
        "tools_panel": "off",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        "change_counts": True,
    }
    chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = WIN_W, WIN_H
    wdir = work / "reach"
    wdir.mkdir(parents=True, exist_ok=True)
    win = SideWindow(
        wdir,
        APP,
        settings,
        fault=FAULT,
        extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"},
        keep=KEEP,
    )
    until(lambda: win.screen("main-window"), "main-window draws", 30)

    started = time.monotonic()
    win.focus_window()
    pane_count = 1
    for tab_idx in range(1, TABS):
        win.x("key", "ctrl+shift+t")
        until(lambda n=tab_idx + 1: len(win.workspace()["groups"]) >= n, f"tab {tab_idx}", 20)
        pane_count += 1
        if tab_idx in SPLIT_TABS:
            time.sleep(0.05)
            win.x("key", "ctrl+shift+d")
            pane_count += 1
            until(lambda p=pane_count: len(win.panes()) >= p, f"split tab {tab_idx}", 20)
            time.sleep(0.05)

    tab_panes = [leaves(g["layout"]) for g in win.workspace()["groups"]]
    all_panes = [p for ps in tab_panes for p in ps]
    if len(all_panes) != EXPECTED_PANES:
        raise Fail(f"setup: expected {EXPECTED_PANES} panes, got {len(all_panes)}")
    until(lambda: all((win.cwd(p) or "").endswith("/HIH") for p in all_panes), "all 70 shells ready", 45)
    expected_cwd: dict[str, str] = {}
    for tab_idx, ps in enumerate(tab_panes):
        rpath = str(repos[repo_for_tab(tab_idx)])
        for p in ps:
            expected_cwd[p] = rpath
            send_pane(win, p, f"cd {rpath}; clear\n")
    until(lambda: all(win.cwd(p) == expected_cwd[p] for p in all_panes), "all 70 panes in repos", 45)

    win.owner.call(3, "tab_rename", tab_id=tab_panes[0][0], name="FirstTab00")
    win.owner.call(3, "tab_rename", tab_id=tab_panes[8][0], name="NinthTab08")
    win.owner.call(3, "tab_rename", tab_id=tab_panes[LAST_TAB][0], name="LastTab57")

    if not ensure_tab_active(win, 0, "ctrl+1"):
        raise Fail(f"setup: tab 0 active (got {win.workspace()['active']})")
    time.sleep(1.0)
    n_headers = unfold_all_bottom_up(win, REPOS)
    time.sleep(0.8)
    print(
        f"note: 70-pane rig ready in {time.monotonic() - started:.1f} s (drawn_headers={n_headers}/{REPOS})",
        file=sys.stderr,
        flush=True,
    )
    return win, tab_panes


# ---------------------------------------------------------------- checks


def run_r1(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    scroll_to_top(win, list_box)
    groups = win.landmark_lines("side-tab-group")
    rows = win.landmark_lines("side-tab-row")
    panes = win.landmark_lines("side-pane-row")
    st_ctrls, sp_ctrls = side_controls(win)

    drawn_groups = [v for _, v in sorted(groups.items()) if drawn(v)]
    drawn_rows = [v for _, v in sorted(rows.items()) if drawn(v)]
    drawn_panes = [v for _, v in sorted(panes.items()) if drawn(v)]
    want_projects = [f"repo{i:02d}" for i in range(1, REPOS + 1)]
    got_projects = [v.get("project") for v in drawn_groups]

    wrong: list[str] = []
    if len(drawn_groups) != REPOS or got_projects != want_projects:
        wrong.append(f"drawn side-tab-group {len(drawn_groups)}/{REPOS} ({got_projects})")
    if len(drawn_rows) != TABS:
        wrong.append(f"drawn side-tab-row {len(drawn_rows)}/{TABS}")
    if len(drawn_panes) != EXPECTED_PANE_ROWS:
        wrong.append(f"drawn side-pane-row {len(drawn_panes)}/{EXPECTED_PANE_ROWS}")
    if len(st_ctrls) != EXPECTED_SIDE_CONTROLS:
        wrong.append(f"side-tabs controls {len(st_ctrls)}/{EXPECTED_SIDE_CONTROLS}")
    else:
        if st_ctrls[0].get("id") != FIRST_HEAD_ID or st_ctrls[0].get("label") != "repo01":
            wrong.append(f"first side-tabs control {st_ctrls[0].get('id')} {st_ctrls[0].get('label')!r}")
        if st_ctrls[-1].get("id") != LAST_ROW_ID or st_ctrls[-1].get("label") != "LastTab57":
            wrong.append(f"last side-tabs control {st_ctrls[-1].get('id')} {st_ctrls[-1].get('label')!r}")
        empty_ctrls = sum(1 for c in st_ctrls if not drawn(c))
        if empty_ctrls:
            wrong.append(f"{empty_ctrls} side-tabs controls have empty boxes")
    if len(sp_ctrls) != EXPECTED_PANE_ROWS:
        wrong.append(f"side-panes controls {len(sp_ctrls)}/{EXPECTED_PANE_ROWS}")
    rby = win.rows_by_tab()
    r57_box = (rby.get(LAST_TAB) or {}).get("box")
    if not drawn(rby.get(LAST_TAB)):
        wrong.append(f"LastTab57 landmark not drawn: {r57_box}")
    elif r57_box[1] <= list_box[3]:
        wrong.append(f"LastTab57 expected below viewport {list_box[3]}, got {r57_box}")
    check("R1", not wrong, "; ".join(wrong))


def run_r2(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    scroll_to_top(win, list_box)
    if not focus_row0(win):
        check("R2", False, f"could not focus tab 0 row (focus={focused_control(win)[0]})")
        return

    step_arrows(win, "Down", LAST_ROW_ID)
    time.sleep(0.2)

    fid, fc = focused_control(win)
    wrong: list[str] = []
    if fid != LAST_ROW_ID or not fc or fc.get("label") != "LastTab57":
        wrong.append(
            f"after Down to end: focus={fid} label={fc.get('label') if fc else None!r}, want {LAST_ROW_ID} 'LastTab57'"
        )
    if not drawn(win.rows_by_tab().get(LAST_TAB)):
        wrong.append("LastTab57 landmark not drawn while focused")

    # L and Shift+L while focused on the bottom row.
    style0 = config_line_style(win)
    shot_before_l = grab_box(win, "r2-before-l", list_box)
    win.x("key", "l")
    time.sleep(0.35)
    style1 = config_line_style(win)
    shot_after_l = grab_box(win, "r2-after-l", list_box)
    win.x("key", "L")
    time.sleep(0.35)
    style2 = config_line_style(win)
    if style1 == style0:
        wrong.append(f"L did not step side_tab_lines from {style0!r}")
    if style2 != style0:
        wrong.append(f"Shift+L did not restore side_tab_lines {style0!r} (got {style2!r})")
    if diff_px(shot_before_l, shot_after_l) <= 0:
        wrong.append("L did not change side-tabs-list pixels")

    # Walk Up all the way back to repo01 header (8600), then Down once to FirstTab00 (7000).
    step_arrows(win, "Up", FIRST_HEAD_ID)
    time.sleep(0.2)
    fid_top, fc_top = focused_control(win)
    if fid_top != FIRST_HEAD_ID or not fc_top or fc_top.get("label") != "repo01":
        wrong.append(
            f"after Up to top: focus={fid_top} label={fc_top.get('label') if fc_top else None!r}, "
            f"want {FIRST_HEAD_ID} 'repo01'"
        )
    win.x("key", "Down")
    time.sleep(0.25)
    fid_t0, fc_t0 = focused_control(win)
    if fid_t0 != FIRST_ROW_ID or not fc_t0 or fc_t0.get("label") != "FirstTab00":
        wrong.append(
            f"after Down from header 0: focus={fid_t0} label={fc_t0.get('label') if fc_t0 else None!r}, "
            f"want {FIRST_ROW_ID} 'FirstTab00'"
        )
    check("R2", not wrong, "; ".join(wrong))


def run_r3(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    scroll_to_top(win, list_box)
    win.away()
    time.sleep(0.2)
    shot_top = grab_box(win, "r3-top", list_box)
    scroll_to_bottom(win, list_box)
    win.away()
    time.sleep(0.2)
    shot_bot = grab_box(win, "r3-bot", list_box)

    wrong: list[str] = []
    if diff_px(shot_top, shot_bot) < 5000:
        wrong.append(f"scrolling to bottom changed too few pixels ({diff_px(shot_top, shot_bot)})")

    win.focus_window()
    win.x("key", "ctrl+9")
    if not wait(lambda: win.workspace()["active"] == 8, 3.0, 0.1):
        wrong.append(f"Ctrl+9 active={win.workspace()['active']}, want 8")
    time.sleep(0.3)
    if not drawn(win.rows_by_tab().get(8)):
        wrong.append(f"after Ctrl+9 row 8 not drawn: {win.rows_by_tab().get(8)}")
    st9, _ = side_controls(win)
    c8 = next((c for c in st9 if c.get("id") == FIRST_ROW_ID + 8), None)
    if not c8 or c8.get("checked") is not True:
        wrong.append(f"after Ctrl+9 control {FIRST_ROW_ID + 8} missing or not checked: {c8}")

    win.x("key", "ctrl+1")
    if not wait(lambda: win.workspace()["active"] == 0, 3.0, 0.1):
        wrong.append(f"Ctrl+1 active={win.workspace()['active']}, want 0")
    time.sleep(0.3)
    if not drawn(win.rows_by_tab().get(0)):
        wrong.append(f"after Ctrl+1 row 0 not drawn: {win.rows_by_tab().get(0)}")
    st1, _ = side_controls(win)
    c0 = next((c for c in st1 if c.get("id") == FIRST_ROW_ID), None)
    if not c0 or c0.get("checked") is not True:
        wrong.append(f"after Ctrl+1 control {FIRST_ROW_ID} missing or not checked: {c0}")

    scroll_to_top(win, list_box)
    check("R3", not wrong, "; ".join(wrong))


def run_r4(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    scroll_to_top(win, list_box)
    win.focus_window()
    win.x("key", "ctrl+1")
    wait(lambda: win.workspace()["active"] == 0, 3.0, 0.1)
    win.away()
    time.sleep(0.2)
    shot_before = grab_box(win, "r4-before", list_box)

    _, ctrls = main_controls(win)
    flt = next((c for c in ctrls if c.get("id") == FILTER_ID), None)
    if not flt or not drawn(flt):
        check("R4", False, f"filter field {FILTER_ID} not drawn")
        return
    win.click_box(flt["box"])
    time.sleep(0.2)
    win.type("LastTab57")

    wrong: list[str] = []
    if not wait(
        lambda: [t for t, v in win.rows_by_tab().items() if drawn(v)] == [LAST_TAB],
        3.0,
        0.1,
    ):
        got = [t for t, v in win.rows_by_tab().items() if drawn(v)]
        wrong.append(f"filter 'LastTab57' drawn tabs {got}, want [{LAST_TAB}]")
    else:
        r57 = win.rows_by_tab()[LAST_TAB]
        if not box_in_view(r57.get("box"), list_box):
            wrong.append(f"filtered LastTab57 not in view: {r57.get('box')} vs {list_box}")
    win.away()
    time.sleep(0.2)
    shot_filtered = grab_box(win, "r4-filtered", list_box)
    if diff_px(shot_before, shot_filtered) < 5000:
        wrong.append(f"filtered screenshot barely changed ({diff_px(shot_before, shot_filtered)} px)")

    win.x("key", "Return")
    if not wait(lambda: win.workspace()["active"] == LAST_TAB, 3.0, 0.1):
        wrong.append(f"after filter Enter active={win.workspace()['active']}, want {LAST_TAB}")
    time.sleep(0.4)
    shot_after = grab_box(win, "r4-after", list_box)
    if diff_px(shot_filtered, shot_after) < 5000:
        wrong.append(f"post-Enter screenshot did not restore list ({diff_px(shot_filtered, shot_after)} px)")
    if not drawn(win.rows_by_tab().get(LAST_TAB)):
        wrong.append("after filter Enter LastTab57 landmark not drawn")
    st, _ = side_controls(win)
    c57 = next((c for c in st if c.get("id") == LAST_ROW_ID), None)
    if not c57 or c57.get("checked") is not True:
        wrong.append(f"after filter Enter control {LAST_ROW_ID} missing or not checked: {c57}")
    drawn_rows = sum(1 for v in win.landmark_lines("side-tab-row").values() if drawn(v))
    if drawn_rows != TABS:
        wrong.append(f"after filter Enter drawn side-tab-row {drawn_rows}/{TABS}")
    check("R4", not wrong, "; ".join(wrong))


def run_r5(win: SideWindow, tab_panes: list[list[str]], list_box: tuple[int, int, int, int]) -> None:
    wrong: list[str] = []

    # (a) F2 after walking Down from tab 0 to out-of-view LastTab57.
    scroll_to_top(win, list_box)
    ensure_tab_active(win, 0, "ctrl+1")
    click_pane(win)
    if not focus_row0(win):
        check("R5", False, f"(a) could not focus tab 0 row (focus={focused_control(win)[0]})")
        return
    step_arrows(win, "Down", LAST_ROW_ID)
    time.sleep(0.2)
    fid_a, _ = focused_control(win)
    if fid_a != LAST_ROW_ID:
        wrong.append(f"(a) Down walk stopped at focus={fid_a}, want {LAST_ROW_ID}")
    win.x("key", "F2")
    if not wait(lambda: drawn(win.landmark_lines("tab-rename-field").get(0)), 2.0, 0.1):
        wrong.append(
            f"(a) F2 on bottom row did not open tab-rename-field "
            f"(focus={focused_control(win)[0]} side={win.landmark_box('side-tabs')} "
            f"notice={(win.landmark_lines('window-notice').get(0) or {}).get('text')!r})"
        )
    else:
        rf = win.landmark_lines("tab-rename-field")[0]
        if rf.get("text") != "LastTab57" or rf.get("selected") is not True:
            wrong.append(f"(a) F2 opened on {rf.get('text')!r} (selected={rf.get('selected')}), want 'LastTab57'")
            win.x("key", "Escape")
            time.sleep(0.2)
        else:
            win.type("Renamed57")
            win.x("key", "Return")
            if not wait(lambda: win.workspace()["groups"][LAST_TAB].get("name") == "Renamed57", 2.0, 0.1):
                wrong.append(f"(a) workspace name {win.workspace()['groups'][LAST_TAB].get('name')!r}, want 'Renamed57'")
            # The server knows the name before the window draws it.
            wait(lambda: (win.rows_by_tab().get(LAST_TAB) or {}).get("text") == "Renamed57", 2.0, 0.1)
            row57 = win.rows_by_tab().get(LAST_TAB) or {}
            if not drawn(row57) or row57.get("text") != "Renamed57":
                wrong.append(f"(a) row 57 after rename: {row57}")
            win.owner.call(3, "tab_rename", tab_id=tab_panes[LAST_TAB][0], name="LastTab57")
            wait(lambda: (win.rows_by_tab().get(LAST_TAB) or {}).get("text") == "LastTab57", 2.0, 0.1)

    # (b) With LastTab57 scrolled into view: visible F2 rename + right-click context menu.
    scroll_to_bottom(win, list_box)
    win.away()
    time.sleep(0.2)
    shot_before_f2 = grab_box(win, "r5-before-f2", list_box)
    r57 = win.rows_by_tab().get(LAST_TAB)
    if not r57 or not box_in_view(r57.get("box"), list_box):
        wrong.append(f"(b) LastTab57 not in view after scroll: {r57}")
    else:
        click_pane(win)
        if not focus_row(win, LAST_TAB, LAST_ROW_ID):
            wrong.append(f"(b) could not focus visible LastTab57 (focus={focused_control(win)[0]})")
        win.x("key", "F2")
        if not wait(lambda: drawn(win.landmark_lines("tab-rename-field").get(0)), 2.0, 0.1):
            wrong.append(
                f"(b) F2 on visible LastTab57 did not open tab-rename-field "
                f"(focus={focused_control(win)[0]} side={win.landmark_box('side-tabs')} "
                f"notice={(win.landmark_lines('window-notice').get(0) or {}).get('text')!r})"
            )
        else:
            rf = win.landmark_lines("tab-rename-field")[0]
            if not box_in_view(rf.get("box"), list_box):
                wrong.append(f"(b) tab-rename-field box not in view: {rf.get('box')}")
            win.away()
            time.sleep(0.2)
            shot_f2 = grab_box(win, "r5-f2-open", list_box)
            if diff_px(shot_before_f2, shot_f2) < 100:
                wrong.append(f"(b) F2 field did not change visible pixels ({diff_px(shot_before_f2, shot_f2)})")
            win.type("Visible57")
            win.x("key", "Return")
            if not wait(lambda: win.workspace()["groups"][LAST_TAB].get("name") == "Visible57", 2.0, 0.1):
                wrong.append(f"(b) workspace name {win.workspace()['groups'][LAST_TAB].get('name')!r}, want 'Visible57'")
            win.owner.call(3, "tab_rename", tab_id=tab_panes[LAST_TAB][0], name="LastTab57")
            wait(lambda: (win.rows_by_tab().get(LAST_TAB) or {}).get("text") == "LastTab57", 2.0, 0.1)

        # Right-click context menu on LastTab57 keeps row 57 drawn.
        r57_box = win.rows_by_tab()[LAST_TAB]["box"]
        cx, cy = int(r57_box[0] + r57_box[2] / 2), int(r57_box[1] + r57_box[3] / 2)
        win.move(cx, cy)
        time.sleep(0.1)
        win.x("click", "3")
        if not wait(lambda: "Rename tab" in menu_items(win), 2.0, 0.1):
            wrong.append(f"(b) right-click on LastTab57 missing 'Rename tab' (items={menu_items(win)})")
        elif not drawn(win.rows_by_tab().get(LAST_TAB)):
            wrong.append("(b) LastTab57 row not drawn while context-menu open")
        win.x("key", "Escape")
        time.sleep(0.3)

    check("R5", not wrong, "; ".join(wrong))


def run_r6(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    scroll_to_top(win, list_box)
    win.focus_window()
    win.x("key", "ctrl+1")
    wait(lambda: win.workspace()["active"] == 0, 3.0, 0.1)

    # Open palette and jump to out-of-view LastTab57.
    win.x("key", "ctrl+shift+p")
    time.sleep(0.35)
    win.type("LastTab57")
    time.sleep(0.3)
    win.x("key", "Return")

    wrong: list[str] = []
    if not wait(lambda: win.workspace()["active"] == LAST_TAB, 3.0, 0.1):
        wrong.append(f"palette Go to LastTab57 active={win.workspace()['active']}, want {LAST_TAB}")
    time.sleep(0.4)
    if not drawn(win.rows_by_tab().get(LAST_TAB)):
        wrong.append(f"active LastTab57 landmark not drawn: {win.rows_by_tab().get(LAST_TAB)}")
    st, _ = side_controls(win)
    c57 = next((c for c in st if c.get("id") == LAST_ROW_ID), None)
    if not c57 or c57.get("checked") is not True:
        wrong.append(f"active LastTab57 control {LAST_ROW_ID} missing or not checked: {c57}")

    # Visually verify active highlight on LastTab57 in screenshot when scrolled into view.
    scroll_to_bottom(win, list_box)
    win.away()
    time.sleep(0.2)
    r57_box = win.rows_by_tab()[LAST_TAB]["box"]
    rx0, ry0, rw, rh = int(r57_box[0]), int(r57_box[1]), int(r57_box[2]), int(r57_box[3])
    row57_crop = (rx0, ry0, rx0 + rw, ry0 + rh)
    shot_active = grab_box(win, "r6-active57", row57_crop)

    other_tab = LAST_TAB - 2  # unsplit tab in repo12
    r_other_box = win.rows_by_tab()[other_tab]["box"]
    win.click_box(r_other_box)
    wait(lambda: win.workspace()["active"] == other_tab, 2.0, 0.1)
    win.away()
    time.sleep(0.2)
    shot_inactive = grab_box(win, "r6-inactive57", row57_crop)
    if diff_px(shot_active, shot_inactive) < 500:
        wrong.append(f"active highlight on LastTab57 barely differed ({diff_px(shot_active, shot_inactive)} px)")

    check("R6", not wrong, "; ".join(wrong))


def run_r7(win: SideWindow, list_box: tuple[int, int, int, int]) -> None:
    scroll_to_top(win, list_box)
    win.focus_window()
    win.x("key", "ctrl+1")
    wait(lambda: win.workspace()["active"] == 0, 3.0, 0.1)
    win.away()
    time.sleep(0.25)
    shot_top = grab_box(win, "r7-before", list_box)

    g0 = win.landmark_lines("side-tab-group").get(0)
    if not g0 or not drawn(g0) or g0.get("project") != "repo01":
        check("R7", False, f"group 0 header not repo01: {g0}")
        return
    bx, by, bw, bh = g0["box"]
    sx, sy = int(bx + bw / 2), int(by + bh / 2)
    _, _, _, ly1 = list_box
    edge_y = int(ly1 - 6)

    win.move(sx, sy)
    time.sleep(0.05)
    win.x("mousedown", "1")
    time.sleep(0.05)
    step = max(24, (edge_y - sy) // 10)
    for y in range(sy, edge_y, step):
        win.move(sx, y)
        time.sleep(0.02)
    win.move(sx, edge_y)

    wrong: list[str] = []

    def last_box() -> list[int] | None:
        return (win.rows_by_tab().get(LAST_TAB) or {}).get("box")

    late = edge_scroll(win, lambda: box_in_view(last_box(), list_box, pad=12), last_box, 25.0)
    if late:
        wrong.append(f"edge-scroll did not bring LastTab57 into view: {late} (box={last_box()})")
        win.x("key", "Escape")
        win.x("mouseup", "1")
        check("R7", False, "; ".join(wrong))
        return

    # Move out of the edge zone to stop auto-scroll.
    win.move(sx, int(ly1 - 110))
    steady(last_box)

    # Check dragged header stays drawn with moving=true even though repo01 scrolled off the top.
    sd = win.landmark_lines("side-drag").get(0) or {}
    if not drawn(sd) or sd.get("kind") != "project" or sd.get("text") != "repo01":
        wrong.append(f"side-drag during bottom hold: {sd}")
    repo01_hdr = next(
        (v for v in win.landmark_lines("side-tab-group").values() if v.get("project") == "repo01"),
        None,
    )
    if not repo01_hdr or not drawn(repo01_hdr) or repo01_hdr.get("moving") is not True:
        wrong.append(f"dragged repo01 header not drawn/moving while scrolled to bottom: {repo01_hdr}")

    r57 = win.rows_by_tab()[LAST_TAB]["box"]
    drop_y = int(r57[1] + r57[3] * 0.78)
    win.move(sx, drop_y)
    # The window has taken in the move once its drop line stands below LastTab57 (its tab's pane rows included).
    wait(lambda: drawn(dl := win.landmark_lines("side-drop-line").get(0)) and dl["box"][1] >= drop_y, 10.0, 0.05)
    dl = win.landmark_lines("side-drop-line").get(0) or {}
    if not drawn(dl):
        wrong.append(f"side-drop-line not drawn below LastTab57: {dl}")
    shot_during = grab_box(win, "r7-during", list_box)
    if diff_px(shot_top, shot_during) < 5000:
        wrong.append(f"drag-at-bottom screenshot barely changed ({diff_px(shot_top, shot_during)} px)")

    win.x("mouseup", "1")
    time.sleep(0.6)

    # Verify repo01 moved to the end in landmarks, server workspace order, and screenshot.
    want_headers = [f"repo{i:02d}" for i in range(2, REPOS + 1)] + ["repo01"]
    ok_hdrs = wait(
        lambda: [
            v.get("project")
            for _, v in sorted(win.landmark_lines("side-tab-group").items())
            if drawn(v)
        ]
        == want_headers,
        3.0,
        0.15,
    )
    got_hdrs = [
        v.get("project")
        for _, v in sorted(win.landmark_lines("side-tab-group").items())
        if drawn(v)
    ]
    if not ok_hdrs:
        wrong.append(f"headers after drop {got_hdrs}, want {want_headers}")

    ws_names = [g.get("name") for g in win.workspace()["groups"]]
    if "FirstTab00" not in ws_names[-5:]:
        wrong.append(f"server workspace last 5 tabs {ws_names[-5:]} do not hold FirstTab00")

    win.away()
    time.sleep(0.25)
    shot_after = grab_box(win, "r7-after", list_box)
    if diff_px(shot_during, shot_after) < 1000:
        wrong.append(f"post-drop screenshot barely changed ({diff_px(shot_during, shot_after)} px)")
    if drawn(win.landmark_lines("side-drag").get(0)):
        wrong.append("side-drag still drawn after release")
    if drawn(win.landmark_lines("side-drop-line").get(0)):
        wrong.append("side-drop-line still drawn after release")

    check("R7", not wrong, "; ".join(wrong))


def main() -> int:
    soft, hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    if soft < 65536:
        resource.setrlimit(resource.RLIMIT_NOFILE, (min(65536, hard), hard))

    wanted = ONLY or set(NAMES)
    unknown = wanted - set(NAMES)
    if unknown:
        print(f"FAIL unknown checks: {sorted(unknown)}", file=sys.stderr)
        return 2

    work = Path(tempfile.mkdtemp(prefix="boltty-side-reach-"))
    try:
        win, tab_panes = build_rig(work)
        try:
            list_box = side_list_box(win)
            if "R1" in wanted:
                run_r1(win, list_box)
            if "R2" in wanted:
                run_r2(win, list_box)
            if "R3" in wanted:
                run_r3(win, list_box)
            if "R4" in wanted:
                run_r4(win, list_box)
            if "R5" in wanted:
                run_r5(win, tab_panes, list_box)
            if "R6" in wanted:
                run_r6(win, list_box)
            if "R7" in wanted:
                run_r7(win, list_box)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)

    passed = all(ok for _, ok, _ in RESULTS) and len(RESULTS) == len(wanted)
    print("PASS" if passed else "FAIL", flush=True)
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
