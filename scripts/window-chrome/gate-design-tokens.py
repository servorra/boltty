#!/usr/bin/env python3
"""Design token gate for boltty-gpui's window chrome: every interface size, radius, colour and text size comes from one
token module, and the window drawn on screen matches the rulebook's table.

Usage: gate-design-tokens.py [--sources PATH] [--scales 1] [--theme graphite-dark] [--app PATH] [--simulate]
                             [--fault NAME] [--keep]
Prints one line per check ("ok: ..." or "FAIL: <check> <expected> <observed>"), then "PASS: design tokens" when every
check passed. Exit status 0 only on PASS.

Retargeted from the calm window's gate (design-tokens branch). Every expected value comes from expected.py (the
rulebook's table and the Inter font files); nothing from the program under test.

Check 1, no loose numbers. In crates/boltty-gpui/src/*.rs outside tokens.rs (or the PATH given by --sources), outside
comments and test modules, a number literal given as a size, spacing, radius or text size, or a colour literal, is a
hit. gpui-ce builder calls count: .h(px(..)) .w .min_h .max_w .size .top .left .inset (size); .p .px .py .pt .m .mx
.mt .gap .gap_x (spacing); .rounded (radius, also rounded_sm and rounded_md); .text_size (text); the numbered forms
.p_2 .gap_4 .h_8; rgb(0x..) rgba(0x..) hsla(..) and "#rrggbb" (colour). A literal 0 is not a design value. Layout
arithmetic (.w(px(x / 2.0))) is not counted. A `// gate: allow <reason>` comment on the line exempts it; every
exemption is listed in the output. Expected: 0 hits.

Check 2, pixels match the table, on one window at each scale (default 1; 1200 x 800 logical px), read from the control
record's controls and landmarks (RECORD.md) and from screenshots; the tab names come from the scratch HOME (a folder
named HIH, so the active tab's label is "HIH", all flat-topped capitals):
  title-bar-height   40 +-1   the top of the first pane's edge in the pixels, less the pane gap
  title-bar-landmark 40 +-1   the record's title-bar box
  tab-height         28 +-1   the active tab's fill, edge rows counted by their border
  tab-radius          8 +-1   its corners, from the area missing in each corner (its fill and ring within 3 levels
                              counting whole)
  status-height      32 +-1   rows from the bottom to the line above the status line, found in the pixels
  pane-radius        14 +-1   a circle fitted to the first pane's top-left corner
  pane-border-alpha   9 %     the pane's left edge pixel against the rulebook's border over background, +-3 levels
  pane-gap, pane-margin 8 +-1 between the panes, and from the window's edge to the first pane
  text-ui-cap-height, text-status-cap-height, text-meta-cap-height  +-0.5 px, ink height of "HIH" in the active tab,
                     of the count digit in the status line and of the block meta text, against Inter's H
  selection-colour   a drag over the pane's first text row fills with the theme's selection colour, +-3 levels
The tab, status and meta heights and the selection need the landmarks of RECORD.md; a missing one fails its check.

Check 3, the token table: every token of TOKEN_TABLE below is in crates/boltty-gpui/src/tokens.rs (a number, or the
name of another token) with the value rulebook-tokens.json gives its entry. A value decided for the window and kept
outside the token module, or a token that drifts from its decision, fails. Expected: every entry equal.

Planted faults (--simulate --fault NAME; each must fail the check named):
  tab-too-tall    the tabs 2 px too tall (simulated window)           -> tab-height
  loose-literal   a `.rounded(px(9.))` in fixtures/loose-literal.rs  -> loose-numbers
  token-drift     fixtures/token-drift.rs over tokens.rs: an agent card 340 wide -> token-table
"""

import os
import re
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "floating"))
sys.path.insert(0, str(HERE.parent / "settings"))
import chrome_pixels as pixels  # noqa: E402
import expected as expected_values  # noqa: E402
import expected_floating  # noqa: E402
import expected_settings  # noqa: E402
from chrome_harness import Fail, RealWindow, until  # noqa: E402
from simulated_window import SimWindow  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
FAULTS = {
    "tab-too-tall": "tab-height",
    "loose-literal": "loose-numbers",
    "token-drift": "token-table",
    "pane-rounded": "pane-radius",  # the panes drawn with the old 14 px corners
    "palette-row-short": "palette-row-height",  # G3: a palette row 2 px short (--floating)
    "palette-text-big": "palette-row-cap-height",  # G3: palette row text 2 px too large (--floating)
    "find-field-short": "find-bar-field-height",  # G3: the find bar's field 2 px short (--floating)
    "row-padding": "settings-row-title-x",  # G4: every row's text 2 px too far right (--settings)
}
SIMULATE = "--simulate" in ARGS
if (
    SIMULATE
):  # a simulated window answers at once: pauses move a clock, they do not wait
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import virtual_clock

    virtual_clock.install()
FLOATING = "--floating" in ARGS  # G3: also measure the floating screens
# --screens a,b measures only those floating screens, for a part that brings one screen before the rest exist.
FLOATING_ONLY = set(arg("--screens", "").split(",")) - {""}
SETTINGS = "--settings" in ARGS  # G4: also measure the Settings window
KEEP = "--keep" in ARGS
SCALES = [float(v) for v in arg("--scales", "1").split(",")]
THEME = arg("--theme", "graphite-dark")
REPO = HERE.parents[1]
SOURCES = Path(
    arg(
        "--sources",
        HERE / "fixtures/loose-literal.rs"
        if FAULT == "loose-literal"
        else REPO / "crates/boltty-gpui/src",
    )
)
APP = Path(
    arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))
)
# The run's work folder: $BOLTTY_DESIGN_WORK, else a new one of its own made in main() (scripts/gate_work.py), so
# a module that only imports this gate (editor-pane/check_loose_numbers.py) makes no folder.
WORK = None
CONFIG = dict(
    restore_layout=False,
    # One pane, as the screens are defined: a second startup pane (new_window_panes, default 2, checked by the c5
    # gate) would take the keys from the first pane the checks type into.
    new_window_panes=1,
    startup_animation=False,
    history=False,
    animations=False,
    cursor_blink="off",
    theme="dark",
    # The agent picker's tools: two found on PATH and one that is not installed. Fake Tool, which the controls gate
    # fires, ends the shell of the pane it starts in, so the pane closes again and the window keeps one wide pane.
    agents=[
        dict(name="Fake Tool", command="sh -c 'kill -HUP $PPID'"),
        dict(name="Other Tool", command="true"),
        dict(name="Missing Tool", command="no-such-agent-t9"),
    ],
)
RESULTS = []  # (check, ok, expected, observed)


def record(check, ok, expected, observed):
    RESULTS.append((check, ok, expected, observed))
    print(
        f"ok: {check} {expected} {observed}"
        if ok
        else f"FAIL: {check} {expected} {observed}",
        flush=True,
    )


# ---------------------------------------------------------------- check 1: no loose numbers

NUM = r"(?:\d+\.\d*|\.\d+|\d+)(?:_?f32|_?f64)?"
ALLOW = re.compile(r"//\s*gate:\s*allow\s+(\S.*)$")
CALLS = {
    "size": (
        "h",
        "w",
        "min_h",
        "min_w",
        "max_h",
        "max_w",
        "size",
        "top",
        "left",
        "right",
        "bottom",
        "inset",
    ),
    "spacing": (
        "p",
        "px",
        "py",
        "pt",
        "pb",
        "pl",
        "pr",
        "m",
        "mx",
        "my",
        "mt",
        "mb",
        "ml",
        "mr",
        "gap",
        "gap_x",
        "gap_y",
    ),
    "radius": ("rounded", "rounded_t", "rounded_b", "rounded_l", "rounded_r"),
    "text": ("text_size",),
}
NUMBERED = re.compile(
    r"\.(p|px|py|pt|pb|pl|pr|m|mx|my|mt|mb|ml|mr|gap|gap_x|gap_y|h|w|size|min_h|min_w|max_h|max_w)_(\d+(?:_\d+)?)\("
)
NAMED_RADIUS = re.compile(r"\.rounded_(?:xs|sm|md|lg|xl|2xl|3xl)\(")
COLOUR = (
    re.compile(r"\b(?:rgb|rgba)\(\s*0x[0-9a-fA-F]+"),
    re.compile(r"\bhsla\(\s*" + NUM),
    re.compile(r'"#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?"'),
)


