#!/usr/bin/env python3
"""Gate for the bundled coding fonts and the Ligatures setting (Marc's decision Y84 B of 2026-11-27):
Boltty bundles Fira Code, Cascadia Code, Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka, each pinned by
checksum and named in NOTICE with OFL-1.1, and a "Ligatures" setting that is off by default.

Usage: gate_coding_fonts.py [--app PATH] [--only T1|...|T7] [--fault NAME] [--keep]

Each window is boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults)
in the side tabs harness (scripts/side-tabs/side_window.py) at scale 1, with bash as the shell, the classic command
input (keys go to the shell), the terminal's block cursor, cursor_blink off, font_size 16 (24 for the ligature windows), the
theme graphite-dark, and a private FONTCONFIG_FILE whose only font is DejaVu Sans Mono (assets/fonts): the six
families can only come from the fonts Boltty bundles, never from the system.

Record contract (to go into scripts/window-chrome/RECORD.md): as gate_font_fallback.py's: landmark `pane-text` with
the fields "font_family" (the family the pane's text is drawn with) and "cell_width" (one cell in device px, from the
primary face). Settings > Appearance: the Terminal font row's button (group row:font_family) opens the popover screen
font-menu, whose menu-item controls are the families. A new row "Ligatures" on the same page: a `switch` in group
row:font_ligatures, the config key font_ligatures (boolean, default false), with the settings-row landmark (fields
key, value "on"/"off", changed, default) and Reset to default (a button in group row:font_ligatures, tooltip
"Reset to default: off") as scripts/settings/gate_settings_reset.py's contract has them. `boltty-cli --print-defaults`
lists font_ligatures.

Cells are found from pane-text: its box's x, cell_width, and the row's top from its row_tops; the row is the screen
line (owner API v4 screen) holding the text. A pixel is ink when it differs from the pane's background by more than
64 on a channel. A cell's components are the 8-connected groups of its ink pixels. The component counts were worked
out before the run with Pillow 11 and libraqm (HarfBuzz) on assets/fonts/FiraCode-Regular.ttf, ligature features off
(-calt -liga) and on (the font's defaults), at 16, 20, 24 and 32 px and ink thresholds 24 to 96: `->` is 2 components
off and 1 on, `!=` is 4 off and 1 on, at every size and threshold.

The test line: `printf '%s\\n' '-> != ab'` (bash), which puts `->` in columns 0 and 1, `!=` in 3 and 4 and blanks in 2
and 5.

Expected results, fixed before the run (seconds are the longest wait):
  T1 families    Settings > Appearance's font menu lists exactly these six labels among its items: "Fira Code",
                 "Cascadia Code", "Monaspace Neon", "Maple Mono", "IBM Plex Mono", "Iosevka". Each, chosen there in
                 turn, within 3 s gives pane-text font_family that label and cell_width the advance of "m" in the
                 family's Regular file (hmtx advance / unitsPerEm x 16, read with fontTools from assets/fonts) within
                 0.05, and the "A" typed after it has at least 20 ink pixels in its cell.
  T2 notice      For each family, the files assets/fonts/<Stem>-*.ttf|otf (Stem: FiraCode, CascadiaCode,
                 MonaspaceNeon, MapleMono, IBMPlexMono, Iosevka) are exactly its faces (Regular and Bold for Fira Code,
                 which has no italics; Regular, Bold, Italic and BoldItalic for the others); NOTICE holds, for every
                 file, "<file> sha256 <64 hex digits>" equal to the file's sha256; NOTICE's entry for the family (the
                 line starting "- <Family> " and the indented lines that continue it) names "SIL Open Font License 1.1"; and the family's licence file
                 (OFL-FiraCode.txt, OFL-CascadiaCode.txt, OFL-Monaspace.txt, OFL-MapleMono.txt, OFL-IBMPlexMono.txt,
                 OFL-Iosevka.txt) exists and is not empty.
  T3 off         font_family "Fira Code", font_ligatures not set (the default): the test line's `->` cells have 2
                 components and `!=`'s 4; each of the four cells has at least 20 ink pixels; columns 2 and 5 have no
                 ink (1 px of slack each side).
  T4 on          font_family "Fira Code", font_ligatures true: `->` has 1 component and `!=` 1, the ink of each pair
                 lies within its two cells (1 px of slack each side: columns 2 and 5 have no ink), and each of the
                 four cells has at least 20 ink pixels (the ligature spans both cells).
  T5 cursor      In T4's window, at the prompt, `x ->` put on the shell's input (not run) and Left once: the
                 screen's cursor is on the `>` (the column of `-` plus 1), and the drawn block cursor fills that cell
                 alone: at least 60 % of the cell's pixels differ from the background, and at most 40 % of each
                 neighbouring cell's. Left once more: the same for the `-` cell.
  T6 selection   In T4's window, a drag on the test line's row from 25 % to 75 % of column 0's width selects column 0
                 alone: column 0's pixels that are not ink are the theme's selection colour (#393939 within 8 per
                 channel) for at least 80 % of them, and column 1's non-ink pixels are not, for at least 80 %.
  T7 setting     A window with no font_ligatures: the Ligatures row shows value "off", changed false, default false, and
                 no Reset; `--print-defaults` has "font_ligatures": false. A click on its switch: within 3 s config.json
                 has "font_ligatures": true, the row shows "on" and changed, its Reset's tooltip is exactly "Reset to
                 default: off", and the test line's `->` has 1 component (live, no restart). Reset to default: within
                 3 s config.json has no font_ligatures key and `->` has 2 components again.

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults,
each must fail its check. The window's go in BOLTTY_CONTROL_FAULT; notice-stale-hash is the gate's own, which makes
T2 hash each font file with one byte added, as if a font had been swapped without NOTICE being updated:
  coding-font-dropped        Maple Mono is left out of the bundled fonts                         -> T1
  notice-stale-hash          (gate) each font file hashed with one byte added                    -> T2
  ligatures-always           ligatures are drawn with font_ligatures off                         -> T3
  ligatures-never            ligatures are not drawn with font_ligatures on                      -> T4
  ligature-cursor-cluster    the block cursor covers a whole ligature                            -> T5
  ligature-selection-cluster a selection inside a ligature takes the whole ligature              -> T6
  ligatures-default-on       font_ligatures defaults to true                                     -> T7
"""

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from side_window import SideWindow  # noqa: E402
from chrome_harness import Fail, until  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
FONTS = REPO / "assets/fonts"
NOTICE = REPO / "NOTICE"
FIXED_PATH = "/usr/bin:/bin"
# Family label -> (file stem, faces, licence file).
FOUR = ("Regular", "Bold", "Italic", "BoldItalic")
FAMILIES = {
    "Fira Code": ("FiraCode", ("Regular", "Bold"), "OFL-FiraCode.txt"),
    "Cascadia Code": ("CascadiaCode", FOUR, "OFL-CascadiaCode.txt"),
    "Monaspace Neon": ("MonaspaceNeon", FOUR, "OFL-Monaspace.txt"),
    "Maple Mono": ("MapleMono", FOUR, "OFL-MapleMono.txt"),
    "IBM Plex Mono": ("IBMPlexMono", FOUR, "OFL-IBMPlexMono.txt"),
    "Iosevka": ("Iosevka", FOUR, "OFL-Iosevka.txt"),
}
OFL = "SIL Open Font License 1.1"
FONT_SIZE = 16
LIGATURE_SIZE = 24
INK = 64
MIN_INK = 20
CELL_TOLERANCE = 0.05
SELECTION = (0x39, 0x39, 0x39)
COLOUR_TOLERANCE = 8
TEST_LINE = "printf '%s\\n' '-> != ab'\n"
EXPECTED_COMPONENTS = {"off": {"arrow": 2, "unequal": 4}, "on": {"arrow": 1, "unequal": 1}}
LIVE_SECONDS = 3.0

