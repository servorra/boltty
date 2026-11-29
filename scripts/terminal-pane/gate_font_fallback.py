#!/usr/bin/env python3
"""Gate for the terminal's fonts: the default face is the bundled JetBrains Mono, and a character the terminal font
lacks is drawn from a font that has it (Nerd Font icons, powerline symbols), fitted to its cell; a box only when no
installed font has it.

Usage: gate_font_fallback.py [--app PATH] [--only F1|F2|...] [--fault NAME] [--keep]

Each window is boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui, built with control-faults)
in the side tabs harness (scripts/side-tabs/side_window.py) at scale 1, with fonts the gate controls: a private
FONTCONFIG_FILE (written in the work folder) whose only font folder is a fixture folder made at run time from the
repository's assets/fonts: JetBrains Mono (four faces), DejaVu Sans Mono and Inter Regular (F6's window: DejaVu Sans
Mono alone). No Nerd Font is in it: Nerd Font icons come from the Symbols Nerd Font Mono that Boltty bundles
(assets/fonts/SymbolsNerdFontMono-Regular.ttf, from Nerd Fonts' symbols-only release, Marc's decision of 2026-11-27)
and always puts in the terminal's fallback list. The fonts.conf names the folder, a cache folder in the work folder,
and an alias making `monospace` prefer the face each window asks for (below).

Record contract (to go into scripts/window-chrome/RECORD.md): the landmark `pane-text` gains the fields "font_family"
(the family the pane's text is drawn with, as resolved: the named one, or "JetBrains Mono" when none is named or the
named one is not installed)
and "cell_width" (one cell's width in device px, from the primary face).

The test line: the gate types into the pane `printf '\\uf31a  \\ue0b0  \\U000f0000  A  \\u265e\\n'` (bash's printf),
which puts U+F31A (a Nerd Font icon: only the bundled symbols font has it), U+E0B0 (a powerline arrow, which JetBrains
Mono has), U+F0000 (Supplementary Private Use A, which no font has), "A", and U+265E (a chess knight: of the fixture's
fonts only DejaVu Sans Mono has it, so it must come through fontconfig's per-glyph fallback) in columns 0, 3, 6, 9 and
12 of one row, with blank columns between. Cells are found from pane-text: its box's x, the cell width, and the row's
top from its row_tops; the row is the screen line (owner API v4 screen) holding the output.

A cell's ink is its pixels differing from the pane background by more than 24 on a channel.

Expected results, fixed before the run (seconds are the longest wait). A glyph is "drawn" when its cell has at least
20 ink pixels and is not drawn as the .notdef box every face draws for a character it lacks, the shape of the U+F0000
cell (same shape: ink cropped to its bounding box the same size within 1 px and overlapping with intersection over
union above 0.6).
  F1 nerd-glyph   window A (font_family "JetBrains Mono", monospace -> JetBrains Mono): U+F31A and U+E0B0 are
                  drawn, from the bundled symbols font and JetBrains Mono, though fontconfig holds no Nerd Font; the
                  U+F0000 cell has ink (the box shows).
  F2 cell-fit     window A: the ink of U+F31A and U+E0B0 lies within their own cell: columns 1, 2, 4 and 5 of that
                  row have no ink (1 px of slack each side).
  F3 ascii        window A: pane-text's font_family is "JetBrains Mono" and its cell_width is JetBrains Mono's
                  9.6 px at 16 px (advance 600/1000 em), within 0.05; the "A" cell has at least 20 ink pixels.
  F4 default      With no font_family the terminal uses the bundled JetBrains Mono, whatever fontconfig's monospace is
                  (Marc's decision of 2026-11-28; until then the default followed fontconfig's monospace). Window B (no
                  font_family, monospace -> DejaVu Sans Mono): font_family "JetBrains Mono", not the system monospace,
                  cell_width 9.6 within 0.05, and no notice. Window C (no font_family, monospace -> Inter, a
                  proportional face): the same.
  F5 missing      window D (font_family "No Such Mono Gate", monospace -> DejaVu Sans Mono): within 5 s the status
                  line's notice (landmark "notice") holds exactly `font_family "No Such Mono Gate" is not installed,
                  so the terminal uses JetBrains Mono; install that font, or choose an installed one in Settings >
                  Appearance`; font_family "JetBrains Mono"; and U+F31A is drawn (the fallback works).
  F6 fontconfig   window A: U+265E is drawn (found through fontconfig, from DejaVu Sans Mono). Window A's monospace
                  is its primary face, so the system monospace adds no face to the fallback list and DejaVu Sans Mono
                  (installed, but neither the primary nor the monospace) can only come through fontconfig's per-glyph
                  lookup. Window E (font_family
                  "DejaVu Sans Mono", a fontconfig holding DejaVu Sans Mono alone): U+F31A is still drawn, by the
                  bundled symbols font alone.
  F8 text beside window A's fonts with fontconfig's monospace -> DejaVu Sans Mono (bundled JetBrains Mono primary;
     a fallback   DejaVu, which has digits and letters, is the system monospace, as on a desktop): the shell prints four
                  lines, ` 20 <U+F31A>18133
                  gpt-4.1 Iris` (the icon from the bundled symbols font), the same with U+265E (only DejaVu has it,
                  found through fontconfig), the same with U+01C4 (through fontconfig's per-character lookup: of the fixture's
                  fonts only Iosevka-Regular.ttf, added to it and not in the fallback list, has it; this is the path
                  that paints a run character by character) and the same text with a space in the icon's place, so
                  every other character is in the same column on all four. Each icon line against the
                  plain line: For every column but the icon's: the two cells' ink is the same shape (each
                  cell's ink mask, in the cell's own coordinates, overlaps the other's with an intersection over union
                  above 0.6), its bounding box's top and bottom are within 1 device px of each other (the same
                  baseline and size: no glyph raised or shrunk), and its left and right within 1 px (no glyph moved
                  or centred); a blank column has no ink on either line (1 px of slack each side). The icon's cell is
                  drawn (at least 20 ink pixels) and stays in its own cell: its neighbouring columns must match the
                  plain line as above (F1 and F2 judge the icon's own shape and fit).
  F9 the same     as F8, with the system's JetBrainsMono Nerd Font as the primary face (font_family "JetBrainsMono
     with Nerd    Nerd Font, the file from /usr/share/fonts/TTF, JetBrainsMonoNerdFont-Regular.ttf, copied into the
     primary      fixture), which has the icon itself.
  F10 styles at  Marc's set-up (2026-11-28) with the system Nerd Font chosen (the default is now the bundled JetBrains
      a fraction  Mono; a user who picks the system Nerd Font must still get correct digits): scale 1.6
      of scale    (GPUI_X11_SCALE_FACTOR), font_family "JetBrainsMono Nerd Font" and fontconfig's monospace -> it (the
                  system's non-Mono "Nerd Font" variant, its four faces from /usr/share/fonts/TTF copied into the
                  fixture), then Noto
                  Naskh Arabic and Noto Color Emoji, in that order, as Marc's fc-match -s monospace has them (both hold
                  the digits; their files copied from /usr/share/fonts/noto at run time). The shell
                  prints `PH315-55 gpt-4.1 !20 ?18133` in bold, then plain, then both again with ` U+265E` after them
                  (a character the terminal font lacks, found through fontconfig, so those two lines take the
                  per-character path where Marc's digits went wrong). Every glyph of the text (the knight's own cell
                  aside) is judged against the font file it comes from (JetBrainsMonoNerdFont-Bold.ttf for the bold
                  lines, -Regular.ttf for the plain ones), its outline's bounds read with fontTools and scaled by k, the cell
                  width over "m"'s advance (600 units): its ink's left and right edges lie within 1.5 device px of
                  the cell's left plus xMin x k and xMax x k (no glyph centred or narrowed), and its ink's top and
                  bottom within 1.5 device px of the line's "P" top plus (P's yMax - its yMax) x k and P's bottom plus
                  (P's yMin - its yMin) x k (no glyph raised or shrunk: digits are as tall as capitals).
  F7 notice       NOTICE's bundled fonts list has an entry naming "Symbols Nerd Font Mono" and "Nerd Fonts", the
                  licences "MIT" and "SIL Open Font License 1.1", the licence file assets/fonts/LICENSE-NerdFonts.txt
                  (which exists and is not empty), and "sha256 " followed by 64 hex digits equal to the sha256 of
                  assets/fonts/SymbolsNerdFontMono-Regular.ttf.

Every window has font_size 16 written out.

Prints one "PASS Fn name" or "FAIL Fn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults,
each must fail exactly its check. The window's go in BOLTTY_CONTROL_FAULT; notice-stale-hash is the gate's own, which
makes F7 hash the font file with one byte added, as if the font had been swapped without NOTICE being updated:
  bundled-symbols-dropped    the bundled symbols font is left out of the fallback list           -> F1
  fallback-unscaled          a fallback glyph keeps its own width, not fitted to the cell         -> F2
  fallback-as-primary        a fallback face draws ASCII too                                      -> F3
  default-uses-fontconfig    with no font_family fontconfig's monospace is the terminal font and in   -> F4
                             the fallback list (the old default)
  missing-font-no-fallback   with a missing named font, no fallback is asked                      -> F5
  no-glyph-fallback          fontconfig is never asked for a face that has the character          -> F6
  notice-stale-hash          (gate) the font file hashed with one byte added                      -> F7

Not a fault of this gate: fit-primary-glyphs (the window plants it: the old has-test that shapes a character alone and
compares the face the shaper picked, behind Marc's raised and small digits of 2026-11-28). Under Xvfb no fixture here
reproduces that case: on dev.19 and with the fault on, F8 and F10 pass, the knight lines with Marc's fallback chain
included (checked 2026-11-28). The question stays open on the ledger, for Marc's own control record.
"""

