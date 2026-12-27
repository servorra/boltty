#!/usr/bin/env python3
"""Gate for card-style command blocks in the gpui-ce window (block_style cards) and the Settings "Blocks" row.

Usage: gate_cards.py [--app PATH] [--fault NAME] [--keep] [--only K1|K2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 (device px =
logical px) in the side tabs harness, one fresh window per check: bash, Editor input, one pane, tools panel off,
cursor blink and animations off, PATH=/usr/bin:/bin. Commands are sent to the shell through the owner API; blocks,
their exit codes and durations come from the server (list_blocks), boxes from the control record.

Sources, in this order: [R] the design rulebook (~/git/agent-briefs/2026-11-16-boltty-design-rulebook.md): the
block toolbar and badge 18 high (h_block_bar), card radius 8 (radius_md, not measured here); [O] the old window
where the rulebook says nothing (crates/boltty/src/calm/scene.rs card_geometry, card_over_grid, exit_badge): the
frame runs from 6 px left of the grid to 6 px right of it (kept 1 px inside the pane), from the top of the command's
row to 2 px above the row after the block's last row; the header band is the command's own row, one row high; the
exit badge sits 6 px inside the frame's right edge, centred in the band; the duration ends 8 px left of the badge;
[D] docs/config.md: block_style quiet or cards; crates/boltty-state/src/blocks.rs duration_label: the duration as
"N ms" under a second, "N.N s" under a minute, "N m N s" after.

Record contract (the window writes these with cards on; to go into scripts/window-chrome/RECORD.md): landmark
block-card (index in reading order on the pane that last had the keyboard, so Settings taking the keyboard changes
nothing) with the card's frame as its box and the fields "command" (the block's command), "exit" ("✓ 0" for exit
code 0, "✕ N" otherwise, "" while it runs; the badge itself may draw its mark as an icon) and "duration" (the
duration label, "" while it runs); block-card-header, block-card-exit and block-card-duration with the boxes of the
header band, the exit badge and the duration text, the same index. A card no longer shown is written absent.

Grid geometry from the pane-text landmark: its left edge and top are cell (0, 0)'s; cell width = its width / the
server's columns; row height = its height; row_tops, when present, each row's drawn top.

Expected results, fixed before the run:
  K1 cards-drawn   with block_style cards, after `true`, `false` and `sleep 1.2` have finished, the three newest
                   block-card lines carry, in order, command "true", "false", "sleep 1.2"; exit "✓ 0", "✕ 1", "✓ 0";
                   duration equal to duration_label(the server's duration_ms). For each [O], within 1 px: frame left =
                   max(grid left - 6, pane left + 1), right = min(grid right + 6, pane right - 1), top = its command
                   row's top, bottom = the top of the row after its last row - 2; header band at the frame's top,
                   one row high, as wide as the frame; exit badge 18 high [R], its right edge 6 inside the frame's,
                   centred in the band; the duration's right edge 8 left of the badge's left edge.
  K2 plain-grid    with cards, after `seq 1 100` and `true` (seq's command row scrolled off the top, and the boundary
                   between the two blocks in view): no sticky-line landmark with an area, no meta-text landmark with an area, and the rows evenly spaced (row_tops[n] = n x row
                   height, within 1 px, where row_tops is written).
  K3 clear-of-text with cards, after `echo k3-the-command-text-is-this-long`: its card's duration and exit badge lie
                   right of the command's last character (left edge at or past grid left + its length x cell width)
                   and inside its header band; and no two cards' frames overlap (each ends at or above the next's top).
  K4 live-switch   a window started with block_style quiet runs `true`: no block-card with an area. Settings >
                   Appearance, segment "Cards" of row block_style: within 2 s a block-card with an area shows and
                   config.xml holds block_style cards; segment "Quiet": within 2 s none shows and it holds quiet.
  K5 blocks-row    Settings > Appearance has the row block_style again: segments labelled exactly "Quiet" and
                   "Cards", left to right, in group row:block_style, the one checked matching config.xml (cards).

Prints one "PASS Kn name" or "FAIL Kn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs), each failing its check: cards-hidden
K1, cards-breath-on K2, card-controls-over-text K3, block-style-not-live K4, blocks-row-missing K5.
"""