def source_files():
    if SOURCES.is_file():
        return [SOURCES]
    return sorted(p for p in SOURCES.rglob("*.rs") if p.name != "tokens.rs")


def kind_of_numbered(name):
    base = name
    for kind in ("size", "spacing"):
        if base in CALLS[kind]:
            return kind
    return "size"


def scan(texts):
    """Loose numbers in {path: source text}: (hits, exemptions), each a list of (path, line, kind, snippet or reason)."""
    hits, allowed = set(), []
    for path, text in texts.items():
        clean = strip_tests(strip_comments(text))
        original = text.splitlines()
        found = set()
        for kind, names in CALLS.items():
            pattern = re.compile(
                r"\.("
                + "|".join(names)
                + r")\(\s*(?:(?:px|rems|rem)\(\s*)?("
                + NUM
                + r")(?![\w.])"
            )
            for m in pattern.finditer(clean):
                if literal(m.group(2)):
                    found.add((clean.count("\n", 0, m.start()) + 1, kind))
        for m in NUMBERED.finditer(clean):
            if not literal(m.group(2).replace("_", ".")):
                continue  # .min_w_0(): a literal 0 is not a design value
            found.add(
                (clean.count("\n", 0, m.start()) + 1, kind_of_numbered(m.group(1)))
            )
        for m in NAMED_RADIUS.finditer(clean):
            found.add((clean.count("\n", 0, m.start()) + 1, "radius"))
        for pattern in COLOUR:
            for m in pattern.finditer(clean):
                found.add((clean.count("\n", 0, m.start()) + 1, "colour"))
        lines_with_hits = {line for line, _ in found}
        for m in re.finditer(r"\bpx\(\s*(" + NUM + r")\s*\)", clean):
            line = clean.count("\n", 0, m.start()) + 1
            if line not in lines_with_hits and literal(m.group(1)):
                found.add((line, "size"))
        for line, kind in found:
            comment = ALLOW.search(original[line - 1])
            if comment:
                allowed.append((path, line, kind, comment.group(1).strip()))
            else:
                hits.add((path, line, kind, original[line - 1].strip()[:110]))
    return sorted(hits), sorted(allowed)


def check_sources():
    files = source_files()
    if not files:
        record(
            "loose-numbers", False, "sources to scan", f"no .rs files under {SOURCES}"
        )
        return
    texts = {
        str(p.relative_to(REPO) if REPO in p.parents else p): p.read_text()
        for p in files
    }
    hits, allowed = scan(texts)
    for h in hits[:12]:
        print(f"  {h[0]}:{h[1]} {h[2]}: {h[3]}")
    if len(hits) > 12:
        print(f"  ... and {len(hits) - 12} more")
    for a in allowed:
        print(f"  allowed {a[0]}:{a[1]} {a[2]}: {a[3]}")
    by_kind = {
        k: sum(1 for h in hits if h[2] == k)
        for k in ("size", "spacing", "radius", "text", "colour")
    }
    summary = ", ".join(f"{v} {k}" for k, v in by_kind.items())
    record(
        "loose-numbers",
        not hits,
        "0",
        f"{len(hits)} ({summary}); {len(allowed)} allowed",
    )


# tokens.rs name -> (rulebook-tokens.json section, entry, field): the decided values the token module must hold.
TOKEN_TABLE = {
    "SETTINGS_CHANGED_DOT": ("settings", "changed_dot", "px"),
    "AI_MODEL_FIELD_WIDTH": ("settings", "ai_model_field_width", "px"),
    "HELP_PANEL_WIDTH": ("help_panel", "width", "px"),
    "AGENT_CARD_WIDTH": ("agent_cards", "width", "px"),
    "AGENT_CARD_RADIUS": ("agent_cards", "radius", "px"),
    "AGENT_CARDS_ABOVE_INPUT": ("agent_cards", "above_input", "px"),
    "AGENT_CARD_HEADER_HEIGHT": ("agent_cards", "header_height", "px"),
    "EDITOR_BAR_ITEM_HEIGHT": ("editor", "bar_item_height", "px"),
    "CODE_TEXT_MIX": ("editor", "code_text_mix", "value"),
    "EDITOR_TAB_STRIP_HEIGHT": ("editor", "tab_strip_height", "px"),
    "EDITOR_BREADCRUMB_HEIGHT": ("editor", "breadcrumb_height", "px"),
    "EDITOR_GUTTER_WIDTH": ("editor", "gutter_width", "px"),
    "EDITOR_GIT_BAR_WIDTH": ("editor", "git_bar_width", "px"),
    "EDITOR_NUMBERS_WIDTH": ("editor", "numbers_width", "px"),
    "EDITOR_FOLD_WIDTH": ("editor", "fold_width", "px"),
    "EDITOR_MARKS_WIDTH": ("editor", "marks_width", "px"),
    "EDITOR_BAR_HEIGHT": ("editor", "bar_height", "px"),
    "EDITOR_FIND_WIDTH": ("editor", "find_width", "px"),
    "EDITOR_FIND_FIELD_HEIGHT": ("editor", "find_field_height", "px"),
    "EDITOR_PROBLEMS_HEIGHT": ("editor", "problems_height", "px"),
    "EDITOR_PROBLEMS_HEADER": ("editor", "problems_header", "px"),
    "EDITOR_LIST_ROW_HEIGHT": ("editor", "problems_row", "px"),
    "EDITOR_COMPLETION_WIDTH": ("editor", "completion_width", "px"),
    "EDITOR_CARD_WIDTH": ("editor", "card_width_min", "px"),
    "EDITOR_REVIEW_BAR_HEIGHT": ("editor", "review_bar_height", "px"),
    "EDITOR_HUNK_BAND_HEIGHT": ("editor", "hunk_band_height", "px"),
}
TOKEN_CONST = re.compile(r"^pub const ([A-Z0-9_]+): f32 = ([A-Za-z0-9_.]+);", re.MULTILINE)


def token_values(text):
    """{name: value} of the token module's `pub const NAME: f32 = <number or NAME>;` lines, names resolved."""
    raw = dict(TOKEN_CONST.findall(text))
    values = {}

    def resolve(name, seen=()):
        expression = raw.get(name)
        if expression is None or name in seen:
            return None
        try:
            return float(expression)
        except ValueError:
            return resolve(expression, (*seen, name))

    for name in raw:
        value = resolve(name)
        if value is not None:
            values[name] = value
    return values


def check_token_table():
    table = expected_values.load_tokens()
    values = token_values((REPO / "crates/boltty-gpui/src/tokens.rs").read_text())
    if FAULT == "token-drift":
        values.update(token_values((HERE / "fixtures/token-drift.rs").read_text()))
    wrong = []
    for name, (section, entry, field) in TOKEN_TABLE.items():
        want = table.get(section, {}).get(entry, {}).get(field)
        got = values.get(name)
        if want is None:
            wrong.append(f"{section}.{entry} missing from rulebook-tokens.json")
        elif got is None:
            wrong.append(f"{name} not in tokens.rs (want {want})")
        elif abs(got - float(want)) > 1e-6:
            wrong.append(f"{name} {got:g} (want {want})")
    record("token-table", not wrong, f"{len(TOKEN_TABLE)} tokens as decided", "; ".join(wrong) or "all equal")


def blank(text):
    return re.sub(r"[^\n]", " ", text)