import hashlib
import os
import re
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from side_window import SideWindow  # noqa: E402
from chrome_harness import Fail, RealWindow, until  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
FIXED_PATH = "/usr/bin:/bin"
SYMBOLS = REPO / "assets/fonts/SymbolsNerdFontMono-Regular.ttf"
NERD_LICENCE = REPO / "assets/fonts/LICENSE-NerdFonts.txt"
NOTICE = REPO / "NOTICE"
BUNDLED = REPO / "assets/fonts"
FIXTURE_FONTS = [
    "JetBrainsMono-Regular.ttf",
    "JetBrainsMono-Bold.ttf",
    "JetBrainsMono-Italic.ttf",
    "JetBrainsMono-BoldItalic.ttf",
    "DejaVuSansMono.ttf",
    "Inter-Regular.ttf",
]
INK = 24
MIN_INK = 20
JETBRAINS_CELL = 9.6
CELL_TOLERANCE = 0.05
MISSING_FAMILY = "No Such Mono Gate"
MISSING_SENTENCE = (
    f'font_family "{MISSING_FAMILY}" is not installed, so the terminal uses JetBrains Mono; install that font, or '
    "choose an installed one in Settings > Appearance"
)
TEST_LINE = "printf '\\uf31a  \\ue0b0  \\U000f0000  A  \\u265e\\n'\n"
COLUMNS = {"nerd": 0, "powerline": 3, "missing": 6, "ascii": 9, "knight": 12}