import itertools
import os
import shutil
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from pane_api import blocks, screen, to_shell, wait_for
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = arg("--only")

FIXED_PATH = "/usr/bin:/bin"
MARGIN = 6  # [O] the frame's reach past the grid, and the badge's inset from the frame's right edge
BOTTOM_GAP = 2  # [O] the frame's bottom above the next row
BADGE_HEIGHT = 18  # [R] h_block_bar
DURATION_GAP = 8  # [O] between the duration and the badge
SLACK = 1
LIVE_SECONDS = 2.0
RUN_SECONDS = 10.0
SETTLE_SECONDS = 1.0
K3_COMMAND = "echo k3-the-command-text-is-this-long"

NAMES = {
    "K1": "cards-drawn",
    "K2": "plain-grid",
    "K3": "clear-of-text",
    "K4": "live-switch",
    "K5": "blocks-row",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def duration_label(ms):
    """[D] crates/boltty-state/src/blocks.rs duration_label."""
    if ms < 1000:
        return f"{ms} ms"
    if ms < 60_000:
        return f"{ms / 1000:.1f} s"
    return f"{ms // 60_000} m {(ms % 60_000) // 1000} s"


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def near(a, b):
    return abs(a - b) <= SLACK


def inside(box, area):
    return (
        box[0] >= area[0] - SLACK
        and box[1] >= area[1] - SLACK
        and box[0] + box[2] <= area[0] + area[2] + SLACK
        and box[1] + box[3] <= area[1] + area[3] + SLACK
    )


def cards(win):
    """{index: line} of the block-card landmarks with an area, in index order."""
    return {
        i: line
        for i, line in sorted(win.landmark_lines("block-card").items())
        if i < 1000 and shown(line.get("box"))
    }


def part(win, name, index):
    line = win.landmark_lines(name).get(index) or {}
    return line.get("box")


class Grid:
    def __init__(self, win, pane):
        line = win.landmark_lines("pane-text").get(0) or {}
        box = line.get("box")
        if not shown(box):
            raise Fail("no pane-text landmark to place the grid")
        reply = screen(win, pane)
        self.cols, self.rows = reply["cols"], reply["rows"]
        self.x0, self.y0, self.width, self.ch = box[0], box[1], box[2], box[3]
        self.cw = box[2] / self.cols
        self.tops = line.get("row_tops") or []


def run(win, pane, command):
    count = len(blocks(win, pane))
    to_shell(win, pane, (command + "\r").encode())
    until(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]),
        f"{command!r} finishes",
        RUN_SECONDS,
    )
    time.sleep(SETTLE_SECONDS)


def ready(win):
    pane = win.pane_of(0)
    until(lambda: win.cwd(pane).endswith("/HIH"), "the shell starts", 20)
    time.sleep(SETTLE_SECONDS)
    return pane


def config_value(win, key):
    try:
        found = ET.parse(win.config_path).getroot().find(key)
    except (ET.ParseError, OSError):
        return None
    return (found.text or "").strip() if found is not None else None


# ---------------------------------------------------------------- Settings


def settings_controls(win):
    line = win.screen("settings")
    return line.get("controls", []) if line else []


def open_appearance(win):
    gear = next(
        (c for c in win.screen("main-window")["controls"] if c.get("id") == 3), None
    )
    if gear is None:
        raise Fail("no gear (main-window control 3)")
    win.click_box(gear["box"])
    win.away()
    if not wait_for(lambda: settings_controls(win), LIVE_SECONDS):
        raise Fail("the gear did not open Settings")
    item = next(
        (
            c
            for c in settings_controls(win)
            if c.get("kind") == "list-row"
            and c.get("group") == "settings-pages"
            and c.get("label") == "Appearance"
        ),
        None,
    )
    if item is None:
        raise Fail("no Appearance item in the section list")
    win.click_box(item["box"])
    win.away()
    line = win.screen("settings")
    if not wait_for(
        lambda: (win.screen("settings") or {}).get("page") == "Appearance", LIVE_SECONDS
    ):
        raise Fail(
            f"Appearance did not open (page {line.get('page') if line else None!r})"
        )
    time.sleep(0.5)