NAMES = {
    "T1": "families",
    "T2": "notice",
    "T3": "ligatures-off",
    "T4": "ligatures-on",
    "T5": "cursor",
    "T6": "selection",
    "T7": "setting",
}
FAULTS = {
    "coding-font-dropped": "T1",
    "notice-stale-hash": "T2",
    "ligatures-always": "T3",
    "ligatures-never": "T4",
    "ligature-cursor-cluster": "T5",
    "ligature-selection-cluster": "T6",
    "ligatures-default-on": "T7",
}
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wait_for(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


# ---------------------------------------------------------------- expected values from the font files


def face_files(stem):
    return sorted(p for p in FONTS.glob(f"{stem}-*") if p.suffix in (".ttf", ".otf"))


def expected_cell(stem, size=FONT_SIZE):
    """The advance of "m" in the family's Regular file, in px at `size`; None when the file is missing."""
    from fontTools.ttLib import TTFont

    regular = next((p for p in face_files(stem) if p.stem == f"{stem}-Regular"), None)
    if regular is None:
        return None
    font = TTFont(regular, lazy=True)
    glyph = font.getBestCmap()[ord("m")]
    return font["hmtx"][glyph][0] / font["head"].unitsPerEm * size


# ---------------------------------------------------------------- windows


def fonts_conf(work):
    """A private fontconfig holding DejaVu Sans Mono alone, so the six families can only come from the bundle."""
    fonts = work / "fonts"
    fonts.mkdir(parents=True, exist_ok=True)
    shutil.copy(FONTS / "DejaVuSansMono.ttf", fonts / "DejaVuSansMono.ttf")
    conf = work / "fonts.conf"
    conf.write_text(
        '<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">\n<fontconfig>\n'
        f"  <dir>{fonts}</dir>\n  <cachedir>{work / 'fontcache'}</cachedir>\n"
        '  <alias binding="same"><family>monospace</family><prefer><family>DejaVu Sans Mono</family></prefer>'
        "</alias>\n</fontconfig>\n",
        encoding="utf-8",
    )
    return conf


def config_writer(settings):
    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        path = work / "config.json"
        base = {
            "new_window_panes": 1,
            "restore_layout": False,
            "command_input": "classic",
            "cursor_blink": "off",
            "theme": "dark",
            "theme_dark": "graphite-dark",
            "font_size": FONT_SIZE,
        }
        path.write_text(json.dumps({**base, **settings}, indent=1), encoding="utf-8")
        return path

    return write


def window(settings, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-coding-fonts-"))
    try:
        conf = fonts_conf(work / "fc")
        win = SideWindow(
            work,
            APP,
            {},
            fault=FAULT,
            extra_env={"SHELL": "/bin/bash", "PATH": FIXED_PATH, "FONTCONFIG_FILE": str(conf)},
            keep=KEEP,
            config_file=config_writer(settings),
        )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(1.5)
            return step(win)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def pane_text(win):
    return win.landmark_lines("pane-text").get(0) or {}


def screen(win):
    return win.owner.call(4, "screen", tab_id=win.pane_of(0), history_offset=0, history_limit=1)


def row_holding(win, needle, exclude=None):
    """The screen row whose text holds `needle` (and not `exclude`), waited for up to 8 s."""
    holder = {}

    def found():
        for row, line in enumerate(screen(win).get("lines") or []):
            text = line if isinstance(line, str) else line.get("text", "")
            if needle in text and (exclude is None or exclude not in text):
                holder["row"] = row
                return True
        return False

    until(found, f"{needle!r} on screen", 8)
    return holder["row"]


def grid(win, row):
    """(image, background, x of column 0, cell width, y0, height) for a screen row, from pane-text."""
    text = pane_text(win)
    box, cell, tops = text.get("box"), text.get("cell_width"), text.get("row_tops") or []
    if not box or not cell or row >= len(tops):
        raise Fail(f"pane-text has no box, cell_width or row top for row {row}: {text}")
    height = round(tops[1] - tops[0]) if len(tops) > 1 else round(cell * 2)
    y0 = round(box[1] + tops[row])
    image = win.shot(f"row-{row}")
    # The background: the pane's colour at the right end of the row, where nothing is written.
    background = image[y0 + height // 2, box[0] + box[2] - max(4, round(cell))]
    return image, background, box[0], float(cell), y0, height


def cell_pixels(layout, column, slack=0, span=1):
    image, _, x0, cell, y0, height = layout
    left = x0 + round(column * cell) + slack
    right = x0 + round((column + span) * cell) - slack
    return image[y0 : y0 + height, left:right]


def ink_mask(pixels, background):
    import numpy as np

    return np.abs(pixels.astype(int) - background.astype(int)).max(axis=2) > INK


def components(mask):
    """The number of 8-connected groups of True in `mask`."""
    height, width = mask.shape
    seen = [[False] * width for _ in range(height)]
    count = 0
    for y in range(height):
        for x in range(width):
            if mask[y, x] and not seen[y][x]:
                count += 1
                stack = [(y, x)]
                seen[y][x] = True
                while stack:
                    a, b = stack.pop()
                    for dy in (-1, 0, 1):
                        for dx in (-1, 0, 1):
                            c, d = a + dy, b + dx
                            if 0 <= c < height and 0 <= d < width and mask[c, d] and not seen[c][d]:
                                seen[c][d] = True
                                stack.append((c, d))
    return count


def line_problems(win, mode):
    """The test line's ligature pairs judged against EXPECTED_COMPONENTS[mode]."""
    win.send(0, TEST_LINE)
    row = row_holding(win, "-> != ab", exclude="printf")
    time.sleep(0.5)
    layout = grid(win, row)
    background = layout[1]
    wrong = []
    for name, first in (("arrow", 0), ("unequal", 3)):
        pair = ink_mask(cell_pixels(layout, first, span=2), background)
        found, want = components(pair), EXPECTED_COMPONENTS[mode][name]
        if found != want:
            wrong.append(f"{mode}: {name} cells have {found} components, want {want}")
        for column in (first, first + 1):
            amount = int(ink_mask(cell_pixels(layout, column), background).sum())
            if amount < MIN_INK:
                wrong.append(f"{mode}: column {column} has {amount} ink pixels, want at least {MIN_INK}")
    for column in (2, 5):
        amount = int(ink_mask(cell_pixels(layout, column, slack=1), background).sum())
        if amount:
            wrong.append(f"{mode}: blank column {column} has {amount} ink pixels (a glyph spills out of its pair)")
    return wrong, row, layout


# ---------------------------------------------------------------- Settings


def settings_line(win):
    return win.screen("settings") or {}


def settings_open(win):
    return bool(settings_line(win).get("controls"))


def open_page(win, page):
    if not settings_open(win):
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+comma")
        if not wait_for(lambda: settings_open(win), LIVE_SECONDS):
            raise Fail("Ctrl+, did not open Settings")
    if settings_line(win).get("page") != page:
        tab = find_setting(win, lambda c: c.get("group") == "settings-pages" and c.get("label") == page)
        win.click_box(tab["box"])
        if not wait_for(lambda: settings_line(win).get("page") == page, LIVE_SECONDS):
            raise Fail(f"the {page} page did not open")


def close_settings(win):
    if settings_open(win):
        win.key("Escape")
        wait_for(lambda: not settings_open(win), LIVE_SECONDS)
    win.away()


def find_setting(win, test):
    """The visible Settings control that passes `test`, wheeling the page down from its top until it shows."""

    def look():
        return next(
            (c for c in settings_line(win).get("controls", []) if test(c) and c.get("visible", True) is not False),
            None,
        )

    found = look()
    if found is not None:
        return found
    panel = (win.landmark_lines("settings-panel").get(0) or {}).get("box")
    if not panel:
        raise Fail("no settings-panel landmark")
    x, y = panel[0] + panel[2] // 2, panel[1] + panel[3] // 2
    for _ in range(40):
        win.wheel(x, y, 5, down=False)
    for _ in range(80):
        found = look()
        if found is not None:
            return found
        win.wheel(x, y, 2, down=True)
        time.sleep(0.15)
    raise Fail("no such control on the page")


def font_menu_items(win):
    open_page(win, "Appearance")
    opener = find_setting(win, lambda c: c.get("group") == "row:font_family" and c.get("kind") == "button")
    win.click_box(opener["box"])

    def items():
        return [c for c in (win.screen("font-menu") or {}).get("controls", []) if c.get("kind") == "menu-item"]

    if not wait_for(items, LIVE_SECONDS):
        raise Fail("the terminal font's button did not open the font menu")
    return items


def choose_family(win, family):
    items = font_menu_items(win)
    for _ in range(100):
        item = next((c for c in items() if c.get("label") == family), None)
        if item is None:
            raise Fail(f"the font menu lists no {family!r}")
        if item.get("visible", True) is not False:
            win.click_box(item["box"])
            return
        shown = next(c for c in items() if c.get("visible", True) is not False)
        x, y, w, h = shown["box"]
        win.wheel(x + w // 2, y + h // 2, 2, down=item["box"][1] > y)
        time.sleep(0.15)
    raise Fail(f"{family!r} never came into the font menu's view")


def ligature_row(win):
    return next(
        (line for line in win.landmark_lines("settings-row").values() if line.get("key") == "font_ligatures"),
        None,
    )


def config_json(win):
    try:
        return json.loads((win.work / "config.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


# ---------------------------------------------------------------- checks


def t1(win):
    wrong = []
    labels = {c.get("label") for c in font_menu_items(win)()}
    missing = [family for family in FAMILIES if family not in labels]
    if missing:
        wrong.append(f"the font menu lacks {missing}")
    win.key("Escape")
    for family, (stem, _, _) in FAMILIES.items():
        if family in missing:
            continue
        want = expected_cell(stem)
        if want is None:
            wrong.append(f"{family}: no {stem}-Regular file in assets/fonts")
            continue
        choose_family(win, family)
        close_settings(win)

        def drawn(family=family, want=want):
            text = pane_text(win)
            cell = text.get("cell_width")
            return text.get("font_family") == family and cell is not None and abs(float(cell) - want) <= CELL_TOLERANCE

        if not wait_for(drawn, LIVE_SECONDS):
            text = pane_text(win)
            wrong.append(
                f"{family}: font_family {text.get('font_family')!r}, cell_width {text.get('cell_width')!r}, "
                f"want {want:.3f}"
            )
            continue
        win.send(0, "printf 'A\\n'\n")
        row = row_holding(win, "A", exclude="printf")
        time.sleep(0.4)
        layout = grid(win, row)
        amount = int(ink_mask(cell_pixels(layout, 0), layout[1]).sum())
        if amount < MIN_INK:
            wrong.append(f"{family}: the 'A' cell has {amount} ink pixels")
        win.send(0, "clear\n")
        time.sleep(0.4)
    check("T1", not wrong, "; ".join(wrong))


def notice_entry(notice, family):
    """NOTICE's entry for `family`: the line starting "- <family> " and the indented lines that continue it, joined
    with spaces (an entry wraps); None when there is none."""
    lines = notice.splitlines()
    for at, line in enumerate(lines):
        if line.startswith(f"- {family} "):
            entry = [line]
            for more in lines[at + 1 :]:
                if not more.startswith("  "):
                    break
                entry.append(more.strip())
            return " ".join(entry)
    return None


def t2():
    wrong = []
    notice = NOTICE.read_text(encoding="utf-8") if NOTICE.is_file() else ""
    for family, (stem, faces, licence) in FAMILIES.items():
        files = face_files(stem)
        found_faces = sorted(p.stem[len(stem) + 1 :] for p in files)
        if found_faces != sorted(faces):
            wrong.append(f"{family}: faces in assets/fonts {found_faces}, want {sorted(faces)}")
        for path in files:
            data = path.read_bytes() + (b"\0" if FAULT == "notice-stale-hash" else b"")
            digest = hashlib.sha256(data).hexdigest()
            listed = re.search(rf"{re.escape(path.name)} sha256 ([0-9a-f]{{64}})", notice)
            if listed is None:
                wrong.append(f"NOTICE lists no sha256 for {path.name}")
            elif listed.group(1) != digest:
                wrong.append(f"{path.name}: NOTICE has {listed.group(1)[:12]}..., the file is {digest[:12]}...")
        entry = notice_entry(notice, family)
        if entry is None:
            wrong.append(f"NOTICE has no entry starting '- {family} '")
        elif OFL not in entry:
            wrong.append(f"NOTICE's {family} entry does not name {OFL}")
        licence_path = FONTS / licence
        if not licence_path.is_file() or licence_path.stat().st_size == 0:
            wrong.append(f"{licence} is missing or empty")
    check("T2", not wrong, "; ".join(wrong))


def t3(win):
    wrong, _, _ = line_problems(win, "off")
    check("T3", not wrong, "; ".join(wrong))


def cursor_fill(layout, column):
    import numpy as np

    pixels = cell_pixels(layout, column)
    differs = np.abs(pixels.astype(int) - layout[1].astype(int)).max(axis=2) > INK
    return float(differs.mean())


def t4_to_t6(win):
    wrong, row, layout = line_problems(win, "on")
    check("T4", not wrong, "; ".join(wrong))
    # T6 first: the selection is made on the test line, before the prompt line changes.
    try:
        _image, background, x0, cell, y0, height = layout
        # Record boxes and the pointer are both in the window's device px.
        y = y0 + height // 2
        win.move(x0 + round(0.25 * cell), y)
        time.sleep(0.15)
        win.x("mousedown", "1")
        for share in (0.4, 0.55, 0.75):
            win.move(x0 + round(share * cell), y)
            time.sleep(0.08)
        win.x("mouseup", "1")
        time.sleep(0.5)
        shot = grid(win, row)
        import numpy as np

        def selected_share(column):
            pixels = cell_pixels(shot, column, slack=1)
            plain = ~ink_mask(pixels, background)
            near = np.abs(pixels.astype(int) - np.array(SELECTION)).max(axis=2) <= COLOUR_TOLERANCE
            return float((near & plain).sum() / max(1, plain.sum()))

        first, second = selected_share(0), selected_share(1)
        t6 = []
        if first < 0.8:
            t6.append(f"column 0: {first:.0%} of its non-ink pixels in the selection colour, want at least 80 %")
        if second > 0.2:
            t6.append(f"column 1: {second:.0%} of its non-ink pixels in the selection colour, want at most 20 %")
        check("T6", not t6, "; ".join(t6))
    except Fail as failure:
        check("T6", False, str(failure))
    try:
        win.send(0, "clear\n")
        time.sleep(0.5)
        # The prompt's place from the screen's cursor ([row, column]): the screen's text is masked for agents and
        # may not show `->` as typed, so the gate goes by columns.
        prompt_row, prompt_column = screen(win).get("cursor") or [None, None]
        if prompt_row is None:
            raise Fail("the screen has no cursor")
        # The owner API puts the text on the shell's input, not run (xdotool's type turns "-" into "*" on the gates'
        # Xvfb keymap); the arrow key is a real key.
        win.send(0, "x ->")
        if not wait_for(lambda: (screen(win).get("cursor") or [None, None])[1] == prompt_column + 4, 3):
            raise Fail(f"after `x ->` the cursor is at {screen(win).get('cursor')}, want column {prompt_column + 4}")
        win.x("windowfocus", "--sync", win.wid)
        win.key("Left")
        time.sleep(0.5)
        t5 = []
        dash = prompt_column + 2
        for want_column, label in ((dash + 1, ">"), (dash, "-")):
            # The screen's cursor is [row, column].
            cursor = screen(win).get("cursor") or [None, None]
            column = cursor[1]
            if column != want_column:
                t5.append(f"after Left the cursor is in column {column}, want {want_column} (the {label!r})")
            shot = grid(win, prompt_row)
            here = cursor_fill(shot, want_column)
            left, right = cursor_fill(shot, want_column - 1), cursor_fill(shot, want_column + 1)
            if here < 0.6 or left > 0.4 or right > 0.4:
                t5.append(
                    f"cursor on {label!r}: cell filled {here:.0%} (want 60 % or more), neighbours {left:.0%} and "
                    f"{right:.0%} (want 40 % or less)"
                )
            win.key("Left")
            time.sleep(0.4)
        check("T5", not t5, "; ".join(t5))
    except Fail as failure:
        check("T5", False, str(failure))


def t7(win):
    wrong = []
    command = [str(APP.with_name("boltty-cli")), "--print-defaults"]
    defaults = subprocess.run(command, capture_output=True, text=True, check=False)
    try:
        table = json.loads(defaults.stdout)
    except ValueError:
        table = {}
    if table.get("font_ligatures") is not False:
        wrong.append(f"--print-defaults font_ligatures {table.get('font_ligatures')!r}, want false")
    open_page(win, "Appearance")
    switch = find_setting(win, lambda c: c.get("group") == "row:font_ligatures" and c.get("kind") == "switch")
    row = ligature_row(win) or {}
    if (row.get("value"), row.get("changed"), row.get("default")) != ("off", False, False):
        wrong.append(f"the Ligatures row at its default: {row}")
    if any(c.get("label") == "Reset to default" and c.get("group") == "row:font_ligatures"
           for c in settings_line(win).get("controls", [])):
        wrong.append("Reset to default shows at the default")
    win.click_box(switch["box"])
    if not wait_for(lambda: config_json(win).get("font_ligatures") is True, LIVE_SECONDS):
        wrong.append(f"after the switch config.json font_ligatures {config_json(win).get('font_ligatures')!r}")
    if not wait_for(lambda: (ligature_row(win) or {}).get("value") == "on" and (ligature_row(win) or {}).get("changed"),
                    LIVE_SECONDS):
        wrong.append(f"after the switch the row is {ligature_row(win)}")
    reset = next(
        (c for c in settings_line(win).get("controls", [])
         if c.get("label") == "Reset to default" and c.get("group") == "row:font_ligatures"),
        None,
    )
    if reset is None or reset.get("tooltip") != "Reset to default: off":
        wrong.append(f"Reset to default {reset}")
    close_settings(win)
    on, _, _ = line_problems(win, "on")
    wrong += [f"live on: {w}" for w in on]
    if reset is not None:
        open_page(win, "Appearance")
        reset = find_setting(win, lambda c: c.get("label") == "Reset to default" and c.get("group") == "row:font_ligatures")
        win.click_box(reset["box"])
        if not wait_for(lambda: "font_ligatures" not in config_json(win), LIVE_SECONDS):
            wrong.append("after Reset config.json still has font_ligatures")
        close_settings(win)
        win.send(0, "clear\n")
        time.sleep(0.5)
        off, _, _ = line_problems(win, "off")
        wrong += [f"after Reset: {w}" for w in off]
    check("T7", not wrong, "; ".join(wrong))


def guarded(numbers, run):
    try:
        run()
    except Exception as error:  # a crash fails the checks, never passes them
        for number in numbers:
            check(number, False, f"stopped: {type(error).__name__}: {error}")


def main():
    if unknown := [ONLY] if ONLY and ONLY not in NAMES else []:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else ([FAULTS[FAULT]] if FAULT else list(NAMES))
    if "T2" in chosen:
        guarded(["T2"], t2)
    if not APP.is_file() and any(n != "T2" for n in chosen):
        for number in chosen:
            check(number, False, f"no boltty at {APP}")
    else:
        if "T1" in chosen:
            guarded(["T1"], lambda: window({}, t1))
        if "T3" in chosen:
            guarded(["T3"], lambda: window({"font_family": "Fira Code", "font_size": LIGATURE_SIZE}, t3))
        wanted = [n for n in ("T4", "T5", "T6") if n in chosen]
        if wanted:
            guarded(wanted, lambda: window(
                {"font_family": "Fira Code", "font_size": LIGATURE_SIZE, "font_ligatures": True}, t4_to_t6))
        if "T7" in chosen:
            guarded(["T7"], lambda: window({"font_family": "Fira Code", "font_size": LIGATURE_SIZE}, t7))
    passed = all(results.get(n) for n in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