NAMES = {
    "F1": "nerd-glyph",
    "F2": "cell-fit",
    "F3": "ascii",
    "F4": "default",
    "F5": "missing",
    "F6": "fontconfig",
    "F7": "notice",
    "F8": "text-beside-fallback",
    "F9": "nerd-primary",
    "F10": "styles-at-1.6",
}
FAULTS = {
    "bundled-symbols-dropped": "F1",
    "fallback-unscaled": "F2",
    "fallback-as-primary": "F3",
    "default-uses-fontconfig": "F4",
    "missing-font-no-fallback": "F5",
    "no-glyph-fallback": "F6",
    "notice-stale-hash": "F7",
}
results = {}


def check(number, passed, why=""):
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def fonts_conf(work, monospace, names=None, extra=()):
    """A private fontconfig: the fixture fonts (or `names` of them) and the font files `extra` only, a cache in the
    work folder, and `monospace` -> `monospace`."""
    fonts = work / "fonts"
    fonts.mkdir(parents=True, exist_ok=True)
    for name in names or FIXTURE_FONTS:
        shutil.copy(BUNDLED / name, fonts / name)
    for path in extra:
        shutil.copy(path, fonts / Path(path).name)
    conf = work / "fonts.conf"
    conf.write_text(
        '<?xml version="1.0"?>\n<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">\n<fontconfig>\n'
        f"  <dir>{fonts}</dir>\n  <cachedir>{work / 'fontcache'}</cachedir>\n"
        "  <alias binding=\"same\"><family>monospace</family><prefer>"
        + "".join(f"<family>{name}</family>" for name in ([monospace] if isinstance(monospace, str) else monospace))
        + "</prefer></alias>\n"
        "</fontconfig>\n",
        encoding="utf-8",
    )
    return conf


def config_writer(family):
    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        path = work / "config.xml"
        line = f"  <font_family>{family}</font_family>\n" if family else ""
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <new_window_panes>1</new_window_panes>\n'
            "  <restore_layout>false</restore_layout>\n  <command_input>classic</command_input>\n"
            f"{line}  <font_size>16</font_size>\n</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