def block_segments(win):
    found = [
        c
        for c in settings_controls(win)
        if c.get("kind") == "segment" and c.get("group") == "row:block_style"
    ]
    return sorted(found, key=lambda c: c["box"][0])


def bring_into_view(win, control_fn):
    """The control, scrolled into Settings' body with the wheel while its line says it is not visible."""
    for _ in range(12):
        control = control_fn()
        if control is None or control.get("visible", True):
            return control
        panel = (win.landmark_lines("settings-panel").get(0) or {}).get("box")
        if not panel:
            return control
        middle = panel[1] + panel[3] / 2
        win.wheel(panel[0] + panel[2] / 2, middle, 1, down=control["box"][1] > middle)
        time.sleep(0.2)
    return control_fn()


def pick_block_style(win, label):
    segment = bring_into_view(
        win,
        lambda: next((c for c in block_segments(win) if c.get("label") == label), None),
    )
    if segment is None:
        raise Fail(f"no segment {label!r} in row block_style on Appearance")
    win.click_box(segment["box"])
    win.away()


def close_settings(win):
    win.key("Escape")
    wait_for(lambda: not settings_controls(win), LIVE_SECONDS)
    win.away()


# ---------------------------------------------------------------- the checks


def cards_drawn(win):
    pane = ready(win)
    for command in ("true", "false", "sleep 1.2"):
        run(win, pane, command)
    grid = Grid(win, pane)
    finished = [b for b in blocks(win, pane) if b.get("complete")][-3:]
    lines = list(cards(win).items())[-3:]
    if len(lines) != 3:
        check(
            "K1",
            False,
            f"{len(cards(win))} block-card landmarks with an area (want the 3 newest)",
        )
        return
    pane_box = win.landmark_box("pane", 0)
    problems = []
    for (index, line), block in zip(lines, finished):
        exit_code = block.get("exit_code")
        want = {
            "command": block.get("command"),
            "exit": f"✓ {exit_code}" if exit_code == 0 else f"✕ {exit_code}",
            "duration": duration_label(block.get("duration_ms") or 0),
        }
        got = {key: line.get(key) for key in want}
        if got != want:
            problems.append(f"card {index}: fields {got} (want {want})")
        frame = line["box"]
        left = max(grid.x0 - MARGIN, pane_box[0] + 1)
        right = min(grid.x0 + grid.width + MARGIN, pane_box[0] + pane_box[2] - 1)
        if not (near(frame[0], left) and near(frame[0] + frame[2], right)):
            problems.append(
                f"card {index}: frame {frame} should run from {left} to {right}"
            )
        header = part(win, "block-card-header", index)
        if not header or not (
            near(header[1], frame[1])
            and near(header[3], grid.ch)
            and near(header[2], frame[2])
        ):
            problems.append(
                f"card {index}: header {header} should be the frame's top row, {grid.ch:g} high"
            )
        badge = part(win, "block-card-exit", index)
        if not badge or not (
            near(badge[3], BADGE_HEIGHT)
            and near(badge[0] + badge[2], frame[0] + frame[2] - MARGIN)
            and header
            and near(badge[1] + badge[3] / 2, header[1] + header[3] / 2)
        ):
            problems.append(
                f"card {index}: exit badge {badge} should be {BADGE_HEIGHT} high, {MARGIN} inside the right edge, "
                "centred in the header"
            )
        duration = part(win, "block-card-duration", index)
        if (
            not duration
            or not badge
            or not near(duration[0] + duration[2], badge[0] - DURATION_GAP)
        ):
            problems.append(
                f"card {index}: duration {duration} should end {DURATION_GAP} left of the badge {badge}"
            )
    check("K1", not problems, "; ".join(problems[:6]))