def skip_string(src, i):
    """Index just past the string or character literal starting at i (a lifetime counts as one character)."""
    if src[i] == '"':
        j = i + 1
        while j < len(src) and src[j] != '"':
            j += 2 if src[j] == "\\" else 1
        return j + 1
    m = re.match(r"'(\\.|[^\\'])'", src[i:])
    return i + (len(m.group(0)) if m else 1)


def strip_comments(src):
    out, i, n = [], 0, len(src)
    while i < n:
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(blank(src[i:j]))
            i = j
        elif src.startswith("/*", i):
            j = src.find("*/", i + 2)
            j = n if j < 0 else j + 2
            out.append(blank(src[i:j]))
            i = j
        elif src[i] in "\"'":
            j = skip_string(src, i)
            out.append(src[i:j])
            i = j
        else:
            out.append(src[i])
            i += 1
    return "".join(out)


def matching(src, i):
    """Index of the bracket closing the one at i, skipping string literals."""
    pairs = {"(": ")", "[": "]", "{": "}"}
    stack, j = [], i
    while j < len(src):
        c = src[j]
        if c in "\"'":
            j = skip_string(src, j)
            continue
        if c in pairs:
            stack.append(pairs[c])
        elif stack and c == stack[-1]:
            stack.pop()
            if not stack:
                return j
        j += 1
    return len(src) - 1


def strip_tests(src):
    """Blanks every item marked #[cfg(test)]: test fixtures are not interface values."""
    while True:
        k = src.find("#[cfg(test)]")
        if k < 0:
            return src
        b = src.find("{", k)
        semi = src.find(";", k)
        end = semi if 0 <= semi < b or b < 0 else matching(src, b)
        src = src[:k] + blank(src[k : end + 1]) + src[end + 1 :]


def split_args(text):
    out, depth, cur, i = [], 0, [], 0
    while i < len(text):
        c = text[i]
        if c in "\"'":
            j = skip_string(text, i)
            cur.append(text[i:j])
            i = j
            continue
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        if c == "," and depth == 0:
            out.append("".join(cur))
            cur = []
        else:
            cur.append(c)
        i += 1
    out.append("".join(cur))
    return [a.strip() for a in out]


def literal(arg):
    """The number an argument starts with, when it is a literal (possibly inside parentheses), else None."""
    m = re.match(r"[(\s]*(" + NUM + r")(?![\w.])", arg)
    return float(re.sub(r"_?f(32|64)$", "", m.group(1))) if m else None


# ---------------------------------------------------------------- check 2: the window

PIXEL_TOLERANCE = 3  # colour levels, from expected.py


def text_check(check, want, observed, tolerance):
    if observed is None:
        record(check, False, f"{want:.2f}", "no ink measured")
    else:
        record(
            check, abs(observed - want) <= tolerance, f"{want:.2f}", f"{observed:.2f}"
        )


def guarded(check, fn):
    """Runs one measurement; a failure to find what it measures is that check's FAIL, and the gate goes on."""
    try:
        fn()
    except Exception as e:  # noqa: BLE001 - every failure is reported as this check's result
        record(
            check,
            False,
            "measurable",
            f"{type(e).__name__}: {str(e)[:160]}".replace("\n", " "),
        )


def landmark(win, name, index=0):
    found = win.landmarks().get(name)
    if not found or index >= len(found):
        raise Fail(f"no {name} landmark in the record")
    return found[index]


def edge_tolerance(e):
    return e["chrome"]["tab_height"]["tolerance_px"]


def pane_gap_margin(e, a, pane, frame, panes):
    """The pane gap and the window margin, from the pixels along the pane's middle row. The margin is read on the right
    of the rightmost pane, where the window's edge follows it: on the left the tools panel, in the same frame colour,
    may lie between a pane and the edge."""
    y_mid = pane[1] + pane[3] // 2
    last = max(panes, key=lambda box: box[0] + box[2]) if panes else pane
    right = last[0] + last[2]
    edge = right
    while edge < a.shape[1] and pixels.cdist(a[y_mid, edge], frame) <= 2:
        edge += 1
    margin = edge - right if edge == a.shape[1] else None
    x = pane[0] + pane[2] // 2
    while pixels.cdist(a[y_mid, x], frame) > 2 and x < a.shape[1] - 1:
        x += 1
    gap_start = x
    while pixels.cdist(a[y_mid, x], frame) <= 2 and x < a.shape[1] - 1:
        x += 1
    return margin, x - gap_start


def run_first_command(win):
    """One command in the first pane, so that a finished block (and its meta row) is on screen before the checks."""
    win.type("echo done")
    win.key("Return")
    until(
        lambda: win.landmarks().get("meta-text"),
        "the meta-text landmark after one command",
        15,
    )
    win.away()
    time.sleep(0.5)


def first_word(a, box, bg, scale):
    """The part of box up to the end of its first word: the meta row starts with the folder ("~/HIH", flat-topped
    capitals), and its clock and duration digits that follow change from run to run. Round digits (0, 3, 5, 8) rise
    above the cap height, so measured with them the height depended on the time of day. Letters in a word stand at
    most 2 px apart at 10 px; the meta row's words stand 4 or 8 px apart, so a gap of 3 logical px ends the word."""
    import numpy as np

    x0, y0, x1, y1 = box
    d = np.abs(a[y0 : y1 + 1, x0 : x1 + 1] - np.array(bg)).max(axis=2)
    inked = d.max(axis=0) >= max(12, 0.25 * d.max())
    columns = np.where(inked)[0]
    if columns.size == 0:
        return box
    gap = round(3 * scale)
    end = columns[0]
    for c in columns[1:]:
        if c - end > gap:
            break
        end = c
    return (x0, y0, x0 + int(end) + 1, y1)