class ScaledWindow(SideWindow):
    """A SideWindow at another scale than 1 (the side tabs harness fixes 1)."""

    def __init__(self, scale, work, app, config, fault=None, extra_env=None, keep=False, config_file=None):
        # SideWindow sets GPUI_X11_SCALE_FACTOR 1 and adds extra_env after it.
        self.extra_env = {**(extra_env or {}), "GPUI_X11_SCALE_FACTOR": f"{scale:g}"}
        self.config_file = config_file
        self.screen_size = None
        RealWindow.__init__(self, scale, work, app, config, fault, keep)


def window(family, monospace, step, names=None, extra=(), scale=1):
    work = Path(tempfile.mkdtemp(prefix="boltty-fonts-"))
    try:
        conf = fonts_conf(work / "fc", monospace, names, extra)
        make = SideWindow if scale == 1 else (lambda *args, **kwargs: ScaledWindow(scale, *args, **kwargs))
        win = make(
            work,
            APP,
            {},
            fault=FAULT,
            extra_env={"SHELL": "/bin/bash", "PATH": FIXED_PATH, "FONTCONFIG_FILE": str(conf)},
            keep=KEEP,
            config_file=config_writer(family),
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


def notice(win):
    return (win.landmark_lines("notice").get(0) or {}).get("text") or ""


def test_cells(win):
    """Types the test line and returns {name: cell pixels (numpy array)} and the background, or raises Fail."""
    pane = win.pane_of(0)
    win.send(0, TEST_LINE)
    holder = {}

    def found():
        screen = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)
        for row, line in enumerate(screen.get("lines") or []):
            text = line if isinstance(line, str) else line.get("text", "")
            if "\uf31a" in text and "\u265e" in text and "printf" not in text:
                holder["row"] = row
                return True
        return False

    until(found, "the test line on screen", 8)
    time.sleep(0.5)
    text = pane_text(win)
    box = text.get("box")
    cell = text.get("cell_width")
    tops = text.get("row_tops") or []
    if not box or not cell or holder["row"] >= len(tops):
        raise Fail(f"pane-text has no box, cell_width or row top for row {holder['row']}: {text}")
    height = round(tops[1] - tops[0]) if len(tops) > 1 else round(cell * 2)
    y0 = round(box[1] + tops[holder["row"]])
    image = win.shot("cells")
    background = image[y0 + height // 2, box[0] + int(cell * 1.5)]
    cells = {}
    for name, column in {**COLUMNS, "gap1": 1, "gap2": 2, "gap4": 4, "gap5": 5}.items():
        x0 = box[0] + round(column * cell)
        x1 = box[0] + round((column + 1) * cell)
        if name.startswith("gap"):
            # A blank column next to a glyph: 1 px of slack each side for the glyph's own anti-aliased edge.
            x0, x1 = x0 + 1, x1 - 1
        cells[name] = image[y0 : y0 + height, x0:x1]
    return cells, background


def ink(cell, background):
    import numpy as np

    return int((np.abs(cell.astype(int) - background.astype(int)).max(axis=2) > INK).sum())


def ink_mask(cell, background):
    import numpy as np

    return np.abs(cell.astype(int) - background.astype(int)).max(axis=2) > INK


def is_box(cell, box_cell, background):
    """Whether `cell` draws the same shape as `box_cell` (the .notdef box): their ink cropped to its bounding box is
    the same size within 1 px and overlaps with an intersection over union above 0.6. Comparing shapes rather than
    pixel values ignores the different sub-pixel offsets of cells at fractional x positions."""
    import numpy as np

    def cropped(mask):
        rows, cols = np.nonzero(mask)
        if rows.size == 0:
            return None
        return mask[rows.min() : rows.max() + 1, cols.min() : cols.max() + 1]

    a, b = cropped(ink_mask(cell, background)), cropped(ink_mask(box_cell, background))
    if a is None or b is None:
        return False
    if abs(a.shape[0] - b.shape[0]) > 1 or abs(a.shape[1] - b.shape[1]) > 1:
        return False
    h, w = min(a.shape[0], b.shape[0]), min(a.shape[1], b.shape[1])
    a, b = a[:h, :w], b[:h, :w]
    union = (a | b).sum()
    return bool(union) and (a & b).sum() / union > 0.6


def glyph_problems(cells, background, which):
    wrong = []
    nerd_ink = ink(cells[which], background)
    if nerd_ink < MIN_INK:
        wrong.append(f"{which}: {nerd_ink} ink pixels, want at least {MIN_INK}")
    if is_box(cells[which], cells["missing"], background):
        wrong.append(f"{which}: drawn as the .notdef box (the U+F0000 cell's shape)")
    return wrong


def window_a(win):
    cells, background = test_cells(win)
    text = pane_text(win)
    f1 = glyph_problems(cells, background, "nerd") + glyph_problems(cells, background, "powerline")
    if ink(cells["missing"], background) < MIN_INK:
        f1.append("the U+F0000 cell shows no .notdef box")
    check("F1", not f1, "; ".join(f1))
    f2 = [f"column {name[3:]} has {ink(cells[name], background)} ink pixels" for name in ("gap1", "gap2", "gap4", "gap5")
          if ink(cells[name], background)]
    check("F2", not f2, "; ".join(f2) + " (a glyph spills out of its cell)")
    f3 = []
    if text.get("font_family") != "JetBrains Mono":
        f3.append(f"font_family {text.get('font_family')!r}, want 'JetBrains Mono'")
    if text.get("cell_width") is None or abs(float(text["cell_width"]) - JETBRAINS_CELL) > CELL_TOLERANCE:
        f3.append(f"cell_width {text.get('cell_width')!r}, want {JETBRAINS_CELL}")
    if ink(cells["ascii"], background) < MIN_INK:
        f3.append("the 'A' cell has no ink")
    check("F3", not f3, "; ".join(f3))
    return glyph_problems(cells, background, "knight")


PAIR_TEXT = " 20 \uf31a18133 gpt-4.1 Iris"
PAIR_PLAIN = " 20  18133 gpt-4.1 Iris"
# Four lines: the icon from the bundled symbols font, the knight from the system monospace in the fallback list,
# U+01C4 through fontconfig's per-character lookup (of the fixture's fonts only Iosevka, which is not in the list,
# has it: the path that paints a run character by character), and the plain text.
PAIR_LINE = (
    "printf ' 20 \\uf31a18133 gpt-4.1 Iris\\n 20 \\u265e18133 gpt-4.1 Iris\\n 20 \\u01c418133 gpt-4.1 Iris\\n"
    " 20  18133 gpt-4.1 Iris\\n'\n"
)
LOOKUP_FONT = "Iosevka-Regular.ttf"
ICON_COLUMN = 4
SYSTEM_NERD = Path("/usr/share/fonts/TTF/JetBrainsMonoNerdFont-Regular.ttf")


def pair_problems(win):
    """F8's comparison: the icon line's cells against the plain line's, column by column."""
    import numpy as np

    pane = win.pane_of(0)
    win.send(0, PAIR_LINE)
    holder = {}

    def found():
        screen = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)
        lines = [line if isinstance(line, str) else line.get("text", "") for line in screen.get("lines") or []]
        rows = [i for i, text in enumerate(lines) if "18133 gpt-4.1 Iris" in text and "printf" not in text]
        # The output's four lines are the last ones holding the text: the command line, which wraps, may hold it too.
        last = rows[-4:]
        if len(last) == 4 and last[3] == last[0] + 3:
            holder["rows"] = last
            return True
        return False

    until(found, "the four lines on screen", 8)
    time.sleep(0.5)
    text = pane_text(win)
    box, cell, tops = text.get("box"), text.get("cell_width"), text.get("row_tops") or []
    symbol_row, knight_row, lookup_row, plain_row = holder["rows"]
    if not box or not cell or plain_row >= len(tops):
        raise Fail(f"pane-text has no box, cell_width or row tops for rows {holder['rows']}: {text}")
    height = round(tops[1] - tops[0]) if len(tops) > 1 else round(cell * 2)
    image = win.shot("pair")

    def cell_of(row, column):
        y0 = round(box[1] + tops[row])
        x0 = box[0] + round(column * cell)
        x1 = box[0] + round((column + 1) * cell)
        return image[y0 : y0 + height, x0:x1]

    background = image[round(box[1] + tops[plain_row]) + height // 2, box[0] + box[2] - max(4, round(cell))]

    def bounds(mask):
        rows, cols = np.nonzero(mask)
        return None if rows.size == 0 else (rows.min(), rows.max(), cols.min(), cols.max())

    wrong = []
    for icon_row, which in ((symbol_row, "U+F31A line"), (knight_row, "U+265E line"), (lookup_row, "U+01C4 line")):
        wrong += [f"{which}: {w}" for w in compare_rows(icon_row, plain_row, cell_of, background, bounds)]
        icon = cell_of(icon_row, ICON_COLUMN)
        if ink(icon, background) < MIN_INK:
            wrong.append(f"{which}: the icon's cell has {ink(icon, background)} ink pixels, want at least {MIN_INK}")
    return wrong


def compare_rows(icon_row, plain_row, cell_of, background, bounds):
    """Every column but the icon's, on the icon line against the plain line (F8's terms)."""
    wrong = []
    for column, char in enumerate(PAIR_PLAIN):
        if column == ICON_COLUMN:
            continue
        a, b = cell_of(icon_row, column), cell_of(plain_row, column)
        width = min(a.shape[1], b.shape[1])
        ma, mb = ink_mask(a[:, :width], background), ink_mask(b[:, :width], background)
        if char == " ":
            inner = slice(1, max(1, width - 1))
            if ma[:, inner].any() or mb[:, inner].any():
                wrong.append(f"blank column {column} has ink ({int(ma[:, inner].sum())} on the icon line)")
            continue
        ba, bb = bounds(ma), bounds(mb)
        if ba is None or bb is None:
            wrong.append(f"column {column} {char!r}: no ink on the {'icon' if ba is None else 'plain'} line")
            continue
        union = (ma | mb).sum()
        overlap = (ma & mb).sum() / union if union else 0.0
        top, bottom = abs(int(ba[0]) - int(bb[0])), abs(int(ba[1]) - int(bb[1]))
        left, right = abs(int(ba[2]) - int(bb[2])), abs(int(ba[3]) - int(bb[3]))
        if overlap <= 0.6 or top > 1 or bottom > 1 or left > 1 or right > 1:
            wrong.append(
                f"column {column} {char!r}: overlap {overlap:.2f}, top/bottom off by {top}/{bottom} px, "
                f"left/right off by {left}/{right} px"
            )
    return wrong


STYLE_TEXT = "PH315-55 gpt-4.1 !20 ?18133"
# Bold, plain, then the same two with U+265E after the text: a character the terminal font lacks (found through
# fontconfig), which sends each of those lines down the per-character path, where the digits meet the fallback chain.
STYLE_LINE = (
    "printf '\\e[1mPH315-55 gpt-4.1 !20 ?18133\\e[0m\\nPH315-55 gpt-4.1 !20 ?18133\\n"
    "\\e[1mPH315-55 gpt-4.1 !20 ?18133 \\u265e\\e[0m\\nPH315-55 gpt-4.1 !20 ?18133 \\u265e\\n'\n"
)
SYSTEM_NERD_FACES = [SYSTEM_NERD.with_name(f"JetBrainsMonoNerdFont-{face}.ttf") for face in
                     ("Regular", "Bold", "Italic", "BoldItalic")]
# Marc's fontconfig after the Nerd Font (fc-match -s monospace, 2026-11-28): Noto Naskh Arabic, then Noto Color Emoji,
# both holding the digits 0 to 9 (OFL-1.1, noto-fonts and noto-fonts-emoji; copied into the fixture at run time only).
MARC_FALLBACKS = ["Noto Naskh Arabic", "Noto Color Emoji"]
MARC_FALLBACK_FILES = [
    Path("/usr/share/fonts/noto/NotoNaskhArabic-Regular.ttf"),
    Path("/usr/share/fonts/noto/NotoNaskhArabic-Bold.ttf"),
    Path("/usr/share/fonts/noto/NotoColorEmoji.ttf"),
]
F10_SCALE = 1.6


def glyph_bounds(path, text):
    """{character: (xMin, yMin, xMax, yMax)} of each character's outline in `path`, font units; None for a blank."""
    from fontTools.pens.boundsPen import BoundsPen
    from fontTools.ttLib import TTFont

    font = TTFont(path, lazy=True)
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    out = {}
    for char in set(text):
        pen = BoundsPen(glyphs)
        glyphs[cmap[ord(char)]].draw(pen)
        out[char] = pen.bounds
    return out


def style_problems(win):
    """F10: each glyph of the bold and the plain line against its own font file's outline."""
    import numpy as np

    pane = win.pane_of(0)
    win.send(0, STYLE_LINE)
    holder = {}

    def found():
        screen = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)
        lines = [line if isinstance(line, str) else line.get("text", "") for line in screen.get("lines") or []]
        rows = [i for i, text in enumerate(lines) if "gpt-4.1 !20" in text and "printf" not in text]
        # The output is the last four such lines: the command line, which wraps, may hold the text too.
        last = rows[-4:]
        if len(last) == 4 and last[3] == last[0] + 3:
            holder["rows"] = last
            return True
        return False

    until(found, "the four lines on screen", 8)
    time.sleep(0.5)
    text = pane_text(win)
    box, cell, tops = text.get("box"), text.get("cell_width"), text.get("row_tops") or []
    if not box or not cell or holder["rows"][3] >= len(tops):
        raise Fail(f"pane-text has no box, cell_width or row tops: {text}")
    height = round(tops[1] - tops[0]) if len(tops) > 1 else round(cell * 2)
    image = win.shot("styles")
    background = image[round(box[1] + tops[holder["rows"][1]]) + height // 2, box[0] + box[2] - max(4, round(cell))]
    k = float(cell) / 600
    wrong = []
    for row, face, name in zip(
        holder["rows"], ("Bold", "Regular", "Bold", "Regular"), ("bold", "plain", "bold + U+265E", "plain + U+265E")
    ):
        bounds = glyph_bounds(SYSTEM_NERD.with_name(f"JetBrainsMonoNerdFont-{face}.ttf"), STYLE_TEXT.replace(" ", ""))
        y0 = round(box[1] + tops[row])
        ink_of = {}
        for column, char in enumerate(STYLE_TEXT):
            if char == " ":
                continue
            left_px = box[0] + column * float(cell)
            # The cell alone: a wider crop would take in the neighbours' ink.
            x0, x1 = int(left_px), int(left_px + float(cell) + 0.999)
            mask = ink_mask(image[y0 : y0 + height, x0:x1], background)
            rows, cols = np.nonzero(mask)
            if rows.size == 0:
                wrong.append(f"{name} column {column} {char!r}: no ink")
                continue
            ink_of[column] = (x0 + cols.min(), x0 + cols.max() + 1, y0 + rows.min(), y0 + rows.max() + 1)
        if 0 not in ink_of:
            continue
        p_top, p_bottom = ink_of[0][2], ink_of[0][3]
        px_min, py_min, px_max, py_max = bounds["P"]
        for column, (left, right, top, bottom) in sorted(ink_of.items()):
            char = STYLE_TEXT[column]
            x_min, y_min, x_max, y_max = bounds[char]
            cell_left = box[0] + column * float(cell)
            want = (cell_left + x_min * k, cell_left + x_max * k, p_top + (py_max - y_max) * k, p_bottom + (py_min - y_min) * k)
            got = (left, right, top, bottom)
            off = [abs(g - w) for g, w in zip(got, want)]
            if max(off) > 1.5:
                wrong.append(
                    f"{name} column {column} {char!r}: ink left/right/top/bottom {tuple(int(g) for g in got)}, "
                    f"want {tuple(round(w, 1) for w in want)}"
                )
    return wrong


def default_problems(win, family, cell):
    text = pane_text(win)
    wrong = []
    if text.get("font_family") != family:
        wrong.append(f"font_family {text.get('font_family')!r}, want {family!r}")
    if text.get("cell_width") is None or abs(float(text["cell_width"]) - cell) > CELL_TOLERANCE:
        wrong.append(f"cell_width {text.get('cell_width')!r}, want {cell:.3f}")
    if notice(win):
        wrong.append(f"a notice shows: {notice(win)!r}")
    return wrong


def window_d(win):
    wrong = []
    deadline = time.monotonic() + 5
    while MISSING_SENTENCE not in notice(win) and time.monotonic() < deadline:
        time.sleep(0.2)
    if notice(win) != MISSING_SENTENCE:
        wrong.append(f"notice {notice(win)!r}, want the missing-font sentence")
    if pane_text(win).get("font_family") != "JetBrains Mono":
        wrong.append(f"font_family {pane_text(win).get('font_family')!r}, want 'JetBrains Mono'")
    cells, background = test_cells(win)
    wrong += glyph_problems(cells, background, "nerd")
    return wrong


def window_e(win):
    cells, background = test_cells(win)
    return glyph_problems(cells, background, "nerd")


def f7():
    wrong = []
    try:
        data = SYMBOLS.read_bytes()
    except OSError:
        check("F7", False, f"{SYMBOLS.relative_to(REPO)} is missing")
        return
    if FAULT == "notice-stale-hash":
        data += b"\0"
    digest = hashlib.sha256(data).hexdigest()
    notice_text = NOTICE.read_text(encoding="utf-8") if NOTICE.is_file() else ""
    entry = next((block for block in re.split(r"\n(?=- )", notice_text) if "Symbols Nerd Font Mono" in block), "")
    if not entry:
        wrong.append("NOTICE has no entry naming Symbols Nerd Font Mono")
    for needed in ("Nerd Fonts", "MIT", "SIL Open Font License 1.1", "assets/fonts/LICENSE-NerdFonts.txt"):
        if entry and needed not in entry:
            wrong.append(f"its entry does not name {needed!r}")
    recorded = re.search(r"sha256 ([0-9a-f]{64})", entry)
    if not recorded:
        wrong.append("its entry records no sha256")
    elif recorded.group(1) != digest:
        wrong.append(f"recorded sha256 {recorded.group(1)} differs from the file's {digest}")
    if not NERD_LICENCE.is_file() or not NERD_LICENCE.read_text(encoding="utf-8", errors="replace").strip():
        wrong.append("assets/fonts/LICENSE-NerdFonts.txt is missing or empty")
    check("F7", not wrong, "; ".join(wrong))


def guarded(numbers, run):
    try:
        run()
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        for number in numbers:
            if number not in results:
                check(number, False, f"stopped: {error}")


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(NAMES)
    knight = []
    if any(n in chosen for n in ("F1", "F2", "F3", "F6")):
        def a():
            knight.extend(window("JetBrains Mono", "JetBrains Mono", window_a) or [])
            knight.append(None)
        guarded([n for n in ("F1", "F2", "F3", "F6") if n in chosen], a)
    if "F6" in chosen and "F6" not in results:
        def f6():
            wrong = [w for w in knight if w]
            if None not in knight:
                wrong.append("window A did not run")
            alone = window("DejaVu Sans Mono", "DejaVu Sans Mono", window_e, names=["DejaVuSansMono.ttf"])
            wrong += [f"DejaVu alone: {w}" for w in alone]
            check("F6", not wrong, "; ".join(wrong))
        guarded(["F6"], f6)
    if "F7" in chosen:
        guarded(["F7"], f7)
    if "F10" in chosen:
        def f10():
            files = SYSTEM_NERD_FACES + MARC_FALLBACK_FILES
            missing = [str(p) for p in files if not p.is_file()]
            if missing:
                check("F10", False, f"not installed on this machine: {missing}")
                return
            wrong = window("JetBrainsMono Nerd Font", ["JetBrainsMono Nerd Font", *MARC_FALLBACKS], style_problems, extra=files,
                           scale=F10_SCALE)
            check("F10", not wrong, f"{len(wrong)} glyphs off: " + "; ".join(wrong[:5]))
        guarded(["F10"], f10)
    if "F8" in chosen:
        def f8():
            # The system monospace (DejaVu Sans Mono, which has digits and letters) sits in the fallback list after
            # the primary, as on a desktop: a character shaped alone can come back from it.
            wrong = window("JetBrains Mono", "DejaVu Sans Mono", pair_problems, extra=[BUNDLED / LOOKUP_FONT])
            check("F8", not wrong, "; ".join(wrong[:6]))
        guarded(["F8"], f8)
    if "F9" in chosen:
        def f9():
            if not SYSTEM_NERD.is_file():
                check("F9", False, f"{SYSTEM_NERD} is not installed on this machine")
                return
            wrong = window(
                "JetBrainsMono Nerd Font", "DejaVu Sans Mono", pair_problems, extra=[SYSTEM_NERD, BUNDLED / LOOKUP_FONT]
            )
            check("F9", not wrong, "; ".join(wrong[:6]))
        guarded(["F9"], f9)
    if "F4" in chosen:
        def f4():
            # Marc, 2026-11-28: no font_family means the bundled JetBrains Mono, never the system monospace.
            wrong = window(None, "DejaVu Sans Mono", lambda win: default_problems(win, "JetBrains Mono", JETBRAINS_CELL))
            wrong += [f"proportional monospace: {w}" for w in
                      window(None, "Inter", lambda win: default_problems(win, "JetBrains Mono", JETBRAINS_CELL))]
            check("F4", not wrong, "; ".join(wrong))
        guarded(["F4"], f4)
    if "F5" in chosen:
        def f5():
            wrong = window(MISSING_FAMILY, "DejaVu Sans Mono", window_d)
            check("F5", not wrong, "; ".join(wrong))
        guarded(["F5"], f5)
    for number in chosen:
        if number not in results:
            check(number, False, "not run")
    passed = all(results.get(n) for n in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