def plain_grid(win):
    pane = ready(win)
    run(win, pane, "seq 1 100")
    run(win, pane, "true")
    grid = Grid(win, pane)
    problems = []
    sticky = (win.landmark_lines("sticky-line").get(0) or {}).get("box")
    if shown(sticky):
        problems.append(f"a sticky line shows at {sticky}")
    metas = [
        line["box"]
        for line in win.landmark_lines("meta-text").values()
        if shown(line.get("box"))
    ]
    if metas:
        problems.append(f"{len(metas)} meta-text landmarks show (first {metas[0]})")
    uneven = [(n, top) for n, top in enumerate(grid.tops) if not near(top, n * grid.ch)]
    if uneven:
        problems.append(
            f"rows unevenly spaced (row, top): {uneven[:4]} (row height {grid.ch:g})"
        )
    if not cards(win):
        problems.append("no block-card shows: cards are not on")
    check("K2", not problems, "; ".join(problems))


def clear_of_text(win):
    pane = ready(win)
    run(win, pane, "true")
    run(win, pane, K3_COMMAND)
    grid = Grid(win, pane)
    found = cards(win)
    index = next(
        (i for i, line in found.items() if line.get("command") == K3_COMMAND), None
    )
    problems = []
    if index is None:
        check("K3", False, f"no block-card with command {K3_COMMAND!r}")
        return
    text_end = grid.x0 + len(K3_COMMAND) * grid.cw
    header = part(win, "block-card-header", index)
    for name in ("block-card-duration", "block-card-exit"):
        box = part(win, name, index)
        if (
            not box
            or box[0] < text_end - SLACK
            or not header
            or not inside(box, header)
        ):
            problems.append(
                f"{name} {box} should start at or past {text_end:.1f} and lie in the header {header}"
            )
    frames = [line["box"] for _, line in sorted(found.items())]
    overlaps = [
        (a, b) for a, b in itertools.pairwise(frames) if a[1] + a[3] > b[1] + SLACK
    ]
    if overlaps:
        problems.append(f"card frames overlap: {overlaps[:2]}")
    check("K3", not problems, "; ".join(problems))


def live_switch(win):
    pane = ready(win)
    run(win, pane, "true")
    problems = []
    if cards(win):
        problems.append("with block_style quiet a block-card shows")
    open_appearance(win)
    pick_block_style(win, "Cards")
    if not wait_for(
        lambda: cards(win) and config_value(win, "block_style") == "cards", LIVE_SECONDS
    ):
        problems.append(
            f"after Cards: {len(cards(win))} cards, config block_style {config_value(win, 'block_style')!r} "
            "(want a card and cards)"
        )
    pick_block_style(win, "Quiet")
    if not wait_for(
        lambda: not cards(win) and config_value(win, "block_style") == "quiet",
        LIVE_SECONDS,
    ):
        problems.append(
            f"after Quiet: {len(cards(win))} cards, config block_style {config_value(win, 'block_style')!r} "
            "(want none and quiet)"
        )
    close_settings(win)
    check("K4", not problems, "; ".join(problems))


def blocks_row(win):
    ready(win)
    open_appearance(win)
    segments = block_segments(win)
    labels = [c.get("label") for c in segments]
    checked = [c.get("label") for c in segments if c.get("checked")]
    close_settings(win)
    check(
        "K5",
        labels == ["Quiet", "Cards"] and checked == ["Cards"],
        f"row block_style segments {labels} (want ['Quiet', 'Cards']), checked {checked} (want ['Cards'], as config)",
    )


# ---------------------------------------------------------------- the windows


def config_writer(style):
    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <tools_panel>off</tools_panel>\n"
            "  <command_input>editor</command_input>\n"
            "  <cursor_blink>off</cursor_blink>\n"
            "  <animations>false</animations>\n"
            f"  <block_style>{style}</block_style>\n"
            "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def run_window(number, step, style):
    work = Path(tempfile.mkdtemp(prefix="boltty-cards-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={"SHELL": "/bin/bash", "PATH": FIXED_PATH},
                keep=KEEP,
                config_file=config_writer(style),
            )
        except Fail as error:
            check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            try:
                step(win)
            except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
                if number not in results:
                    check(number, False, f"stopped: {error!r}")
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    steps = (
        ("K1", cards_drawn, "cards"),
        ("K2", plain_grid, "cards"),
        ("K3", clear_of_text, "cards"),
        ("K4", live_switch, "quiet"),
        ("K5", blocks_row, "cards"),
    )
    for number, step, style in steps:
        if not ONLY or number == ONLY:
            run_window(number, step, style)
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