def window_checks(win, e):
    run_first_command(win)
    a = win.shot("main")
    frame = tuple(int(v) for v in a[2, a.shape[1] // 2])
    tol = edge_tolerance(e)
    chrome = e["chrome"]
    pane = landmark(win, "pane", 0)
    # The title bar has the frame colour like the backdrop under it, so its height is the first pane's top less the gap.
    top = pane[1]
    while top > 0 and pixels.cdist(a[top - 1, pane[0] + pane[2] // 2], frame) > 2:
        top -= 1
    gap = chrome["pane_gap"]["device"]

    def title_bar():
        pane_top = next(
            y
            for y in range(a.shape[0])
            if pixels.cdist(a[y, pane[0] + pane[2] // 2], frame) > 2
        )
        bar = pane_top - gap
        record(
            "title-bar-height",
            abs(bar - chrome["title_bar_height"]["device"]) <= tol,
            chrome["title_bar_height"]["device"],
            f"{bar:g}",
        )
        box = landmark(win, "title-bar")
        record(
            "title-bar-landmark",
            abs(box[3] - chrome["title_bar_height"]["device"]) <= tol,
            chrome["title_bar_height"]["device"],
            box[3],
        )

    guarded("title-bar-height", title_bar)

    def tab():
        active = next(
            c
            for c in win.screen("main-window")["controls"]
            if c["kind"] == "tab" and c["checked"]
        )
        x, y, w, h = active["box"]
        container = tuple(a[y + h // 2, max(x - 6, 0)])
        container_grey = round(sum(container) / 3)
        fill = round(
            pixels.blend(
                container_grey,
                e_grey(e, "foreground"),
                expected_values.load_tokens()["active_tab"]["fill_foreground_alpha"][
                    "value"
                ],
            )
        )
        ring = pixels.blend(
            fill,
            e_grey(e, "foreground"),
            expected_values.load_tokens()["active_tab"]["inner_ring_foreground_alpha"][
                "value"
            ],
        )
        height = pixels.fill_height(
            a,
            active["box"],
            fill,
            e["controls"]["tab"]["radius"]["device"],
            ring,
            PIXEL_TOLERANCE,
        )
        want = e["controls"]["tab"]["height"]["device"]
        record("tab-height", abs(height - want) <= tol, f"{want:g}", height)
        # The fill and its ring, each within PIXEL_TOLERANCE, count whole: the active tab's fill is only 7 % over the
        # bar, so one level of rounding in it would otherwise count as 7 % of every pixel of the corner square missing
        # (13.2 px read for a 12 px corner at scale 1.5, 2026-11-26), as tab-height already reads it.
        radius = pixels.corner_area_radius(
            a,
            [x, y, w, h],
            fill,
            container_grey,
            e["controls"]["tab"]["radius"]["device"],
            ring,
            PIXEL_TOLERANCE,
        )
        want = e["controls"]["tab"]["radius"]["device"]
        record("tab-radius", abs(radius - want) <= tol, f"{want:g}", f"{radius:.2f}")
        label = active["label_box"]
        text_check(
            "text-ui-cap-height",
            e["cap_heights"]["text_ui"]["device"],
            pixels.ink_height(
                a, (label[0], y + 3, label[0] + label[2], y + h - 3), (fill, fill, fill)
            ),
            e["cap_heights"]["text_ui"]["tolerance_px"],
        )

    guarded("tab-height", tab)

    def status():
        height_px = a.shape[0]
        x = a.shape[1] // 2
        y = height_px - 1
        while y > 0 and pixels.cdist(a[y - 1, x], frame) <= 2:
            y -= 1
        line = y - 1  # the hairline row above the status line's fill
        height = height_px - line
        want = chrome["status_height"]["device"]
        record("status-height", abs(height - want) <= tol, f"{want:g}", height)
        count = landmark(win, "status-count")
        text_check(
            "text-status-cap-height",
            e["cap_heights"]["text_status"]["device"],
            pixels.coverage_height(
                a,
                (count[0], count[1] + 1, count[0] + count[2], count[1] + count[3] - 1),
                frame,
            ),
            e["cap_heights"]["text_status"]["tolerance_px"],
        )

    guarded("status-height", status)

    def meta():
        box = landmark(win, "meta-text")
        bg = e_rgb(e, "background")
        text_check(
            "text-meta-cap-height",
            e["cap_heights"]["text_meta"]["device"],
            pixels.ink_height(
                a,
                first_word(
                    a, (box[0], box[1], box[0] + box[2], box[1] + box[3]), bg, win.scale
                ),
                bg,
            ),
            e["cap_heights"]["text_meta"]["tolerance_px"],
        )

    guarded("text-meta-cap-height", meta)

    def panes():
        margin, between = pane_gap_margin(
            e, a, pane, frame, win.landmarks().get("pane", [])
        )
        record(
            "pane-margin",
            margin is not None and abs(margin - chrome["pane_margin"]["device"]) <= tol,
            chrome["pane_margin"]["device"],
            margin,
        )
        record(
            "pane-gap",
            abs(between - chrome["pane_gap"]["device"]) <= tol,
            chrome["pane_gap"]["device"],
            between,
        )
        # Flush panes have no border of their own: the divider under the title bar is one device pixel of the
        # border colour over the frame, with the title bar's frame colour above it and the pane's fill below.
        x_mid = pane[0] + pane[2] // 2
        divider = tuple(int(v) for v in a[pane[1] - 1, x_mid])
        want = tuple(
            int(e["colours"]["border_over_frame"]["hex"][i : i + 2], 16)
            for i in (1, 3, 5)
        )
        tolerance = chrome["pane_border_alpha"]["tolerance_levels"]
        one_row = pixels.cdist(a[pane[1] - 2, x_mid], frame) <= 2 and pixels.cdist(a[pane[1], x_mid], a[pane[1] - 1, x_mid]) > 2
        record(
            "pane-border-alpha",
            one_row and all(abs(p - q) <= tolerance for p, q in zip(divider, want)),
            f"{chrome['pane_border_alpha']['value']:.3f} (rgb {want}), one row",
            f"rgb {divider}, {'one row' if one_row else 'not one row'}",
        )
        radius = pane_radius(a, pane, frame, e)
        record(
            "pane-radius",
            abs(radius - chrome["pane_radius"]["device"]) <= tol,
            chrome["pane_radius"]["device"],
            f"{radius:.2f}",
        )

    guarded("pane-gap", panes)
    guarded("selection-colour", lambda: selection_check(win, e))
    if FLOATING:
        floating_checks(win, e)
    if SETTINGS:
        guarded("settings", lambda: settings_checks(win, e))


def e_rgb(e, role):
    return tuple(int(e["colours"][role]["hex"][i : i + 2], 16) for i in (1, 3, 5))


def e_grey(e, role):
    return round(sum(e_rgb(e, role)) / 3)


def pane_radius(a, pane, frame, e):
    """The pane's corner radius. A square corner (the flush panes) is read at the corner pixel itself: 0 when it has
    the pane's fill, else the fill's distance along the top edge from the corner. A rounded one is a circle fitted to
    the top-left corner; the border sits inside the pane's box over the fill, so the fill is fitted (the border row
    and column count as outside it) and the border's width is added back."""
    import numpy as np

    x, y, w, h = pane
    y_mid = y + h // 2
    fill = tuple(int(v) for v in a[y_mid, x + 20])
    if e["chrome"]["pane_radius"]["device"] == 0:
        inset = 0
        while inset < w // 2 and pixels.cdist(a[y, x + inset], fill) > 2:
            inset += 1
        return float(inset)
    k = int(np.argmax([abs(s - o) for s, o in zip(fill, frame)]))
    cov = np.clip((a[..., k] - frame[k]) / (fill[k] - frame[k]), 0, 1)
    radius = e["chrome"]["pane_radius"]["device"]
    border = e["chrome"]["hairline_device_px"]["device"]
    fitted = pixels.circle_fit_radius(
        cov, x + border, y + border, y_mid, x + w // 2, int(3 * radius), radius
    )
    return fitted + border


def selection_check(win, e):
    """A drag over the first text row of the pane: the commonest colour inside the dragged span is the selection fill."""
    row = landmark(win, "pane-text")
    y = row[1] + row[3] // 2
    start, end = row[0] + 4, row[0] + row[2] - 4
    win.move(start, y)
    win.x("mousedown", "1")
    win.move((start + end) // 2, y)
    win.move(end, y)
    win.x("mouseup", "1")
    time.sleep(0.5)
    a = win.shot("selection")
    band = a[row[1] : row[1] + row[3], start + 2 : end - 2].reshape(-1, 3)
    values, counts = __import__("numpy").unique(band, axis=0, return_counts=True)
    observed = tuple(int(v) for v in values[counts.argmax()])
    want = e_rgb(e, "selection")
    tolerance = e["colour_tolerance_levels"]["value"]
    record(
        "selection-colour",
        all(abs(p - q) <= tolerance for p, q in zip(observed, want)),
        e["colours"]["selection"]["hex"],
        f"rgb {observed}",
    )


# ---------------------------------------------------------------- G3: the floating screens

# How each popover opens. The context menu's right-click is the window's own; the palette's (Ctrl+Shift+P) and the
# find bar's (Ctrl+Shift+F, today's: see find_bar_checks) keys are the real ones. TODO(G3): the others are guesses
# until G3's key bindings exist.


def type_completion(win):
    win.type("ls scripts/gate-m")


def open_menu(win):
    x, y = win.menu_point()
    win.move(x, y)
    win.x("click", "3")


FLOATING_SCREENS = {
    "palette": dict(
        open=lambda win: win.key("ctrl+shift+p"),
        row="palette_row",
        input="palette_input",
        footer="palette_footer",
        text=True,
    ),
    # The real key: Ctrl+Shift+G opens the picker with the config's three agent tools.
    "agent-picker": dict(
        open=lambda win: win.key("ctrl+shift+g"),
        row="agent_picker_row",
        input="palette_input",
    ),
    # Today's Tab completion. The line is typed before the closed frame is taken, so the shadow check compares the
    # same input line with and without the list over it.
    "completion-list": dict(
        prepare=type_completion, open=lambda win: win.key("Tab"), row="completion_row"
    ),
    "context-menu": dict(open=open_menu, row="menu_item"),
}
ROW_KINDS = ("palette-row", "menu-item")
HOVER_TOLERANCE = 1  # grey levels: a hovered row's fill is a flat colour


def run_of(a, x, y, grey_want, limit):
    """The run of pixels around (x, y) in column x whose grey is within the tolerance of grey_want: (top, length)."""
    top = y
    while top > 0 and abs(pixels.grey(a, x, top - 1) - grey_want) <= HOVER_TOLERANCE:
        top -= 1
    bottom = y
    while (
        bottom < limit - 1
        and abs(pixels.grey(a, x, bottom + 1) - grey_want) <= HOVER_TOLERANCE
    ):
        bottom += 1
    return top, bottom - top + 1


def hairline_rows(a, box, x, sep_grey):
    """The rows in column x inside the box whose grey is the hairline's."""
    return [
        y
        for y in range(box[1] + 2, box[1] + box[3] - 2)
        if abs(pixels.grey(a, x, y) - sep_grey) <= 2
    ]


def popover_radius(a, box, card_grey, e):
    """The popover's corner radius, from its top-right corner (nothing else is drawn beside that corner): per row near
    the top, how far in the card begins, fitted with a circle."""
    import numpy as np

    radius = e["floating"]["popover_radius"]["device"]
    right = box[0] + box[2]
    points = []
    for dy in range(int(radius) + 2):
        y = box[1] + dy
        outside = pixels.grey(a, right + 4, y)
        middle = (outside + card_grey) / 2
        x = next(
            (
                x
                for x in range(right + 2, right - int(radius) - 6, -1)
                if (pixels.grey(a, x, y) - middle) * (card_grey - outside) >= 0
            ),
            None,
        )
        if x is not None:
            points.append((dy + 0.5, right - 1 - x))
    return min(
        (r / 20 for r in range(10, 20 * 2 * int(radius) + 1)),
        key=lambda r: sum(
            (inset - (r - np.sqrt(max(r * r - (r - dy) ** 2, 0)) if dy < r else 0)) ** 2
            for dy, inset in points
        ),
    )


def shadow_check(win, e, screen, box, closed):
    """Greys below the popover's bottom edge, middle column, against the Gaussian model on the closed window's pixels."""
    import expected_floating

    a = win.shot("shadow")
    tolerance = e["popover_shadow"]["tolerance_levels"]
    middle = box[0] + box[2] // 2
    spec = e["popover_shadow"]
    worst, count = 0.0, 0
    for step in range(
        0,
        int(spec["offset_y"] * e["scale"] + 3 * spec["sigma_logical"] * e["scale"]),
        4,
    ):
        y = box[1] + box[3] + step
        if y >= a.shape[0]:
            break
        alpha = expected_floating.shadow_alpha(
            (middle + 0.5, y + 0.5), box, spec, e["scale"]
        )
        want = pixels.grey(closed, middle, y) * (1 - alpha)
        worst = max(worst, abs(pixels.grey(a, middle, y) - want))
        count += 1
    record(
        f"{screen}-shadow",
        worst <= tolerance,
        f"within {tolerance} levels at {count} samples",
        f"worst {worst:.1f} levels",
    )


def floating_screen_checks(win, e, screen, spec):
    tolerance = e["chrome"]["tab_height"]["tolerance_px"]
    if spec.get("prepare"):
        spec["prepare"](win)
        time.sleep(0.5)
    closed = win.shot("closed")
    spec["open"](win)
    shown = until(
        lambda: (win.screen(screen) or {}).get("controls"),
        f"{screen} records its controls",
        5,
    )
    box = win.screen(screen)["popover"]["box"]
    rows = sorted(
        (c for c in shown if c["kind"] in ROW_KINDS), key=lambda c: c["box"][1]
    )
    accent = round(sum(e_rgb(e, "accent")) / 3)
    card = round(sum(e_rgb(e, "card")) / 3)
    heights = []
    for row in rows[:2]:
        win.move(row["box"][0] + row["box"][2] // 2, row["box"][1] + row["box"][3] // 2)
        until(
            lambda: (
                next(
                    (c for c in win.screen(screen)["controls"] if c["id"] == row["id"]),
                    {},
                ).get("state")
                == "hover"
            ),
            "hover",
            3,
        )
        a = win.shot("row")
        top, length = run_of(
            a, row["box"][0] + 3, row["box"][1] + row["box"][3] // 2, accent, a.shape[0]
        )
        radius = e["controls"][row["kind"]]["radius"]["device"]
        length = pixels.fill_height(
            a, row["box"], accent, radius, None, HOVER_TOLERANCE
        )
        heights.append((top, length))
    want = e["floating"][spec["row"]]["device"]
    record(
        f"{screen}-row-height",
        abs(heights[0][1] - want) <= tolerance,
        f"{want:g}",
        heights[0][1],
    )
    if len(heights) > 1:
        record(
            f"{screen}-row-pitch",
            abs(heights[1][0] - heights[0][0] - want) <= tolerance,
            f"{want:g}",
            heights[1][0] - heights[0][0],
        )
    a = win.shot("open")
    border = expected_values.load_tokens()["themes"][THEME]["border"]
    over = round(sum(int(border["over"][i : i + 2], 16) for i in (1, 3, 5)) / 3)
    sep = card + border["alpha"] * (over - card)
    marks = hairline_rows(a, box, box[0] + 8, sep)
    if spec.get("input") and marks:
        height = marks[0] - box[1] + 1
        record(
            f"{screen}-input-height",
            abs(height - e["floating"][spec["input"]]["device"]) <= tolerance,
            e["floating"][spec["input"]]["device"],
            height,
        )
    if spec.get("footer") and marks:
        height = box[1] + box[3] - marks[-1]
        record(
            f"{screen}-footer-height",
            abs(height - e["floating"][spec["footer"]]["device"]) <= tolerance,
            e["floating"][spec["footer"]]["device"],
            height,
        )
    radius = popover_radius(a, box, card, e)
    want = e["floating"]["popover_radius"]["device"]
    record(
        f"{screen}-radius",
        abs(radius - want) <= tolerance,
        f"{want:g}",
        f"{radius:.2f}",
    )
    shadow_check(win, e, screen, box, closed)
    if spec.get("text"):
        palette_text_checks(win, e, screen)
    win.key("Escape")
    win.key("ctrl+u")
    time.sleep(0.3)
    if spec.get("cleanup"):
        spec["cleanup"](win)


def palette_text_checks(win, e, screen):
    """Cap heights of the palette's three texts: the typed line, a row's label and the footer's first letter. The
    typed letters HIH make the row "Go to HIH" the one match, whose capitals have flat tops."""
    import numpy as np

    win.type("HIH")
    row = until(
        lambda: next(
            (
                c
                for c in (win.screen(screen) or {}).get("controls", [])
                if c["label"] == "Go to HIH"
            ),
            None,
        ),
        "the palette lists Go to HIH",
        5,
    )
    time.sleep(0.3)
    a = win.shot("palette-text")
    card = tuple(e_rgb(e, "card"))
    inset = round(4 * e["scale"])
    roles = {
        "input": "text_title",
        "row": e["controls"]["palette-row"]["text_role"],
        "footer": "text_status",
    }

    def measure(name, box, background, first_letter=False, last_word=False):
        x, y, w, h = box
        region = (x + inset, y + 3, x + w - inset, y + h - 3)
        if last_word:
            # The label ends in the capitals HIH, 1.77 em wide in Inter; the rest of the label has round letters.
            cols = np.abs(
                a[region[1] : region[3], region[0] : region[2]] - np.array(background)
            ).max(axis=(0, 2))
            right = region[0] + int(np.where(cols >= 0.25 * cols.max())[0].max())
            em = e["cap_heights"][roles[name]]["size_px"] * e["scale"]
            region = (right - round(1.85 * em), region[1], right + 1, region[3])
        if first_letter:
            region = pixels.first_stem_box(a, region, background)
        height = None if region is None else pixels.ink_height(a, region, background)
        role = roles[name]
        text_check(
            f"palette-{name}-cap-height",
            e["cap_heights"][role]["device"],
            height,
            e["cap_heights"][role]["tolerance_px"],
        )

    measure("input", landmark(win, "popover-input"), card)
    x, y, w, h = row["box"]
    row_background = tuple(a[y + h // 2, x + w - inset])
    measure("row", row["box"], row_background, last_word=True)
    measure("footer", landmark(win, "popover-footer"), card, first_letter=True)


def find_bar_checks(win, e):
    """The pane's find bar: its field's height from the field's two edge rows (the `input` colour over `card`, in a
    column near the field's right end, clear of the placeholder and the empty count), the popover radius and shadow."""
    tolerance = e["chrome"]["tab_height"]["tolerance_px"]
    closed = win.shot("closed")
    win.key("ctrl+shift+f")  # today's window opens the find bar on Ctrl+Shift+F
    shown = until(
        lambda: (win.screen("find-bar") or {}).get("controls"),
        "find-bar records its controls",
        5,
    )
    box = win.screen("find-bar")["popover"]["box"]
    field = next(c for c in shown if c["kind"] == "field")
    time.sleep(0.3)
    a = win.shot("find-bar")
    card = round(sum(e_rgb(e, "card")) / 3)
    edge = expected_values.load_tokens()["themes"][THEME]["input"]
    over = round(sum(int(edge["over"][i : i + 2], 16) for i in (1, 3, 5)) / 3)
    column = (
        field["box"][0]
        + field["box"][2]
        - 2 * e["controls"]["field"]["radius"]["device"]
    )
    rows = hairline_rows(a, box, int(column), card + edge["alpha"] * (over - card))
    height = rows[-1] - rows[0] + 1 if len(rows) >= 2 else None
    want = e["floating"]["find_field"]["device"]
    record(
        "find-bar-field-height",
        height is not None and abs(height - want) <= tolerance,
        f"{want:g}",
        height,
    )
    radius = popover_radius(a, box, card, e)
    want = e["floating"]["popover_radius"]["device"]
    record(
        "find-bar-radius", abs(radius - want) <= tolerance, f"{want:g}", f"{radius:.2f}"
    )
    shadow_check(win, e, "find-bar", box, closed)
    win.key("Escape")
    time.sleep(0.3)


def floating_checks(win, e):
    for screen, spec in FLOATING_SCREENS.items():
        if FLOATING_ONLY and screen not in FLOATING_ONLY:
            continue
        guarded(
            f"{screen}-row-height",
            lambda s=screen, p=spec: floating_screen_checks(win, e, s, p),
        )
    guarded("find-bar-field-height", lambda: find_bar_checks(win, e))


# ---------------------------------------------------------------- G4: the Settings window

SETTINGS_PAGE = "Appearance"  # its first row is "Tools panel", its group labels "Panels" and "Theme": flat-topped capitals, as the expected offsets assume
TITLE_PAGE = "Terminal"  # the page whose name the title check measures: a T, as the expected offset assumes


def ink_left(a, box, bg):
    """The left edge of the ink in box, its first column counted by how much of the next column's ink it holds, so
    a stem that starts part-way into a pixel is placed between pixels, not on the whole one."""
    import numpy as np

    x0, y0, x1, y1 = box
    d = np.abs(a[y0 : y1 + 1, x0 : x1 + 1] - np.array(bg)).max(axis=2).astype(float)
    profile = d.sum(axis=0)
    cols = np.where(profile > 0.03 * profile.max())[0]
    c = int(cols[0])
    share = (
        min(1.0, profile[c] / max(1.0, profile[c + 1])) if c + 1 < len(profile) else 1.0
    )
    return x0 + c + 1 - share


def first_glyph(a, region, bg, text_px):
    """The box of the first glyph of a line of text: from the ink's left edge, 0.6 em wide, so a "T" is taken
    whole and the taller letters after it (a "b" is higher than a capital) are left out."""
    clusters = pixels.ink_clusters(a, region, bg)
    if not clusters:
        return None
    left = int(clusters[0][0])
    return (left, region[1], left + int(0.6 * text_px) + 1, region[3])


def glyph_extent(a, box, bg):
    """(top edge, height) of a "T" in box, in window rows. The top is the bar's first row, counted by how much of
    full ink it holds (the bar can be thinner than a pixel and spill over two rows); the bottom is the stem's last
    row, counted the same way. The two edges are read apart because the bar is wider than the stem, so a row-sum
    coverage (chrome_pixels.coverage_height) counts a spilled bar row as whole."""
    import numpy as np

    x0, y0, x1, y1 = box
    d = np.abs(a[y0:y1, x0:x1] - np.array(bg)).max(axis=2).astype(float)
    if d.max() < 12:
        return None
    cov = d / d.max()
    stem = int(np.argmax((cov >= 0.5).sum(axis=0)))
    stem_cols = slice(max(stem - 1, 0), stem + 2)
    rows = np.where(cov.max(axis=1) > 0.03)[0]
    top = y0 + int(rows.min()) + 1 - min(1.0, float(cov[rows.min()].max()))
    stem_rows = np.where(cov[:, stem_cols].max(axis=1) > 0.03)[0]
    last = int(stem_rows.max())
    bottom = y0 + last + min(1.0, float(cov[last, stem_cols].max()))
    return top, bottom - top


def first_line(a, region, bg):
    """The region cut down to its first line of ink: the rows from the first inked row to the first blank row
    after it, one row of margin each way (a wrapped description has a second line under the first)."""
    import numpy as np

    x0, y0, x1, y1 = region
    inked = np.abs(a[y0:y1, x0:x1] - np.array(bg)).max(axis=2).max(axis=1) >= 12
    rows = np.where(inked)[0]
    if rows.size == 0:
        return region
    start = int(rows[0])
    gaps = np.where(~inked[start:])[0]
    end = start + int(gaps[0]) if gaps.size else y1 - y0
    return (x0, y0 + max(start - 1, 0), x1, min(y0 + end + 1, y1))


def ink_rows(a, box, bg):
    """(top edge, bottom edge) of the ink in box, in window rows, the first and last inked rows counted by how much
    of full ink they hold; None without ink."""
    import numpy as np

    x0, y0, x1, y1 = box
    d = np.abs(a[y0:y1, x0:x1] - np.array(bg)).max(axis=2).astype(float)
    if d.max() < 12:
        return None
    cov = d / d.max()
    rows = np.where(cov.max(axis=1) > 0.03)[0]
    first, last = int(rows.min()), int(rows.max())
    top = y0 + first + 1 - min(1.0, float(cov[first].max()))
    return top, y0 + last + min(1.0, float(cov[last].max()))


def colour_at(a, x, y):
    return tuple(int(v) for v in a[int(y), int(x)])


def open_settings_appearance(win):
    """Opens Settings with Ctrl+, and shows the Appearance page by clicking its item in the section list, then
    moves the pointer away so that no hover colours the measurements."""
    win.away()
    win.key("ctrl+comma")
    until(lambda: (win.screen("settings") or {}).get("controls"), "Settings opens", 5)
    item = next(
        (
            c
            for c in win.screen("settings")["controls"]
            if c["kind"] == "list-row"
            and c["group"] == "settings-pages"
            and c["label"] == SETTINGS_PAGE
        ),
        None,
    )
    if item is None:
        raise Fail(f"no Settings page {SETTINGS_PAGE} in the record")
    x, y, w, h = item["box"]
    win.move(x + w // 2, y + h // 2)
    win.x("mousedown", "1")
    win.x("mouseup", "1")
    until(
        lambda: (win.screen("settings") or {}).get("page") == SETTINGS_PAGE,
        f"the {SETTINGS_PAGE} page is shown",
        3,
    )
    win.away()
    time.sleep(0.3)


def settings_checks(win, e):
    """The Settings window of Y26, on the Appearance page at the top (the title's place on Terminal): what scripts/settings/gate_settings_layout.py
    does not measure. Edges come from the record's landmarks, ink and fills from the screenshot; every expected value
    is expected_settings.py's (the rulebook, the mockup and the Inter files):
      settings-header-height        44 x scale, the title bar from the panel's top edge to its divider, in pixels
      settings-title-position       on the Terminal page, the page name's ink 28 x scale + the bearing of T in,
                                    its cap's middle on the title bar's middle
      settings-row-title-x          the first row's title ink 28 x scale + the bearing of T from the page column
      settings-row-title-y          its top 14 x scale + (ascender - top of T) below the row's top
      settings-row-title-cap-height, settings-row-description-cap-height  text_title and text_desc
      settings-group-label-cap-height  Inter Medium 12 px
      settings-group-label-spacing  the first label 8 x scale (+ the drop of L) under the title bar, the second
                                    20 x scale (+ the drop of T) under the row above, 4 x scale from a label's line
                                    box to its row
      settings-footer-height        44 x scale, from the footer's top hairline to the panel's bottom edge, in pixels
      settings-footer-text-x        the footer's text 28 x scale + the bearing of C from the page column
      settings-nav-padding          the heading's ink 16 x scale (+ the drop of S) down and (8 + 8) x scale (+ the
                                    bearing of S) across; the open page's item 8 x scale in
      settings-nav-item-pitch       items (32 + 2) x scale apart, the open page's fill 32 x scale high
      settings-divider-colour       one row of the border colour over the page's ground between two rows
      settings-scrim                a pixel left of the panel at 55 % of what it was with Settings closed (black at 45 %)
    Tolerances: 1 device px for edges, 0.5 px for cap heights, 3 colour levels (rulebook-tokens.json tolerance)."""
    import numpy as np

    win.away()
    time.sleep(0.3)
    closed = win.shot("settings-closed")
    open_settings_appearance(win)
    try:
        a = win.shot("settings")
        settings, offsets = e["settings"], e["settings_offsets"]
        tol = settings["header_height"]["tolerance_px"]
        levels = e["colour_tolerance_levels"]["value"]
        s = e["scale"]
        panel = landmark(win, "settings-panel")
        nav = landmark(win, "settings-nav")
        header = landmark(win, "settings-header")
        footer = landmark(win, "settings-footer")
        column = nav[0] + nav[2]
        column_w = panel[0] + panel[2] - column

        def near(observed, key):
            return abs(observed - offsets[key]["device"]) <= tol

        # The title bar: from the panel's top edge down to its divider, in a column left of the page's name.
        probe = column + round(14 * s)
        middle = header[1] + header[3] // 2
        ground = colour_at(a, probe, middle)
        _, top = pixels.walk(a, probe, middle, 0, -1, ground)
        _, divider = pixels.walk(a, probe, middle, 0, 1, ground)
        height = divider - top + 1
        want = settings["header_height"]["device"]
        record(
            "settings-header-height",
            abs(height - want) <= tol and abs(header[3] - want) <= tol,
            f"{want:g}",
            f"{height} (landmark {header[3]})",
        )

        # The first row: its title's ink from the page column and the row's top, both cap heights.
        row = landmark(win, "settings-row", 0)
        row_title = landmark(win, "settings-row-title", 0)
        description = landmark(win, "settings-row-description", 0)
        page = colour_at(a, column + 4, row[1] + 2)

        def text_region(box):
            x, y, w, h = box
            return (column + 2, y - 1, min(x + w, column + column_w // 2), y + h)

        title_region = text_region(row_title)
        text_px = e["cap_heights"]["text_title"]["size_px"] * s
        title_glyph = first_glyph(a, title_region, page, text_px)
        title_extent = (
            None if title_glyph is None else glyph_extent(a, title_glyph, page)
        )
        inset = ink_left(a, title_region, page) - column
        record(
            "settings-row-title-x",
            near(inset, "row_title_x"),
            f"{offsets['row_title_x']['device']:.2f}",
            f"{inset:.2f}",
        )
        record(
            "settings-row-title-y",
            title_extent is not None and near(title_extent[0] - row[1], "row_title_y"),
            f"{offsets['row_title_y']['device']:.2f}",
            "no ink" if title_extent is None else f"{title_extent[0] - row[1]:.2f}",
        )
        description_glyph = first_glyph(
            a,
            first_line(a, text_region(description), page),
            page,
            e["cap_heights"]["text_desc"]["size_px"] * s,
        )
        description_extent = (
            None
            if description_glyph is None
            else glyph_extent(a, description_glyph, page)
        )
        for check, extent, role in (
            ("settings-row-title-cap-height", title_extent, "text_title"),
            ("settings-row-description-cap-height", description_extent, "text_desc"),
        ):
            text_check(
                check,
                e["cap_heights"][role]["device"],
                None if extent is None else extent[1],
                e["cap_heights"][role]["tolerance_px"],
            )

        # The group labels: the first one's cap height, and the room above and under the labels.
        rows_now = win.landmarks().get("settings-row", [])
        labels = win.landmarks().get("settings-group-label", [])
        if len(labels) < 2:
            raise Fail(
                f"{len(labels)} settings-group-label landmarks on {SETTINGS_PAGE} (want 2 or more)"
            )

        def label_span(box):
            x, y, w, h = box
            stem = pixels.first_stem_box(a, (x, y, x + round(60 * s), y + h - 1), page)
            return None if stem is None else pixels.ink_span(a, stem, page)

        first_span, second_span = label_span(labels[0]), label_span(labels[1])
        text_check(
            "settings-group-label-cap-height",
            offsets["group_label_cap"]["device"],
            None if first_span is None else first_span[1],
            e["cap_heights"]["text_ui"]["tolerance_px"],
        )
        above = max(
            (r[1] + r[3] for r in rows_now if r[3] and r[1] + r[3] <= labels[1][1]),
            default=None,
        )
        under = min(
            (r[1] for r in rows_now if r[3] and r[1] >= labels[0][1] + labels[0][3]),
            default=None,
        )
        header_bottom = header[1] + header[3]
        observed = (
            None
            if None in (first_span, second_span, above, under)
            else (
                first_span[0] - header_bottom,
                second_span[0] - above,
                under - labels[0][1] - labels[0][3],
            )
        )
        record(
            "settings-group-label-spacing",
            observed is not None
            and near(observed[0], "group_label_first")
            and near(observed[1], "group_label_above")
            and near(observed[2], "group_label_under"),
            f"first {offsets['group_label_first']['device']:.2f}, "
            f"above {offsets['group_label_above']['device']:.2f}, "
            f"under {offsets['group_label_under']['device']:.2f}",
            "not measurable"
            if observed is None
            else f"first {observed[0]:.2f}, above {observed[1]:.2f}, under {observed[2]:.2f}",
        )

        # The footer: from its top hairline to the panel's bottom edge, and where its text starts.
        middle = footer[1] + footer[3] // 2
        ground = colour_at(a, probe, middle)
        _, hairline = pixels.walk(a, probe, middle, 0, -1, ground)
        _, bottom = pixels.walk(a, probe, middle, 0, 1, ground)
        height = bottom - hairline + 1
        want = settings["footer_height"]["device"]
        record(
            "settings-footer-height",
            abs(height - want) <= tol and abs(footer[3] - want) <= tol,
            f"{want:g}",
            f"{height} (landmark {footer[3]})",
        )
        region = (
            column + 2,
            footer[1] + 2,
            column + column_w // 2,
            footer[1] + footer[3] - 3,
        )
        inset = ink_left(a, region, ground) - column
        record(
            "settings-footer-text-x",
            near(inset, "footer_text_x"),
            f"{offsets['footer_text_x']['device']:.2f}",
            f"{inset:.2f}",
        )

        # The section list: the heading's place, the open page's item, and the items' pitch.
        side = colour_at(a, nav[0] + 3, nav[1] + nav[3] // 2)
        heading = landmark(win, "settings-nav-heading")
        region = (
            nav[0] + 2,
            heading[1] - 2,
            nav[0] + nav[2] - 4,
            heading[1] + heading[3] + 2,
        )
        glyph = first_glyph(a, region, side, settings["nav_heading_size"]["device"])
        rows = None if glyph is None else ink_rows(a, glyph, side)
        across = ink_left(a, region, side) - nav[0]
        items = sorted(
            (
                c
                for c in win.screen("settings")["controls"]
                if c["kind"] == "list-row" and c["group"] == "settings-pages"
            ),
            key=lambda c: c["box"][1],
        )
        open_item = next(c for c in items if c["checked"])
        ix, iy, iw, ih = open_item["box"]
        accent = e_rgb(e, "accent")
        edge, _ = pixels.walk(a, ix + 3, iy + ih // 2, -1, 0, accent)
        item_in = edge + 1 - nav[0]
        record(
            "settings-nav-padding",
            rows is not None
            and near(rows[0] - nav[1], "nav_heading_y")
            and near(across, "nav_heading_x")
            and near(item_in, "nav_padding_x"),
            f"heading {offsets['nav_heading_y']['device']:.2f} down, {offsets['nav_heading_x']['device']:.2f} "
            f"across; item {offsets['nav_padding_x']['device']:.2f} in",
            "no ink"
            if rows is None
            else f"heading {rows[0] - nav[1]:.2f} down, {across:.2f} across; item {item_in} in",
        )
        pitches = [b["box"][1] - t["box"][1] for t, b in zip(items, items[1:])]
        radius = e["controls"]["list-row"]["radius"]["device"]
        fill = pixels.fill_height(a, open_item["box"], sum(accent) / 3, radius)
        want = settings["nav_item_height"]["device"]
        record(
            "settings-nav-item-pitch",
            len(items) > 1
            and all(near(p, "nav_item_pitch") for p in pitches)
            and abs(fill - want) <= tol,
            f"{offsets['nav_item_pitch']['device']:g} apart, the open item {want:g} high",
            f"{pitches} apart, the open item {fill} high",
        )

        # The first divider: one row of the border colour over the page's ground.
        dx, dy, dw, _ = landmark(win, "settings-divider", 0)
        xm = dx + dw // 2
        line = colour_at(a, xm, dy)
        want = e_rgb(e, "border_over_background")
        one_row = all(
            pixels.cdist(colour_at(a, xm, y), page) <= levels for y in (dy - 1, dy + 1)
        )
        record(
            "settings-divider-colour",
            one_row and pixels.cdist(line, want) <= levels,
            f"rgb {want}, one row",
            f"rgb {line}, {'one row' if one_row else 'not one row'}",
        )

        # The scrim: the brightest pixel left of the panel (clear of its shadow) with Settings closed, read again.
        clear = panel[0] - round(80 * s)
        strip = np.asarray(closed)[:, : max(clear, 1)].mean(axis=2)
        y, x = np.unravel_index(int(strip.argmax()), strip.shape)
        share = offsets["scrim_share"]["value"]
        before, after = colour_at(closed, x, y), colour_at(a, x, y)
        want = tuple(round(v * share) for v in before)
        record(
            "settings-scrim",
            max(before) >= 100 and pixels.cdist(after, want) <= levels,
            f"rgb {want} (rgb {before} at {share:.2f}, a bright pixel)",
            f"rgb {after} at {x},{y}",
        )
        # The page's name in the title bar, on the Terminal page (a T, whose bar gives a sharp left edge): its ink's
        # left and its cap's middle.
        item = next(
            c
            for c in win.screen("settings")["controls"]
            if c["kind"] == "list-row"
            and c["group"] == "settings-pages"
            and c["label"] == TITLE_PAGE
        )
        win.move(*(v + d // 2 for v, d in zip(item["box"][:2], item["box"][2:])))
        win.x("mousedown", "1")
        win.x("mouseup", "1")
        until(
            lambda: (win.screen("settings") or {}).get("page") == TITLE_PAGE,
            f"the {TITLE_PAGE} page is shown",
            3,
        )
        win.away()
        time.sleep(0.3)
        b = win.shot("settings-title")
        header = landmark(win, "settings-header")
        title = landmark(win, "settings-title")
        probe = column + round(14 * s)
        ground = colour_at(b, probe, header[1] + header[3] // 2)
        region = (
            column + 2,
            header[1] + 2,
            column + column_w // 2,
            header[1] + header[3] - 3,
        )
        glyph = first_glyph(b, region, ground, settings["title_size"]["device"])
        rows = None if glyph is None else ink_rows(b, glyph, ground)
        left = ink_left(b, region, ground) - column
        centre = None if rows is None else (rows[0] + rows[1]) / 2 - header[1]
        record(
            "settings-title-position",
            centre is not None
            and near(left, "title_x")
            and near(centre, "title_centre"),
            f"{offsets['title_x']['device']:.2f} in, middle {offsets['title_centre']['device']:.2f} down",
            "no ink"
            if centre is None
            else f"{left:.2f} in, middle {centre:.2f} down (title box {title})",
        )
    finally:
        win.key("Escape")
        time.sleep(0.3)


def make_window(scale):
    if SIMULATE and SETTINGS:
        from simulated_settings import SimSettingsWindow

        return SimSettingsWindow(scale, THEME, FAULT)
    if SIMULATE and FLOATING:
        from simulated_floating import SimFloatingWindow

        return SimFloatingWindow(scale, THEME, FAULT)
    if SIMULATE:
        return SimWindow(scale, THEME, FAULT if FAULT in ("tab-too-tall", "pane-rounded") else None)
    return RealWindow(scale, WORK, APP, CONFIG, FAULT, KEEP)


def main():
    global WORK
    if FAULT not in (None, *FAULTS):
        print(f"FAIL: unknown fault {FAULT}")
        sys.exit(1)
    check_sources()
    if FAULT == "loose-literal":
        return
    check_token_table()
    if FAULT == "token-drift":
        return
    if not SIMULATE:
        for tool in ("Xvfb", "xdotool", "ffmpeg"):
            if not shutil.which(tool):
                record("setup", False, f"{tool} installed", "missing")
                return
        sys.path.insert(0, str(HERE.parent))
        from gate_work import work_folder

        WORK = work_folder("BOLTTY_DESIGN_WORK", "design")
        if WORK.exists():
            shutil.rmtree(WORK)
        WORK.mkdir(mode=0o700, parents=True)
    try:
        for scale in SCALES:
            builder = (
                expected_settings.build
                if SETTINGS
                else expected_floating.build
                if FLOATING
                else expected_values.build
            )
            e = builder(scale, THEME)
            win = make_window(scale)
            try:
                window_checks(win, e)
            except Fail as problem:
                record("window", False, "a window that records", str(problem)[:200])
            finally:
                win.close()
    finally:
        if not SIMULATE and not KEEP:
            shutil.rmtree(WORK, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # a crash still reports FAIL, never PASS
        record("gate", False, "no crash", f"{type(e).__name__}: {e}")
    if all(ok for _, ok, _, _ in RESULTS) and RESULTS:
        print("PASS: design tokens")
        sys.exit(0)
    sys.exit(1)
