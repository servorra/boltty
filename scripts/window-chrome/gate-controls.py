#!/usr/bin/env python3
"""Controls gate: every control of boltty's main window and pane menu is drawn and works without a flaw, as the design
rulebook's section "Controls: drawn and working without a flaw" and its 2026-11-17 amendments ask.

Usage: gate-controls.py [--screens NAME,NAME...] [--scales 1,1.5] [--theme graphite-dark] [--app PATH]
                        [--simulate] [--fault NAME] [--keep] [--floating] [--test-popover]
Prints "FAIL: <check> <screen> @<scale> <control>: expected ..., observed ..." for each failure and one
"ok: <check> <screen> @<scale> ... (n checked)" line per passed check and screen, then "PASS: controls" when nothing
failed. Exit status 0 only on PASS.

Retargeted from the calm window's gate (design-tokens branch). What the gate reads, and how:
  - the control record the app writes (RECORD.md; env BOLTTY_CONTROL_RECORD): which controls exist, where, of what kind
    and in what state, in device pixels;
  - screenshots of a private Xvfb, pointer and keys through xdotool (chrome_harness.RealWindow, which keeps G1's
    isolation rules);
  - every expected value from expected.py (rulebook-tokens.json and the Inter font files), at the scale being run; none
    from the program under test.
--simulate runs the same gate on simulated_window.SimWindow (no app, no display), with --fault NAME planting one
of the faults below in it; the gate must then FAIL the check named for the fault.

Checks, for each screen and scale (the check's name is the first word after FAIL):
  record        every control has every field of RECORD.md and a kind of the rulebook.
  whole-pixels  every box in the record is whole device pixels, and under the pointer the fill's four edges are sharp.
  height        the record's box height per kind, and the pressed fill's height on screen, +-1 device px.
  radius        the pressed fill's top-left corner: the area it leaves out of its corner square is r^2 (1 - pi/4).
  border-width  under keyboard focus, at the middle of the left edge: the border is one device pixel in ring, the pixel
                inside it is the focus fill, outside it the 2 px ring (round(2 x scale) device px) at 25 %.
                At rest, the chosen segment of a switcher: in a light theme one device pixel in the border colour,
                then the fill; in a dark theme the fill from the first pixel.
  text-centring the label's baseline, fitted to the label's own ink rows against the Inter file at 100 x size, sits
                on the device row where the cap height's middle falls on the box's middle, snapped as the renderer snaps
                it (snapped_baseline), +-0.5 device px.
  icon-centring the icon's ink is centred in the box +-0.5 logical px (0.5 x the scale in device px), and its box is
                16 or 14 px x the scale.
  rest-colour, hover-colour, pressed-colour, focus-colour  the fill per state (a field and a switch keep their look).
  disabled      a disabled control takes no hover fill and its label's ink is at most halfway to the foreground.
  hit-box       the record's hit box is its drawn box and at least 24 x 24 logical px; the pointer 1 device px inside
                each edge hovers the control, and moved from there to 1 device px outside it, the hover goes.
  release       pressing a control fires nothing; moving out before the release fires nothing and leaves the screen
                open; releasing inside fires the control exactly once, by "release". On the main window the active
                tab is the last one, not the first, when the checks start, and a release outside also leaves the
                session's tabs in their order with the same one active (the owner API's workspace): a press moved
                2 px out of a tab reordered the tabs once (2026-11-26), unseen in the boxes when the tabs are alike;
                the first tab has no tab to its left.
  tab-order     from the pane (no control focused), Ctrl+F6 reaches the first enabled control and Tab visits every
                other once in reading order; Shift+Tab walks back (the rulebook's focus rule, 2026-11-17). Reading
                order is top to bottom, left to right; Settings' two columns are read one at a time, the section list
                first, then the page with its title bar, then the footer's button (the maintainer's rule, 2026-11-26).
  arrows        in a group, from its first control (reached as tab-order does), Down reaches the second and Up the
                first again; in a horizontal group the same with Right and Left. Arrows in a pane are the program's.
  activate-keys Enter, and separately Space, fire the focused control exactly once, by "key".
  switch-space  Space flips a focused switch's checked value.
  escape        Esc closes a popover; the focus goes back to its opener (typed text reaches the pane it opened on).
  popover       a popover lies fully inside the window and does not cover what opened it, also by the corner.
  cursor        (real window) with the pointer on a control, the pointer shows the shape RECORD.md's "Cursor shapes"
                gives its kind: the I-beam over a field, the pointing hand over every other kind, not-allowed over a
                disabled control. Read from the Xvfb with XFixes and matched against the Adwaita theme's own images
                (cursor_shape.py), so it is what the user sees.
Firing a control runs its action, so release and activate-keys fire only the screen's harmless control (SCREENS below).

Theme cards (settings-theme-cards.html; --screens settings-appearance) differ from the rulebook's kinds:
  card-size     87 logical px wide; 69 high with a name of one line, 84 with two.
  rest-colour, hover-colour  no fill of their own (hover brightens only the preview's border).
  focus-colour, border-width  keyboard focus is a plate of the accent behind the card, with no ring round it.
  tab-order     each set is one Tab stop, on its chosen card (its saved one while the window follows Omarchy).
  Their arrows and the chosen card's ring are gate_themes.py's. Window fault: theme-cards-wide -> card-size

Dialog screens, part of every run on the real window that names no screens, and run last, since each changes what the
window runs: worktree-dialog (the shell's folder is made a git repository and the palette opens "New worktree tab"),
close-question (a sleep runs in the pane and Ctrl+Shift+W asks) and tab-rename (Ctrl+Shift+R; only the field is judged,
the rest of the window is main-window's). Each opens with the keyboard on one control (Branch, Keep it, the field), so
tab-order starts there and wraps, and checks that it did. Their buttons and fields are the rulebook's kinds at its
sizes, except the rename field, which takes a tab's height (it stands in the tab's title place).

Planted faults (--simulate --fault NAME; each must fail the check named):
  hit-larger  every hit box 4 px larger than the drawn box      -> hit-box
  press-fires a control fires on press, not on release           -> release
  tab-skip    the third control in reading order skips Tab       -> tab-order
  border-2px  the focus border drawn two device pixels wide      -> border-width
  chosen-segment-no-edge  with --theme graphite-light: the chosen segment has no edge -> border-width
Window faults for the pointer's shape (--fault NAME on a boltty built with control-faults):
  cursor-arrow-on-controls  the kinds that take the hand show the arrow       -> cursor
  field-pointer             a field shows the hand, not the I-beam            -> cursor
  disabled-keeps-cursor     a disabled control keeps its kind's shape         -> cursor
AI help's window faults (--fault NAME on a boltty built with control-faults):
  ask-chip-out-of-tab-order  the Ask chip is skipped by Tab (--screens ask-input)          -> tab-order
  help-card-out-of-tab-order a help card's buttons are skipped by Tab (--screens help-panel) -> tab-order
The dialog screens' window faults (--fault NAME on a boltty built with control-faults, each on its screen):
  space-not-a-chord          Space on "Keep it" is swallowed (close-question)                -> activate-keys
  dialog-opens-unfocused     Branch does not hold the keyboard on open (worktree-dialog)     -> tab-order
  dialog-wrapper-outline     a second 1 px outline round the focused field, taking 2 px of layout
                             (worktree-dialog)                                -> border-width and height
  rename-ends-on-drag-out    a press in the field released outside ends the rename (tab-rename) -> release
"""

import json
import math
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
FAULTS = {
    "hit-larger": "hit-box",
    "press-fires": "release",
    "tab-skip": "tab-order",
    "border-2px": "border-width",
    # G3's faults, planted in the floating simulation (--floating).
    "popover-over-opener": "popover",
    "esc-loses-focus": "focus-return",
    "idle-draw": "idle-frames",
    "find-count-off": "find-count",
    "find-mark-accent": "find-highlight",
    "shift-enter-next": "find-previous",
    "icon-off": "icon-centring",
    "tab-traps-completion": "tab-completes",
    "click-takes-focus": "click-focus",
    "active-tab-grows": "tab-stable",
    "selected-segment-hover": "hover-colour",
    "chosen-segment-no-edge": "border-width",  # only a light theme has the edge: --theme graphite-light
    "palette-no-run": "filter",  # the palette drops its offer to run the typed text (real window)
    # G4's faults, planted in the Settings simulation (--settings). row-padding is the design gate's.
    "setting-not-written": "config-roundtrip",
    "switch-hit-larger": "hit-box",
    "page-control-out-of-tab-order": "tab-order",
    # A window fault (a boltty built with control-faults, real window only): a press that moves 2 px out of a
    # tab reorders the tabs, the dragged tab's own middle counted as a slot (the B2 misfire of 2026-11-26).
    "tab-slot-own-middle": "release",
    # Window faults for the pointer's shape (real window only): the kinds that take the hand show the arrow; a field
    # shows the hand; a disabled control keeps its kind's shape.
    "cursor-arrow-on-controls": "cursor",
    "field-pointer": "cursor",
    "disabled-keeps-cursor": "cursor",
    # AI help's window faults (real window only): the Ask chip (--screens ask-input) and a help card's buttons
    # (--screens help-panel) left out of the Tab order.
    "ask-chip-out-of-tab-order": "tab-order",
    "help-card-out-of-tab-order": "tab-order",
    # A window fault (real window): a disabled control drawn at full opacity, not the rulebook's disabled look; a
    # locked row's selected segment (Settings > General, Layout) then shows its full raised fill (--screens
    # settings-general).
    "disabled-full-opacity": "rest-colour",
    # A window fault: every control's label drawn one device pixel low, a whole row off where it should snap to.
    "label-low": "text-centring",
    # The dialog screens' window faults (real window only), each on its screen; the wrapper outline also fails height.
    "space-not-a-chord": "activate-keys",
    "dialog-opens-unfocused": "tab-order",
    "dialog-wrapper-outline": "border-width",
    "rename-ends-on-drag-out": "release",
    # A window fault (real window, --screens settings-appearance): theme cards wider than a sixth of the content.
    "theme-cards-wide": "card-size",
    # The windows screens' window faults (real window, --screens closed-windows or end-shells).
    "closed-dialog-hit-mismatch": "hit-box",
    "end-shells-wrong-focus": "tab-order",
    # A window fault (real window): a disabled control's label drawn at full strength, in the dark and the light
    # theme (--screens settings-sessions has disabled segments).
    "disabled-label-full-ink": "disabled",
}
# The cursor theme's images (cursor_shape.Shapes), loaded in main for a real window.
SHAPES = None
SIMULATE = "--simulate" in ARGS
if (
    SIMULATE
):  # a simulated window answers at once: pauses move a clock, they do not wait
    sys.path.insert(0, str(Path(__file__).resolve().parent))
    import virtual_clock

    virtual_clock.install()
SETTINGS = "--settings" in ARGS  # the simulation includes G4's Settings window
FLOATING = "--floating" in ARGS  # the simulation includes G3's floating screens
SCALES = [float(v) for v in arg("--scales", "1,1.5").split(",")]
THEME = arg("--theme", "graphite-dark")
KEEP = "--keep" in ARGS
HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FONTS = REPO / "assets/fonts"
APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
)
# The run's work folder: BOLTTY_CONTROLS_WORK, emptied at the start, or else a new folder of its own in the gates'
# temp folder (made in main), so two runs at once, by two people or two agents, never delete each other's window.
WORK_OVERRIDE = os.environ.get("BOLTTY_CONTROLS_WORK")
WORK = Path(WORK_OVERRIDE) if WORK_OVERRIDE else None
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "floating"))
sys.path.insert(0, str(HERE.parent / "settings"))
import chrome_pixels
import cursor_shape
import expected as expected_values
import expected_floating
from chrome_harness import Conn, Fail, RealWindow, until
from chrome_pixels import blend, grey, interior_mode
from chrome_pixels import corner_area_radius as corner_radius
from simulated_window import SimWindow

# Window size, and the config every run starts from: no restored layout, no history, no animation, the dark theme.
LOGICAL_W, LOGICAL_H = 1200, 800
CONFIG = dict(
    restore_layout=False,
    # One pane, as the screens are defined: a second startup pane (new_window_panes, default 2, checked by the c5
    # gate) would take the keys from the first pane the checks type into.
    new_window_panes=1,
    history=False,
    animations=False,
    cursor_blink="off",
    # The window's mode follows --theme, so a light run draws the light theme its expected values are for.
    theme="light" if THEME.endswith("-light") else "dark",
    # The agent picker's tools: two found on PATH and one that is not installed. Fake Tool, which the controls gate
    # fires, ends the shell of the pane it starts in, so the pane closes again and the window keeps one wide pane.
    agents=[
        dict(name="Fake Tool", command="sh -c 'kill -HUP $PPID'"),
        dict(name="Other Tool", command="true"),
        dict(name="Missing Tool", command="no-such-agent-t9"),
    ],
)

# ---------------------------------------------------------------- expected values, from expected.py at the run's scale

GHOST = {
    "menu-item",
    "list-row",
    "palette-row",
    "tab",
    "icon-button",
    "icon-button-inline",
    "button-bar",
    "segment",
    # The server card's icon button (mockups/instances-windows.html .iconbtn.sm): an icon-button 24 high.
    "card-button",
}
OUTLINED = {"button-small", "button", "button-large", "chip"}
ROWS = {"menu-item", "list-row", "palette-row"}
# The agent view's tool rows (mockups/agent-view.html .tool): no fill at rest, the accent under the pointer, the
# pressed fill on press, and a 1 px border in the border role, as the rest of the window's dividers.
BORDERED = {"agent-row"}
# The theme cards of Settings > Appearance (mockups/settings-theme-cards.html), in logical px: 4 of padding round a
# 79 x 40 preview, 6, then a name of one or two 15 px lines. No fill at rest, under the pointer or on press (hover
# brightens only the preview's border); keyboard focus is a plate of the accent behind the card, since the ring
# marks the chosen theme. Each set is one Tab stop, on its chosen card.
THEME_CARD = "theme-card"
THEME_CARD_WIDTH = 87
THEME_CARD_HEIGHTS = (69, 84)
THEME_CARD_RADIUS = 8
KINDS = {}
INLINE_FILL_ALPHA = {}  # state -> share of the foreground over the container, for the tab close button
BACKGROUND = CARD = ACCENT = PRESSED = RING = FOREGROUND = PRIMARY = PRIMARY_PRESSED = ERR = 0
BORDER_OVER = BORDER_ALPHA = 0
RING_ALPHA = DISABLED_ALPHA = TAB_ACTIVE_FILL = TAB_RING_ALPHA = INPUT_OVER = (
    INPUT_ALPHA
) = 0.0
COLOUR_TOL = EDGE_TOL = CENTRE_TOL = MIN_HIT = 0
INTER_UPM = INTER_CAP = 0
EXPECTED = {}
# The Settings section list's items are taller than the rulebook's list rows: the approved mockup's 32 px items
# (Y36), from the "settings" section of the tokens.
SECTION_ITEM_HEIGHT = None
# How far inside the Settings body a control must lie for its surroundings to be measured (logical px): a segment's
# tray reaches 2 px past it, and the checks read the pixel beyond that.
BODY_MARGIN = 4
# The selected segment's grey: raised off the switcher's pill (see expected_selected_segment).
SELECTED_SEGMENT = None
# Whether the theme is a light one, where the selected segment has an edge in the border colour.
LIGHT = False


def lightness(rgb):
    """How light a colour looks, from 0 to 255."""
    return 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]


def theme_rgb(theme, role):
    """An opaque colour of the theme's file (assets/themes)."""
    value = json.loads((REPO / "assets/themes" / f"{theme}.json").read_text(encoding="utf-8"))["colors"][role]
    return [int(value[i : i + 2], 16) for i in (1, 3, 5)]


def expected_selected_segment(theme, lift):
    """The selected segment's fill as a grey level, from the decided raised look (the tokens' switcher_pill
    selected_lift): in a dark theme the theme's muted colour `lift` of the way to its foreground, in a light theme the
    lighter of its background and card colours (the maintainer's decision of 2026-12-27). The colours are the theme
    file's (assets/themes), the palette the rulebook names for Graphite."""
    if LIGHT:
        fill = max(theme_rgb(theme, "card"), theme_rgb(theme, "background"), key=lightness)
    else:
        fill = [
            round(muted + lift * (ink - muted))
            for muted, ink in zip(theme_rgb(theme, "muted"), theme_rgb(theme, "foreground"))
        ]
    return round(sum(fill) / 3)


def grey_of(expected, role):
    """The grey level of a theme role (the Graphite colours are neutral greys)."""
    r, g, b = (int(expected["colours"][role]["hex"][i : i + 2], 16) for i in (1, 3, 5))
    return round((r + g + b) / 3)


def use_expected(scale, theme):
    """Loads expected.py's values for this scale and theme into the module's names, before each window."""
    global \
        KINDS, \
        INLINE_FILL_ALPHA, \
        BACKGROUND, \
        CARD, \
        ACCENT, \
        PRESSED, \
        RING, \
        FOREGROUND, \
        PRIMARY, \
        PRIMARY_PRESSED, \
        ERR, \
        RING_ALPHA, \
        DISABLED_ALPHA
    global \
        TAB_RING_ALPHA, \
        INPUT_OVER, \
        INPUT_ALPHA, \
        BORDER_OVER, \
        BORDER_ALPHA, \
        TAB_ACTIVE_FILL, \
        COLOUR_TOL, \
        EDGE_TOL, \
        CENTRE_TOL, \
        MIN_HIT, \
        INTER_UPM, \
        INTER_CAP, \
        EXPECTED, \
        SECTION_ITEM_HEIGHT, \
        SELECTED_SEGMENT, \
        LIGHT
    EXPECTED = expected_values.build(scale, theme)
    tokens = expected_values.load_tokens()
    SECTION_ITEM_HEIGHT = tokens["settings"]["nav_item_height"]["px"]
    LIGHT = lightness(theme_rgb(theme, "background")) > 127.5
    SELECTED_SEGMENT = expected_selected_segment(theme, tokens["switcher_pill"]["selected_lift"]["value"])
    KINDS = {}
    for kind, spec in EXPECTED["controls"].items():
        radius = None if kind in ("switch", "slider") else spec["radius"]["logical"]
        KINDS[kind] = (
            spec["height"]["logical"],
            radius,
            spec.get("text_px"),
            spec.get("text_weight"),
            spec["icon"]["logical"],
        )
    # No text size: the name starts under the preview and may take two lines, so it is not centred in the card.
    KINDS[THEME_CARD] = (THEME_CARD_HEIGHTS[0], THEME_CARD_RADIUS, None, None, 0)
    BACKGROUND, CARD, ACCENT, PRESSED, RING = (
        grey_of(EXPECTED, r)
        for r in ("background", "card", "accent", "pressed", "ring")
    )
    FOREGROUND, PRIMARY, PRIMARY_PRESSED = (
        grey_of(EXPECTED, r) for r in ("foreground", "primary", "primary_pressed")
    )
    ERR = grey_of(EXPECTED, "err")
    INLINE_FILL_ALPHA = {
        state: EXPECTED["controls"]["icon-button-inline"]["fill_alpha"][state]
        for state in ("hover", "pressed")
    }
    RING_ALPHA = EXPECTED["states"]["focus"]["ring_alpha"]
    DISABLED_ALPHA = EXPECTED["states"]["disabled"]["opacity"]
    TAB_ACTIVE_FILL = tokens["active_tab"]["fill_foreground_alpha"]["value"]
    TAB_RING_ALPHA = tokens["active_tab"]["inner_ring_foreground_alpha"]["value"]
    INPUT_OVER = round(
        sum(int(EXPECTED["colours"]["input"]["over"][i : i + 2], 16) for i in (1, 3, 5))
        / 3
    )
    INPUT_ALPHA = EXPECTED["colours"]["input"]["alpha"]
    border = tokens["themes"][theme]["border"]  # the border role: over, alpha (rulebook:46)
    BORDER_OVER = round(sum(int(border["over"][i : i + 2], 16) for i in (1, 3, 5)) / 3)
    BORDER_ALPHA = border["alpha"]
    COLOUR_TOL = EXPECTED["colour_tolerance_levels"]["value"]
    EDGE_TOL = EXPECTED["chrome"]["tab_height"]["tolerance_px"]
    CENTRE_TOL = EXPECTED["controls"]["button"]["centring_tolerance_px"]
    MIN_HIT = tokens["geometry_rules"]["hit_box_min_px"]["value"]
    from fontTools.ttLib import TTFont

    font = TTFont(str(FONTS / "Inter-Regular.ttf"))
    glyph = font["glyf"][font.getBestCmap()[ord("H")]]
    glyph.recalcBounds(font["glyf"])
    INTER_UPM, INTER_CAP = font["head"].unitsPerEm, glyph.yMax


# The screens, how to open and close each, the colour of what holds its controls (None: the pixel just outside each
# control, as drawn), and the one control the gate may fire (its label), chosen because its action changes nothing
# the rest of the run depends on. A screen that names none fails activate-keys and release until it names one.


def open_tool_view(label):
    """Opens the main window with the tools panel showing one tool, chosen through its segment as a person would."""

    def open_it(win):
        win.away()
        segment = next(
            (
                c
                for c in (win.screen("main-window") or {}).get("controls", [])
                if c["kind"] == "segment" and c["label"] == label
            ),
            None,
        )
        if segment is None:
            raise Fail(f"no switcher segment {label} in the record")
        if not segment["checked"]:
            win.move(*centre(segment["box"]))
            win.x("mousedown", "1")
            win.x("mouseup", "1")
            until(
                lambda: any(
                    c["label"] == label and c["checked"]
                    for c in (win.screen("main-window") or {}).get("controls", [])
                ),
                f"the {label} tool is shown",
                3,
            )
        win.away()

    return open_it


def open_main_window(win):
    """The main window with the Files tool shown and the last tab active: the harness opens a second tab and keeps
    the first active, so this clicks the last one (a release inside it, before the checks count anything)."""
    open_tool_view("Files")(win)
    tabs = [c for c in (win.screen("main-window") or {}).get("controls", []) if c["kind"] == "tab"]
    if len(tabs) < 2:
        raise Fail(f"the main window has {len(tabs)} tab(s); the release check needs a tab that is not the first")
    last = max(tabs, key=lambda c: c["box"][0])
    if not last["checked"]:
        win.move(*centre(last["box"]))
        win.x("mousedown", "1")
        win.x("mouseup", "1")
        try:
            until(
                lambda: any(
                    c["kind"] == "tab" and c["id"] == last["id"] and c["checked"]
                    for c in (win.screen("main-window") or {}).get("controls", [])
                ),
                "the last tab is active",
                3,
            )
        except Fail:
            # A simulated window with a planted press fault may not switch; its checks then judge it as it is.
            if win.kind != "simulated":
                raise
    win.away()


def open_context_menu(win, at=None):
    x, y = at or win.menu_point()
    win.x("mousemove", "--window", win.wid, str(int(x)), str(int(y)))
    time.sleep(0.2)
    win.x("click", "3")


def count_label(query, total):
    """The find bar's count as today's window words it (calm `scene.rs` `find_bar`)."""
    if not query:
        return ""
    if total == 0:
        return "No matches"
    return "1 match" if total == 1 else f"{total} matches"


def close_with_escape(win):
    win.key("Escape")


# G3's screens. The context menu opens as the window opens it, on a right-click in a pane. TODO(G3): every other open
# key and harmless control below is a guess until G3's key bindings exist, except the palette's, which are the real
# ones (Ctrl+Shift+P opens it; New tab changes nothing the run depends on).


def ranked_matches(labels, query):
    """The palette's matching rule, written apart from the program (boltty_state::command_palette's comment): case
    folded and trimmed; labels starting with the query first, then those with a word starting with it, then those
    holding it anywhere; scattered letters do not match; ties keep the list's order."""
    query = query.strip().lower()

    def rank(label):
        label = label.lower()
        if label.startswith(query):
            return 0
        if any(word.startswith(query) for word in re.split(r"[^0-9a-z]+", label)):
            return 1
        return 2 if query in label else None

    found = [(rank(label), place, label) for place, label in enumerate(labels)]
    return [label for r, _, label in sorted(f for f in found if f[0] is not None)]


def open_by_keys(*keys):
    def run(win):
        win.key(*keys)

    return run


def settle_tabs(win, before):
    """Waits until the window holds the terminals it held before a control fired: the agent picker's Fake Tool
    starts a pane whose shell ends itself a moment later, and a check that types into a pane must not pick that one."""
    if not hasattr(win, "owner"):
        return
    until(
        lambda: {t["tab_id"] for t in win.owner.call(1, "list_tabs")["tabs"]} == before,
        "the started pane closed again",
        8,
    )


def tab_ids(win):
    if not hasattr(win, "owner"):
        return set()
    return {t["tab_id"] for t in win.owner.call(1, "list_tabs")["tabs"]}


def open_completion(win):
    win.type("ls scripts/gate-m")
    win.key("Tab")


FLOATING_SCREENS = {
    # The pane's menu opens on a right-click at the harness's menu point, inside the first pane.
    "context-menu": dict(
        open=open_context_menu,
        close=close_with_escape,
        container="card",
        harmless="Select all",
        flip=True,
    ),
    "palette": dict(
        open=open_by_keys("ctrl+shift+p"),
        close=close_with_escape,
        container="card",
        harmless="New tab",
        adjacent=False,  # a modal list centred at the top: no opener beside it
        filter="ranked",  # best matches first (boltty_state::command_palette)
        # What the filter check types. "se" matches at every rank (Settings starts with it, a word of Next session
        # does, Close pane and Reset zoom hold it) and few enough commands that the run row after them is on screen.
        query="se",
        run_row=True,  # and last, the offer to run the typed text in the pane
        idle=True,
    ),
    # The real key: Ctrl+Shift+G opens the picker; firing "Fake Tool" starts a pane that closes itself.
    "agent-picker": dict(
        open=open_by_keys("ctrl+shift+g"),
        close=close_with_escape,
        container="card",
        harmless="Fake Tool",
        settle=settle_tabs,
        adjacent=False,
        filter=True,
        filter_keeps=("New git worktree",),  # the switch under the list is no row of it and stays
    ),
    # Tab after `ls scripts/gate-m` is the real key (today's input, kept by boltty); the files are the harness's.
    "completion-list": dict(
        open=open_completion,
        close=close_with_escape,
        container="card",
        harmless="scripts/gate-menu.sh",
        idle=True,
        tab_completes=True,  # Tab puts the highlighted row in (q2-input C1a) instead of walking the rows
    ),
    # The pane's find bar opens on Ctrl+Shift+F, as today's window does (Ctrl+F stays the shell's).
    "find-bar": dict(
        open=open_by_keys("ctrl+shift+f"),
        close=close_with_escape,
        container="card",
        harmless="Next",
        adjacent=False,  # over the pane's top right corner, not beside an opener
        find=True,
        stays_open=True,  # firing Next or Previous leaves the bar open
    ),
}


def open_editor(win):
    """The main window with an editor pane open beside the pane (its tab, Close, Split, More and the editor bar's
    items), opened as a person would: a file in the shell's folder, clicked in the Files tree. Once open it stays open
    for the screen's checks. The pane is there once its `editor-pane` landmark is drawn."""

    def has_editor():
        boxes = win.landmarks().get("editor-pane", [])
        return any(any(box) for box in boxes)

    if has_editor():
        return
    open_tool_view("Files")(win)
    if hasattr(win, "work"):
        (win.work / "home/HIH/editor.txt").write_text("alpha\n")
    row = until(
        lambda: next(
            (
                c
                for c in (win.screen("main-window") or {}).get("controls", [])
                if c["kind"] == "list-row" and c["label"] == "editor.txt"
            ),
            None,
        ),
        "editor.txt in the Files tree",
        6,
    )
    win.move(*centre(row["box"]))
    win.x("mousedown", "1")
    win.x("mouseup", "1")
    until(has_editor, "the editor pane opens", 4)
    # The tools panel goes, so the screen holds the window's chrome and the editor's bar, not the Files tree.
    win.key("ctrl+shift+b")
    until(
        lambda: not any(c["group"] == "tools" for c in (win.screen("main-window") or {}).get("controls", [])),
        "the tools panel hides",
        3,
    )
    win.away()


# The editor pane's bar is part of the main window (--editor): its controls are checked with the window's own, the
# tools panel hidden.
EDITOR_SCREENS = {
    "main-window-editor": dict(
        record="main-window",
        open=open_editor,
        close=None,
        container=None,
        # A click on the active tab keeps it active: nothing the rest of the run depends on changes. (Today's Save
        # button is gone: the mockup's editor bar has none.)
        harmless="editor.txt",
        # The click-focus check types into the terminal pane; here the editor pane has the keyboard. The main-window
        # screen checks the rule on the terminal pane.
        click_focus=False,
    ),
}
ROWS_FILE = HERE.parent / "settings/rows.json"


def switch_shows(row, value):
    """Whether a switch row shows checked for the stored `value`: the opposite for rows.json's inverted rows (AI
    features, checked while post_ai is false; Marc renamed the Post-AI switch on 2026-11-29)."""
    return bool(value) != bool(row.get("inverted"))


def open_settings_page(label):
    """Opens Settings with Ctrl+, and shows one page through its item in the section list (a list-row of group
    settings-pages, RECORD.md), as a person would."""

    def open_it(win):
        win.away()
        win.key("ctrl+comma")
        until(
            lambda: (win.screen("settings") or {}).get("controls"), "Settings opens", 5
        )
        item = next(
            (
                c
                for c in win.screen("settings")["controls"]
                if c["kind"] == "list-row"
                and c["group"] == "settings-pages"
                and c["label"] == label
            ),
            None,
        )
        if item is None:
            raise Fail(f"no Settings page {label} in the record")
        if not item["checked"]:
            win.move(*centre(item["box"]))
            win.x("mousedown", "1")
            win.x("mouseup", "1")
            until(
                lambda: (win.screen("settings") or {}).get("page") == label,
                f"the {label} page is shown",
                3,
            )
        win.away()

    return open_it


SETTINGS_PAGES = (
    "General",
    "Appearance",
    "Terminal",
    "Editor",
    "Agents",
    "History",
    "Keys",
    "AI help",
    "Accounts & models",
    "Servers",
)
SETTINGS_SCREENS = {
    f"settings-{page.lower()}": dict(
        record="settings",
        open=open_settings_page(page),
        close=close_with_escape,
        container=None,
        harmless=page,
        scroll=True,
        roundtrip=page,
    )
    for page in SETTINGS_PAGES
}
POPOVER_MAX_GAP_LOGICAL_PX = (
    16  # "next to what opened it" (G3 definition): at most this far from the opener
)

# The test popover of a boltty built with the test-popover feature (--test-popover): what every floating screen
# shares, checked before the screens exist. Ctrl+Shift+F11 opens it beside the focused control (else the tools panel
# button), Ctrl+Shift+F12 from a point near the bottom-right corner, where it must go up and left.
TEST_POPOVER_SCREENS = {
    "test-popover": dict(
        open=open_by_keys("ctrl+shift+F11"),
        close=close_with_escape,
        container="card",
        harmless="First",
        idle=True,
    ),
    "test-popover-corner": dict(
        open=open_by_keys("ctrl+shift+F12"),
        close=close_with_escape,
        container="card",
        harmless="First",
    ),
}

SCREENS = {
    # The tools panel shows one tool at a time; the main window is checked with each of the three, whose segment is the
    # screen's harmless control (clicking the shown tool's segment changes nothing).
    "main-window": dict(
        open=open_main_window,
        close=None,
        container=None,
        harmless="Files",
        click_focus=True,
    ),
    "main-window-recent": dict(
        record="main-window",
        open=open_tool_view("Recent"),
        close=None,
        container=None,
        harmless="Recent",
    ),
    "main-window-agents": dict(
        record="main-window",
        open=open_tool_view("Agents"),
        close=None,
        container=None,
        harmless="Agents",
    ),
}
if FLOATING:
    SCREENS.update(FLOATING_SCREENS)
if SETTINGS:
    SCREENS.update(SETTINGS_SCREENS)
if "--test-popover" in ARGS:
    SCREENS.update(TEST_POPOVER_SCREENS)
if "--editor" in ARGS:
    SCREENS.update(EDITOR_SCREENS)


def main_controls(win):
    return (win.screen("main-window") or {}).get("controls", [])


def make_worktree_repo(win):
    """Makes the folder the shell is in a git repository with one commit, once, with a git that reads no one's
    config."""
    folder = win.work / "home/HIH"
    if (folder / ".git").exists():
        return
    env = dict(
        os.environ,
        HOME=str(win.work / "home"),
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL="/dev/null",
        GIT_AUTHOR_NAME="Gate",
        GIT_AUTHOR_EMAIL="gate@example.invalid",
        GIT_COMMITTER_NAME="Gate",
        GIT_COMMITTER_EMAIL="gate@example.invalid",
    )
    for command in (("init", "-q", "-b", "main"), ("commit", "-q", "--allow-empty", "-m", "start")):
        subprocess.run(["git", "-C", str(folder), *command], env=env, check=True)


def open_worktree_dialog(win):
    """The worktree dialog, opened from the palette as a person would. The window learns of the new repository on its
    own time, so the palette is asked up to three times."""
    make_worktree_repo(win)
    for attempt in (1, 2, 3):
        win.key("ctrl+shift+p")
        until(lambda: (win.screen("palette") or {}).get("popover"), "the palette opens", 3)
        win.type("new worktree tab")
        try:
            until(
                lambda: any(
                    c["label"].startswith("New worktree tab")
                    for c in (win.screen("palette") or {}).get("controls", [])
                ),
                "the palette offers New worktree tab",
                3,
            )
            win.key("Return")
            until(lambda: (win.screen("worktree-dialog") or {}).get("controls"), "the worktree dialog opens", 5)
            return
        except Fail:
            if attempt == 3:
                raise
            win.key("Escape")
            time.sleep(2)


def in_close_question(control):
    return control.get("group") == "close-question"


def open_close_question(win):
    """The close question over the first pane: a sleep is started there once (Keep it leaves it running), then
    Ctrl+Shift+W asks. The key is pressed only while no question shows, since a second one closes the pane."""
    if any(in_close_question(c) for c in main_controls(win)):
        return
    if not getattr(win, "sleeping", False):
        win.key("ctrl+u")
        win.type("sleep 600.9")
        win.key("Return")
        win.sleeping = True
        time.sleep(1.5)
    win.key("ctrl+shift+w")
    until(lambda: any(in_close_question(c) for c in main_controls(win)), "the close question", 5)


def is_rename_field(control):
    return control.get("kind") == "field" and control.get("label") == "Tab name"


def open_tab_rename(win):
    if any(is_rename_field(c) for c in main_controls(win)):
        return
    win.key("ctrl+shift+r")
    until(lambda: any(is_rename_field(c) for c in main_controls(win)), "the rename field", 5)


# Keys of a screen only these use: "only" keeps the record's controls it is true for, "opens_on" names the control
# the keyboard is on when the screen opens, "container" "dialog" is a card whose switchers have their own tray.
DIALOG_SCREENS = {
    "worktree-dialog": dict(
        open=open_worktree_dialog,
        close=close_with_escape,
        container="dialog",
        harmless="Cancel",
        adjacent=False,  # a modal dialog in the middle of the window
        opens_on="Branch",
    ),
    "close-question": dict(
        record="main-window",
        open=open_close_question,
        close=close_with_escape,
        container="dialog",
        harmless="Keep it",
        only=in_close_question,
        opens_on="Keep it",
    ),
    "tab-rename": dict(
        record="main-window",
        open=open_tab_rename,
        close=close_with_escape,
        container=None,
        harmless=None,  # a field fires nothing
        only=is_rename_field,
        opens_on="Tab name",
    ),
}
# A run that names no screens covers the dialogs too, so they cannot be left out; the simulated window draws none.
for screen_name in arg("--screens", "" if SIMULATE else ",".join(DIALOG_SCREENS)).split(","):
    if screen_name in DIALOG_SCREENS:
        SCREENS[screen_name] = DIALOG_SCREENS[screen_name]


# ---------------------------------------------------------------- the windows screens (window groups)

# The project of the second open window's one tab: a git repository of its own, so the window's title is its name.
OTHER_PROJECT = "other-proj"


def owner_token(win):
    return Path(str(win.work / "window.sock") + ".owner").read_text().strip()


def windowed_conn(win, client):
    """An owner connection that claims a new window group, as a window process does (hello with a client and window
    "new"); the group stays open while the connection does."""
    conn = Conn(win.work / "window.sock")
    conn.call(3, "auth", token=owner_token(win))
    window_id = conn.call(3, "hello", client=client, window="new")["window"]
    return conn, window_id


def shell_tab(conn, cwd):
    """A shell that stays in `cwd`: without the harness's .bashrc, which ends with `cd ~/HIH` for the window's own
    panes. The server titles a window by its shells' live folders."""
    tab = conn.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
    conn.call(1, "run", tab_id=tab, argv=["bash", "--norc", "-i"], cwd=str(cwd))
    return tab


def windows_state(win):
    """Once per window: a second open window with one tab in the repository OTHER_PROJECT, which Move tab to window
    and the project switcher offer, and a closed window with two shells, which Reopen closed window… lists and End its
    shells… asks about. Both are made through the owner API as a window process makes them."""
    if getattr(win, "windows_state", None):
        return
    folder = win.work / "home" / OTHER_PROJECT
    folder.mkdir(exist_ok=True)
    env = dict(
        os.environ,
        HOME=str(win.work / "home"),
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL="/dev/null",
        GIT_AUTHOR_NAME="Gate",
        GIT_AUTHOR_EMAIL="gate@example.invalid",
        GIT_COMMITTER_NAME="Gate",
        GIT_COMMITTER_EMAIL="gate@example.invalid",
    )
    if not (folder / ".git").exists():
        for command in (("init", "-q", "-b", "main"), ("commit", "-q", "--allow-empty", "-m", "start")):
            subprocess.run(["git", "-C", str(folder), *command], env=env, check=True)
    other, other_id = windowed_conn(win, "gate-controls-other")
    # Named, so the window's title is known whatever the server learns of the tab's folder (contract section 1.4: the
    # project, or the first tab's name).
    other.call(3, "tab_rename", tab_id=shell_tab(other, folder), name=OTHER_PROJECT)
    closed, closed_id = windowed_conn(win, "gate-controls-closed")
    for _ in range(2):
        shell_tab(closed, win.work / "home")
    closed.call(3, "window_close", window=closed_id)
    closed.stream.close()
    primary_id = None

    def primary():
        listed = win.owner.call(3, "windows_list")["windows"]
        return next(
            (w["id"] for w in listed if w["state"] == "open" and w["id"] != other_id),
            None,
        )

    primary_id = until(primary, "the window's own group in windows_list", 10)
    until(
        lambda: any(
            w["id"] == closed_id and w["state"] == "closed" for w in win.owner.call(3, "windows_list")["windows"]
        ),
        "the closed window in windows_list",
        10,
    )
    win.windows_state = dict(other=other, other_id=other_id, closed_id=closed_id, primary_id=primary_id)
    time.sleep(1)  # the window learns of the groups on its own time


def click_control(win, screen, label, button="1"):
    control = until(
        lambda: next(
            (c for c in (win.screen(screen) or {}).get("controls", []) if c["label"] == label and c["enabled"]),
            None,
        ),
        f"{label} on {screen}",
        5,
    )
    win.move(*centre(control["box"]))
    time.sleep(0.2)
    win.x("click", button)
    return control


def open_app_menu(win):
    windows_state(win)
    click_control(win, "main-window", "Boltty menu")
    until(lambda: (win.screen("app-menu") or {}).get("controls"), "the app menu opens", 5)


def about_shown(win):
    """The About dialog is drawn on the main window: its card's landmark "about" has a size while it shows."""
    return any(box[2] for box in win.landmarks().get("about") or [])


def close_about(win, terminals):
    """About Boltty, the app menu's harmless row, opens the About dialog: Escape closes it again."""
    until(lambda: about_shown(win), "About opens", 3)
    for _ in range(3):
        if not about_shown(win):
            return
        win.key("Escape")
        time.sleep(0.4)
    until(lambda: not about_shown(win), "About closes", 3)


def side_rows(win):
    return win.landmarks().get("side-tab-row") or []


def side_tabs_on(win):
    """The side tabs, switched on from the palette as a person would, when they are not on yet: a tab's menu and the
    project switcher belong to them."""
    if any(box[2] for box in side_rows(win)):
        return
    win.key("ctrl+shift+p")
    until(lambda: (win.screen("palette") or {}).get("popover"), "the palette opens", 3)
    win.type("switch to side tabs")
    time.sleep(0.4)
    win.key("Return")
    until(lambda: any(box[2] for box in side_rows(win)), "the side tabs show", 5)
    time.sleep(0.5)


def open_tab_menu(win):
    """A tab's menu opens on a right-click on its row in the side tabs."""
    windows_state(win)
    side_tabs_on(win)
    box = next(box for box in side_rows(win) if box[2])
    x, y = centre(box)
    win.x("mousemove", "--window", win.wid, str(int(x)), str(int(y)))
    time.sleep(0.2)
    win.x("click", "3")
    until(lambda: (win.screen("tab-menu") or {}).get("controls"), "the tab menu opens", 5)


def open_move_menu(win):
    if not (win.screen("tab-menu") or {}).get("controls"):
        open_tab_menu(win)
    click_control(win, "tab-menu", "Move tab to window")
    until(lambda: (win.screen("move-to-window") or {}).get("controls"), "Move tab to window opens", 5)


def close_menus(win):
    for _ in range(3):
        if not any((win.screen(s) or {}).get("controls") for s in ("move-to-window", "tab-menu")):
            return
        win.key("Escape")
        time.sleep(0.3)


def move_tabs_back(win, terminals):
    """The move menu's harmless row moves the tab into the other window: the owner moves every tab but the other
    window's own back, so the window is as it was."""
    state = win.windows_state
    listed = {w["id"]: w for w in win.owner.call(3, "windows_list")["windows"]}
    own = listed[state["other_id"]]["tabs"][:1]
    for tab in listed[state["other_id"]]["tabs"]:
        if tab not in own:
            win.owner.call(3, "tab_move", tab_id=tab, window=state["primary_id"])
    close_menus(win)
    time.sleep(0.5)


def open_closed_windows(win):
    if (win.screen("closed-windows") or {}).get("controls"):
        return
    open_app_menu(win)
    click_control(win, "app-menu", "Reopen closed window…")
    until(lambda: (win.screen("closed-windows") or {}).get("controls"), "Closed windows opens", 5)


def question_open(win):
    return any(in_close_question(c) for c in main_controls(win))


def keep_shells(win, terminals):
    """End its shells…, the list's harmless button, opens the question: Escape keeps the shells and goes back."""
    for _ in range(3):
        if not question_open(win):
            return
        win.key("Escape")
        time.sleep(0.4)
    until(lambda: not question_open(win), "the question closes", 3)


def open_end_shells(win):
    """End its shells… reached by keyboard, as the close question is reached with Ctrl+Shift+W: Ctrl+F6 into the
    list, Tab to the button, Enter. A question opened by a click shows no focus ring until a key is pressed (the
    window's rule for every control), so the ring checks need it opened from the keyboard."""
    if question_open(win):
        return
    open_closed_windows(win)

    def focused_label():
        record = win.screen("closed-windows") or {}
        focus = record.get("focus")
        return next((c["label"] for c in record.get("controls", []) if c["id"] == focus), None)

    win.key("ctrl+F6")
    until(lambda: focused_label() is not None, "the keyboard in the closed windows list", 3)
    for _ in range(4):
        if focused_label() == "End its shells…":
            break
        win.key("Tab")
        time.sleep(0.2)
    until(lambda: focused_label() == "End its shells…", "End its shells… reached by Tab", 2)
    win.key("Return")
    until(lambda: question_open(win), "End its shells asks", 5)


def close_end_shells(win):
    """Escape keeps the shells and goes back to the list; a second Escape closes the list."""
    for _ in range(4):
        if not question_open(win) and not (win.screen("closed-windows") or {}).get("controls"):
            return
        win.key("Escape")
        time.sleep(0.4)


def open_project_switcher(win):
    windows_state(win)
    side_tabs_on(win)
    win.key("ctrl+alt+p")
    until(lambda: (win.screen("project-switcher") or {}).get("controls"), "the project switcher opens", 5)


# The screens the windows gate (scripts/windows/gate_windows_ui.py WC2) names, each set up as a person reaches it.
# "width" is the dialog's landmark and its width in logical px (contract-windows.md section 5).
WINDOWS_SCREENS = {
    "app-menu": dict(
        open=open_app_menu,
        close=close_with_escape,
        container="card",
        harmless="About Boltty",
        settle=close_about,
    ),
    "tab-menu": dict(
        open=open_tab_menu,
        close=close_menus,
        container="card",
        harmless="Copy attach command",
    ),
    "move-to-window": dict(
        open=open_move_menu,
        close=close_menus,
        container="card",
        harmless=OTHER_PROJECT,
        settle=move_tabs_back,
    ),
    "closed-windows": dict(
        open=open_closed_windows,
        close=close_with_escape,
        # The selected row is filled (contract: rows with "selected"), so its buttons' ground is read beside them.
        container=None,
        harmless="End its shells…",
        settle=keep_shells,
        adjacent=False,
        width=("closed-windows", 540),
    ),
    "end-shells": dict(
        record="main-window",
        open=open_end_shells,
        close=close_end_shells,
        container="dialog",
        harmless="Keep it",
        only=in_close_question,
        opens_on="Keep it",
        adjacent=False,
        width=("close-question", 480),
    ),
    "project-switcher": dict(
        open=open_project_switcher,
        close=close_with_escape,
        container="card",
        # The row of the project this window shows (its tabs are in no repository): choosing it changes nothing.
        harmless="Other",
        adjacent=False,
    ),
    "settings-sessions": dict(
        record="settings",
        open=open_settings_page("Sessions"),
        close=close_with_escape,
        container=None,
        harmless="Sessions",
        scroll=True,
        roundtrip="Sessions",
    ),
}
# Named only: they need a second open window and a closed one, which no other screen expects. A Settings page named
# in --screens counts too, without --settings (which also selects the Settings simulation).
for screen_name in arg("--screens", "").split(","):
    if screen_name in WINDOWS_SCREENS:
        SCREENS[screen_name] = WINDOWS_SCREENS[screen_name]
    elif screen_name in SETTINGS_SCREENS and not SIMULATE:
        SCREENS[screen_name] = SETTINGS_SCREENS[screen_name]


def ask_segment_checked(win):
    return any(
        c["kind"] == "segment" and c["label"] == "Ask" and c["checked"]
        for c in (win.screen("main-window") or {}).get("controls", [])
    )


def open_ask_input(win):
    """The main window (as open_main_window leaves it) with its input in Ask: the input switch, the model chip and the
    prompt. Ctrl+Shift+K toggles Ask, so it is pressed only when the input is not in Ask yet (the screen is opened
    again between checks, and the main window never closes)."""
    open_main_window(win)
    if not ask_segment_checked(win):
        win.key("ctrl+shift+k")
    until(
        lambda: any(
            c["kind"] == "segment" and c["label"] == "Ask" and c["checked"]
            for c in (win.screen("main-window") or {}).get("controls", [])
        ),
        "the input in Ask",
        3,
    )


# Ask in the input (AI help, plan step A), named on its own (--screens ask-input) because it needs a model in the
# config: one local model, with nothing listening at its endpoint, since no check here sends a question. The Ask
# segment is the harmless control: firing the segment already chosen changes nothing.
if "ask-input" in arg("--screens", ""):
    CONFIG["ai_models"] = [
        {
            "name": "local-fast",
            "kind": "local",
            "server": "lmstudio",
            "protocol": "openai",
            "url": "http://127.0.0.1:9/v1",
            "model": "qwen3-coder-30b-a3b",
        },
    ]
    CONFIG["ai_default"] = "local-fast"
    SCREENS["ask-input"] = {
        "record": "main-window",
        "open": open_ask_input,
        # No close: the record is the main window's, always open, so the screen is opened by open_ask_input each time.
        "close": None,
        "container": None,
        "harmless": "Ask",
    }


def help_panel_shown(win):
    """Whether the help panel is drawn: its landmark's latest box has an area (RealWindow keeps no landmark helper of
    its own, so the record is read directly)."""
    box = [0, 0, 0, 0]
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == "help-panel" and line.get("index", 0) == 0:
            box = line.get("box") or box
    return box[2] > 0 and box[3] > 0


def open_help_panel(win):
    """The main window (as open_main_window leaves it) with the help panel open (Ctrl+Shift+H) and one answer in it on
    the fake model's `explain` scenario, so its two command cards are among the controls."""
    open_main_window(win)
    if not help_panel_shown(win):
        win.key("ctrl+shift+h")
    until(
        lambda: help_panel_shown(win),
        "the help panel",
        3,
    )
    if not any(
        str(c.get("group", "")).startswith("help-card:")
        for c in (win.screen("main-window") or {}).get("controls", [])
    ):
        win.type("why did the build fail?")
        win.key("Return")
    until(
        lambda: (
            sum(
                1
                for c in (win.screen("main-window") or {}).get("controls", [])
                if str(c.get("group", "")).startswith("help-card:")
            )
            >= 4
        ),
        "the answer's two command cards",
        10,
    )


# The help panel (AI help, plan step P), named on its own (--screens help-panel): a fake model server on `explain`
# (scripts/ai-help, never a real model) answers the screen's question with two command cards. A card's Copy is the
# harmless control: it only changes the clipboard.
if "help-panel" in arg("--screens", ""):
    sys.path.insert(0, str(REPO / "scripts/ai-help"))
    import atexit

    from gate_ai_help import FakeModel

    HELP_FAKE = FakeModel("explain").__enter__()
    atexit.register(HELP_FAKE.__exit__)
    CONFIG["ai_models"] = [
        {
            "name": "local-fast",
            "kind": "local",
            "server": "lmstudio",
            "protocol": "openai",
            "url": HELP_FAKE.url,
            "model": "qwen3-coder-30b-a3b",
        },
    ]
    CONFIG["ai_default"] = "local-fast"
    SCREENS["help-panel"] = {
        "record": "main-window",
        "open": open_help_panel,
        # No close, as for ask-input: open_help_panel opens the panel only when it is closed, and asks only once.
        "close": None,
        "container": None,
        "harmless": "Copy",
    }

RECORD_FIELDS = {
    "id",
    "kind",
    "label",
    "box",
    "hit",
    "state",
    "enabled",
    "tab",
    "group",
    "axis",
    "checked",
    "primary",
    "label_box",
    "icon",
}

# ---------------------------------------------------------------- results

FAILED, PASSED = [], {}


def check(name, screen, scale, ok, what, expected, observed):
    key = (name, screen, scale)
    if ok:
        PASSED[key] = PASSED.get(key, 0) + 1
    else:
        line = f"FAIL: {name} {screen} @{scale:g} {what}: expected {expected}, observed {observed}"
        FAILED.append(line)
        print(line, flush=True)
    return ok


# ---------------------------------------------------------------- pixels


def fill_height(a, box, fill, radius, edge=None):
    return chrome_pixels.fill_height(a, box, fill, radius, edge, COLOUR_TOL)


def near(value, expected, tol=None):
    return abs(value - expected) <= (COLOUR_TOL if tol is None else tol)


def fill_sample(a, ctl, inset):
    """The control's fill colour: the commonest grey inside its border; for a switch, a point of the track clear of
    the knob (the knob sits at the end the value names). The rename field opens with its name selected, so its fill
    is read in the strip above the text."""
    if ctl["kind"] == THEME_CARD:
        # The preview fills the card's middle, so the card's own fill is read in the padding left of its name: two
        # logical px in from the left, ten up from the bottom, clear of the chosen card's ring and of the corner.
        x, y, w, h = ctl["box"]
        scale = w / THEME_CARD_WIDTH
        return grey(a, x + round(2 * scale), y + h - round(10 * scale))
    if is_rename_field(ctl):
        x, y, w, h = ctl["box"]
        return interior_mode(a, [x, y, w, h // 4], inset)
    if ctl["kind"] != "switch":
        return interior_mode(a, ctl["box"], inset)
    x, y, w, h = ctl["box"]
    track_x = x + h // 2 if ctl.get("checked") else x + w - h // 2
    return grey(a, track_x, y + h // 2)


def hair(scale):
    """A border is one device pixel at every scale (rulebook, Amendments)."""
    return EXPECTED["chrome"]["hairline_device_px"]["device"]


def ring_width(scale):
    return EXPECTED["chrome"]["focus_ring_width"]["device_rounded"]


def radius_px(kind, box, scale):
    r = KINDS[kind][1]
    return box[3] / 2 if r is None else r * scale


def side_coverage(box, radius, px, py):
    """How much of device pixel (px, py) a rounded box with whole-pixel edges covers, for a pixel on its left or
    right edge: 1 on the straight part; on a round end, the antialiased coverage at the pixel's centre, half a pixel
    either side of the curve (clamp(0.5 - signed distance)). A pill's middle row lies half a pixel from its circles'
    centres when its height is even, so even a whole-pixel edge there is not fully covered."""
    x, y, w, h = box
    cx, cy = px + 0.5, py + 0.5
    top, bottom = y + radius, y + h - radius
    if top <= cy <= bottom or radius <= 0:
        return 1.0
    centre_y = top if cy < top else bottom
    centre_x = x + radius if cx < x + w / 2 else x + w - radius
    distance = math.hypot(cx - centre_x, cy - centre_y) - radius
    return min(1.0, max(0.0, 0.5 - distance))


_REFERENCE = {}


def reference_rows(label, px, weight):
    """The label rendered from the Inter file at 100 x px: ink per fine row, the baseline's fine row and fine rows
    per pixel."""
    key = (label, px, weight)
    if key not in _REFERENCE:
        size = int(round(px * 100))
        name = {400: "Regular", 500: "Medium", 600: "SemiBold"}[weight]
        font = ImageFont.truetype(str(FONTS / f"Inter-{name}.ttf"), size)
        left, top, right, bottom = font.getbbox(label, anchor="ls")
        im = Image.new("L", (right - left + 20, bottom - top + 20))
        base = 10 - top
        ImageDraw.Draw(im).text(
            (10 - left, base), label, font=font, fill=255, anchor="ls"
        )
        rows = np.asarray(im).astype(float).sum(axis=1)
        _REFERENCE[key] = (rows, base, size / px)
    return _REFERENCE[key]


def snapped_baseline(centred):
    """The device row a window should put a baseline on, for a centred position in device px. gpui-ce draws every
    glyph's baseline on a whole device pixel (window.rs quantize_glyph_origin: one vertical subpixel position, halves
    rounded toward zero), so an exactly centred baseline is not drawable: at 1.5 a 32 px button's is 0.45 px between
    two rows. Judged against the row it should snap to, the check keeps its tolerance for the ink fit alone."""
    return math.ceil(centred - 0.5)


def baseline_offset(a, ctl, scale, background):
    """Measured baseline minus the one the window should draw, in device px: that of a label whose cap height is
    centred in the box, snapped to its device row (snapped_baseline)."""
    kind = ctl["kind"]
    px, weight = KINDS[kind][2] * scale, KINDS[kind][3]
    if kind == "tab" and ctl.get("checked"):
        weight = 500
    x, y, w, h = ctl["box"]
    lx, _, lw, _ = ctl["label_box"]
    y0, y1 = int(y), int(y + h)
    x0, x1 = (
        max(int(math.floor(lx)) - 1, int(x)),
        min(int(math.ceil(lx + lw)) + 1, int(x + w)),
    )
    ink = np.abs(a[y0:y1, x0:x1].mean(axis=2) - background)
    ink[ink < 2] = 0
    measured = ink.sum(axis=1)
    if measured.sum() <= 0:
        return None
    measured = measured / measured.sum()
    rows, base, fine = reference_rows(ctl["label"], px, weight)
    cum = np.concatenate([[0.0], np.cumsum(rows)])

    def predicted(b):
        edges = (np.arange(y0, y1 + 1) - b) * fine + base
        p = np.diff(np.interp(edges, np.arange(len(cum)), cum))
        return p / p.sum() if p.sum() > 0 else p

    expected = y + h / 2 + INTER_CAP / INTER_UPM * px / 2
    candidates = np.arange(expected - 3, expected + 3, 0.01)
    errors = [((predicted(b) - measured) ** 2).sum() for b in candidates]
    return float(candidates[int(np.argmin(errors))] - snapped_baseline(expected))


def icon_centre_offset(a, ctl, background):
    """(across, down): the icon ink's middle minus the box's middle, in device px, from the ink's extent with the
    partly covered edge rows and columns counted by their coverage."""
    ix, iy, iw, ih = ctl["icon"]
    x0, y0, x1, y1 = (
        int(ix) - 1,
        int(iy) - 1,
        int(math.ceil(ix + iw)) + 1,
        int(math.ceil(iy + ih)) + 1,
    )
    ink = np.abs(a[y0:y1, x0:x1].mean(axis=2) - background)
    if ink.max() <= 0:
        return None
    ink = ink / ink.max()

    def extent(profile, origin):
        idx = np.where(profile > 0.02)[0]
        first, last = idx[0], idx[-1]
        return origin + first + 1 - profile[first], origin + last + profile[last]

    top, bottom = extent(ink.max(axis=1), y0)
    left, right = extent(ink.max(axis=0), x0)
    bx, by, bw, bh = ctl["box"]
    return (left + right) / 2 - (bx + bw / 2), (top + bottom) / 2 - (by + bh / 2)


# ---------------------------------------------------------------- the checks


def contains(outer, inner):
    """True when box `inner` lies wholly within box `outer`."""
    ox, oy, ow, oh = outer
    ix, iy, iw, ih = inner
    return ox <= ix and oy <= iy and ix + iw <= ox + ow and iy + ih <= oy + oh


def inside(box, x, y):
    return box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3]


def rect_distance(a, b):
    """The distance between two boxes [x, y, w, h]: 0 when they touch or overlap."""
    dx = max(a[0] - (b[0] + b[2]), b[0] - (a[0] + a[2]), 0)
    dy = max(a[1] - (b[1] + b[3]), b[1] - (a[1] + a[3]), 0)
    return math.hypot(dx, dy)


def covers(box, opener):
    """Whether a popover's box covers its opener: overlaps a control's box, or holds the point of a right-click (an
    opener of no size), counting the box's top and left edges as inside it."""
    x, y, w, h = opener
    if w == 0 and h == 0:
        return box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3]
    return overlaps(box, opener)


def overlaps(a, b):
    return (
        a[0] < b[0] + b[2]
        and b[0] < a[0] + a[2]
        and a[1] < b[1] + b[3]
        and b[1] < a[1] + a[3]
    )


def values_match(got, expected, tolerance):
    """Equal values; numbers may differ by the tolerance (a stored float is not an exact decimal)."""
    numbers = (int, float)
    if (
        isinstance(got, numbers)
        and isinstance(expected, numbers)
        and not isinstance(got, bool)
        and not isinstance(expected, bool)
    ):
        return abs(got - expected) <= tolerance
    return got == expected


def centre(box):
    return int(box[0] + box[2] / 2), int(box[1] + box[3] / 2)


def reading_order(controls):
    """The controls' ids in reading order: line by line, top to bottom, and left to right along a line, a line being
    the controls whose boxes share a centre (a 28 px icon button and a 24 px button side by side in a title bar are
    one line, read left to right). A panel of two columns is read a column at
    a time (the maintainer's rule of 2026-11-26): Settings' section list (its list-rows in group settings-pages) first, then
    the page beside it top to bottom, its title bar first and every row in the order the page lays them out (rows
    scrolled out of view included), and last the footer's "Open settings file", which sits below the page."""

    def place(c):
        if c["kind"] == "list-row" and c.get("group") == "settings-pages":
            part = 0
        elif c["kind"] == "button" and c["label"] == "Open settings file":
            part = 2
        else:
            part = 1
        return (part, round(c["box"][1] + c["box"][3] / 2), round(c["box"][0]))

    return [c["id"] for c in sorted(controls, key=place)]


def tab_stops(controls):
    """The controls Tab visits: every enabled one, but of each set of theme cards only the chosen card (the one with
    the faint check while the window follows Omarchy)."""
    chosen = {}
    for c in controls:
        if c["kind"] == THEME_CARD and (c.get("checked") or c.get("saved")):
            chosen.setdefault(c.get("group"), c["id"])
    return [c for c in controls if c["enabled"] and (c["kind"] != THEME_CARD or chosen.get(c.get("group")) == c["id"])]


def name_of(ctl):
    return f'{ctl["kind"]} "{ctl["label"]}"'


def border_blend(ctl, fill):
    """The grey the outermost pixel of a control shows: its fill under its border (the border is drawn on the fill)."""
    kind = ctl["kind"]
    if kind in OUTLINED or kind in ("field", "text-area", "switch", "slider"):
        over, alpha = INPUT_OVER, INPUT_ALPHA
    elif kind == "tab" and ctl.get("checked") and ctl.get("group") != "editor-tabs":
        # The active window tab keeps its inner ring; the active editor tab is marked by its plate alone.
        over, alpha = FOREGROUND, TAB_RING_ALPHA
    elif kind in BORDERED or (kind == "segment" and ctl.get("checked") and LIGHT):
        over, alpha = BORDER_OVER, BORDER_ALPHA
    else:
        return fill
    return blend(fill, over, alpha)


def expected_fill(ctl, state, container):
    """The fill a control should show in `state` over `container`. A disabled control is drawn whole at the
    rulebook's disabled opacity (states.disabled, rulebook:156), so its fill is the enabled one at that opacity over
    the container: a selected segment of a locked row is half its raised fill over the tray. It takes no hover or
    press, so it is the rest fill whatever the pointer does."""
    fill = enabled_fill(ctl, state if ctl["enabled"] else "rest", container)
    if fill is None or ctl["enabled"]:
        return fill
    return round(blend(container, fill, DISABLED_ALPHA))


def enabled_fill(ctl, state, container):
    """The fill of an enabled control in `state` over `container` (a disabled one shows its rest fill)."""
    kind = ctl["kind"]
    if kind == THEME_CARD:
        return ACCENT if state == "focus" else container
    if kind == "icon-button-inline":
        # No fill at rest; hover and press lay the foreground over whatever is under it (rulebook, Amendments).
        alpha = INLINE_FILL_ALPHA.get(state)
        return (
            container if alpha is None else round(blend(container, FOREGROUND, alpha))
        )
    if kind == "slider":
        return ACCENT  # a track of one look in every state, as the switch
    if kind == "switch":
        return (
            PRIMARY if ctl.get("checked") else ACCENT
        )  # one look in every state (rulebook, Amendments)
    if ctl.get("danger") and kind == "button":
        # A button that ends something (End N shells): the theme's error colour in every state (contract-windows.md
        # section 5, "danger fill --err").
        return ERR
    if ctl.get("primary"):
        return {
            "rest": PRIMARY,
            "hover": PRIMARY_PRESSED,
            "pressed": PRIMARY_PRESSED,
            "focus": PRIMARY,
        }[state]
    rest = container
    if kind == "tab" and ctl.get("checked"):
        rest = round(blend(container, FOREGROUND, TAB_ACTIVE_FILL))
    elif kind == "segment" and ctl.get("checked"):
        # The selected segment keeps its own raised fill under the pointer and in focus; only a press changes it.
        return PRESSED if state == "pressed" and ctl["enabled"] else SELECTED_SEGMENT
    elif kind in ROWS and ctl.get("checked"):
        rest = ACCENT  # the selected row of a list (rulebook token table: accent is "hover, selected row")
    if state == "rest" or not ctl["enabled"] or kind in ("field", "text-area"):
        return rest
    if state == "hover":
        return ACCENT
    if state == "pressed":
        return PRESSED
    return ACCENT if kind in ROWS or kind in BORDERED else rest


class Screen:
    def __init__(self, win, name, spec):
        self.win, self.name, self.spec, self.s = win, name, spec, win.scale
        self.record_name = spec.get("record", name)  # the screen's name in the record
        self.record = None

    def ok(self, check_name, ok, what, expected, observed):
        return check(check_name, self.name, self.s, ok, what, expected, observed)

    def current(self):
        return self.win.screen(self.record_name)

    def controls(self):
        """The controls in view: a page that scrolls records the others too, with `visible` false."""
        r = self.current()
        return self.in_view(r)["controls"] if r else []

    def control(self, cid):
        r = self.current()
        return next((c for c in (r["controls"] if r else []) if c["id"] == cid), None)

    def is_open(self):
        return bool(self.controls())

    def open(self, **kw):
        if self.spec["close"] and self.is_open():
            return self.current()
        self.spec["open"](self.win, **kw)
        try:
            until(self.is_open, f"{self.name} opens and records its controls", 5)
        except Fail:
            return None
        time.sleep(0.3)
        self.record = self.in_view(self.current())
        self.all_at_open = self.judged(self.current()["controls"])
        return self.record

    def judged(self, controls):
        """The controls this screen is about: all of them, or those the screen's "only" is true for."""
        only = self.spec.get("only")
        return [c for c in controls if only is None or only(c)]

    def in_view(self, record):
        """The record with only the controls in view (the same record when everything is). In Settings, whose body
        scrolls between its title bar and its footer, a control in the body also needs BODY_MARGIN logical px of the
        body around it: the checks read pixels just outside a control (a segment's tray around it), and at the
        body's edge those pixels are the title bar's or the footer's, not the control's surroundings."""
        top, bottom = self.body_edges()

        def shown(c):
            if not c.get("visible", True):
                return False
            if top is None:
                return True
            y, h = c["box"][1], c["box"][3]
            if y < top or y >= bottom:
                return True  # in the title bar or the footer, not in the body
            margin = BODY_MARGIN * self.s
            return y >= top + margin and y + h <= bottom - margin

        return dict(record, controls=[c for c in self.judged(record["controls"]) if shown(c)])

    def body_edges(self):
        """The Settings body's top and bottom in device px (the title bar's bottom and the footer's top), or
        (None, None) on a screen without them."""
        if self.record_name != "settings":
            return None, None
        marks = self.win.landmarks()
        header = (marks.get("settings-header") or [None])[0]
        footer = (marks.get("settings-footer") or [None])[0]
        if not header or not footer or not header[3] or not footer[3]:
            return None, None
        return header[1] + header[3], footer[1]

    def close(self):
        if self.spec["close"] and self.is_open():
            self.spec["close"](self.win)
            try:
                until(lambda: not self.is_open(), f"{self.name} closes", 3)
            except Fail:
                pass

    def clear_focus(self):
        """No control has the focus: a click on empty chrome ground (which leaves the pane its keyboard), then Escape
        if a control still has it, which gives the keyboard back to the pane."""
        x, y = self.rest_point()
        self.win.move(x, y)
        self.win.x("mousedown", "1")
        self.win.x("mouseup", "1")
        time.sleep(0.3)
        if (self.current() or {}).get("focus") is not None:
            self.win.key("Escape")
            time.sleep(0.3)

    def settle(self, terminals):
        """Lets what a fired control started finish, when the screen says how to wait for it."""
        if self.spec.get("settle"):
            try:
                self.spec["settle"](self.win, terminals)
            except Fail as error:
                self.ok(
                    "settle", False, "after firing", "the window back as it was", error
                )

    def reopen(self, **kw):
        self.close()
        self.clear_focus()
        return self.open(**kw)

    def container(self, a, ctl):
        if ctl["kind"] == THEME_CARD:
            # Cards stand 2 px apart, so the ground is read there: farther left is the neighbour, ringed when chosen.
            x, y, w, h = ctl["box"]
            return grey(a, x - round(self.s), y + h - round(10 * self.s))
        if self.spec["container"] == "card" or (self.spec["container"] == "dialog" and ctl["kind"] != "segment"):
            return CARD
        if ctl["kind"] == "segment":
            return self.tray_colour(a, ctl)
        x, y, w, h = ctl["box"]
        # The ground is read just beyond the focus ring, one pixel clear of it, except for the agent view's prompt
        # field: its prompt box draws its outline 4 logical px outside the field (SPACE_4 inside a box with a one-pixel
        # edge), which at 1x is two pixels beyond the 2 px ring. That field's ground is the box's fill, one pixel
        # beyond the ring.
        clear = 1 if self.name == "agent-view" and ctl["kind"] == "field" else 2
        return grey(a, x - ring_width(self.s) - clear, y + h / 2)

    def tray_colour(self, a, ctl):
        """The switcher tray's colour, read off another unselected segment of the same switcher (a segment's own
        surroundings are covered by its focus ring), which shows the tray at rest. A window can hold switchers on
        different grounds (the tools panel's footer, a pane's command bar), so only its own group's tray counts."""
        other = next(
            (
                c
                for c in self.controls()
                if c["kind"] == "segment"
                and c.get("group") == ctl.get("group")
                and c["id"] != ctl["id"]
                and not c.get("checked")
                and c["enabled"]
            ),
            None,
        )
        if other is not None:
            return fill_sample(a, other, hair(self.s) + 1)
        # No other unselected segment (a two-segment switcher with its sibling selected): the tray just above that
        # sibling, which this segment's focus ring does not cover.
        sibling = next(
            (
                c
                for c in self.controls()
                if c["kind"] == "segment"
                and c.get("group") == ctl.get("group")
                and c["id"] != ctl["id"]
            ),
            ctl,
        )
        x, y, w, _ = sibling["box"]
        return grey(a, x + w / 2, y - 1)

    def rest_point(self):
        """A pointer position over no control and inside no popover: the popover's opener when there is one."""
        r = self.current()
        if r and r.get("popover"):
            ox, oy, ow, oh = r["popover"]["opener"]
            if not any(inside(c["hit"], ox, oy) for c in r["controls"]) and not inside(
                r["popover"]["box"], ox, oy
            ):
                return int(ox), int(oy)
        # Chrome ground, never a pane: a click there leaves the pane its keyboard, a click in a pane gives it.
        panes = (self.win.landmarks() or {}).get("pane") or []
        controls = r["controls"] if r and self.spec.get("only") else self.controls()
        for fy in (0.5, 0.95, 0.2, 0.8, 0.985, 0.02):
            for fx in (0.95, 0.6, 0.3):
                x, y = int(fx * self.win.pw), int(fy * self.win.ph)
                if (
                    not any(inside(c["hit"], x, y) for c in controls)
                    and not any(inside(box, x, y) for box in panes)
                    and not (
                        r and r.get("popover") and inside(r["popover"]["box"], x, y)
                    )
                ):
                    return x, y
        return 2, 2

    def outside_point(self, ctl):
        """A point 2 device px outside the control and outside every control, inside the popover if any."""
        x, y, w, h = ctl["box"]
        cx, cy = centre(ctl["box"])
        pop = (self.current() or {}).get("popover")
        for px_, py_ in (
            (x - 2, cy),
            (x + w + 1, cy),
            (cx, y - 2),
            (cx, y + h + 1),
            (x - 2 - ring_width(self.s), cy),
        ):
            if any(
                inside(c["box"], px_, py_) or inside(c["hit"], px_, py_)
                for c in self.controls()
            ):
                continue
            if pop and not inside(pop["box"], px_, py_):
                continue
            return px_, py_
        return self.rest_point()

    def height_of(self, c):
        """A control's height in device px: its kind's, or for an icon button inside another control (a tab's close,
        a row's action) the rulebook's in-row height, or for an item of the Settings section list its own (Y36)."""
        if c["kind"] == "list-row" and c.get("group") == "settings-pages":
            return SECTION_ITEM_HEIGHT * self.s
        if is_rename_field(c):
            # The rename field stands in a tab's title place and takes a tab's height, as the side tabs' filter does;
            # every other field is the rulebook's field.
            return KINDS["tab"][0] * self.s
        if c["kind"] == THEME_CARD:  # one line of name or two; no entry in the rulebook
            return min((h * self.s for h in THEME_CARD_HEIGHTS), key=lambda h: abs(c["box"][3] - h))
        in_rows = EXPECTED["controls"][c["kind"]].get("height_in_rows")
        if in_rows and any(
            o["id"] != c["id"] and contains(o["box"], c["box"]) for o in self.record["controls"]
        ):
            return in_rows["logical"] * self.s
        return KINDS[c["kind"]][0] * self.s

    def wait_state(self, cid, state, timeout=3.0):
        try:
            return until(
                lambda: (self.control(cid) or {}).get("state") == state, "", timeout
            )
        except Fail:
            return False

    def wait_leave(self, cid, timeout):
        """Waits until the record no longer shows control `cid` hovered, at most `timeout` seconds."""
        try:
            until(
                lambda: (self.control(cid) or {}).get("state") != "hover", "", timeout
            )
        except Fail:
            pass

    # Each check below reads the record taken when the screen opened.
    def dialog_width(self, a):
        """The dialog card's drawn width, border included, measured in the screenshot across its middle row: from
        just inside each side of its landmark outward to the first pixel of the scrim around it. A landmark may lie on
        the border or just inside it; the pixels decide."""
        width = self.spec.get("width")
        if not width:
            return
        landmark, logical = width
        box = (self.win.landmarks().get(landmark) or [None])[0]
        if not box or not box[2]:
            self.ok("dialog-width", False, landmark, f"{logical} logical px", "no landmark")
            return
        x, y, w, h = box
        row = y + h // 2
        inset = round(6 * self.s)  # inside the card's padding, clear of any text

        def edge(start, step, outside):
            pos = start
            while abs(grey(a, pos, row) - outside) > COLOUR_TOL and abs(pos - start) < 4 * inset:
                pos += step
            return pos - step

        left = edge(x + inset, -1, grey(a, x - 4 * inset, row))
        right = edge(x + w - 1 - inset, 1, grey(a, x + w - 1 + 4 * inset, row))
        drawn = right - left + 1
        self.ok(
            "dialog-width",
            abs(drawn - logical * self.s) <= 1,
            landmark,
            f"{logical} logical px, {logical * self.s:g} px with its border",
            drawn,
        )

    def static_checks(self):
        r = self.record
        for c in r["controls"]:
            missing = sorted(RECORD_FIELDS - set(c))
            if not self.ok(
                "record",
                not missing and c.get("kind") in KINDS,
                name_of(c) if "kind" in c else "control",
                "every field of RECORD.md and a rulebook kind",
                f"missing {missing}, kind {c.get('kind')}",
            ):
                continue
            self.ok(
                "whole-pixels",
                all(abs(v - round(v)) < 0.01 for v in c["box"]),
                name_of(c) + " box",
                "whole device pixels",
                c["box"],
            )
            if c["kind"] not in KINDS:
                self.ok(
                    "height", False, name_of(c), "a kind of the rulebook", c["kind"]
                )
                continue
            want = self.height_of(c)
            if c["kind"] == THEME_CARD:
                self.ok(
                    "card-size",
                    abs(c["box"][2] - THEME_CARD_WIDTH * self.s) <= EDGE_TOL and abs(c["box"][3] - want) <= EDGE_TOL,
                    name_of(c),
                    f"{THEME_CARD_WIDTH * self.s:g} wide, {' or '.join(f'{h * self.s:g}' for h in THEME_CARD_HEIGHTS)}"
                    " high",
                    f"{c['box'][2]:g} x {c['box'][3]:g}",
                )
            self.ok(
                "height",
                abs(c["box"][3] - want) <= EDGE_TOL,
                name_of(c) + " recorded height",
                f"{want:g}",
                f"{c['box'][3]:g}",
            )
            same = all(abs(a - b) < 0.01 for a, b in zip(c["box"], c["hit"]))
            self.ok(
                "hit-box",
                same,
                name_of(c) + " recorded hit box",
                f"the drawn box {c['box']}",
                c["hit"],
            )
            small = min(c["hit"][2], c["hit"][3])
            self.ok(
                "hit-box",
                small >= MIN_HIT * self.s - 0.01,
                name_of(c) + " hit box size",
                f"at least {MIN_HIT * self.s:g} px each way",
                f"{c['hit'][2]:g} x {c['hit'][3]:g}",
            )
        pop = r.get("popover")
        if pop:
            b = pop["box"]
            on = (
                b[0] >= 0
                and b[1] >= 0
                and b[0] + b[2] <= self.win.pw
                and b[1] + b[3] <= self.win.ph
            )
            self.ok(
                "popover",
                on,
                "popover",
                f"inside the window 0,0 {self.win.pw}x{self.win.ph}",
                b,
            )
            self.ok(
                "popover",
                not covers(b, pop["opener"]),
                "popover",
                f"clear of its opener {pop['opener']}",
                b,
            )
            if self.spec.get("adjacent", True):
                gap = rect_distance(b, pop["opener"])
                limit = POPOVER_MAX_GAP_LOGICAL_PX * self.s
                self.ok(
                    "popover",
                    gap <= limit,
                    "popover",
                    f"next to its opener, at most {limit:g} px away",
                    f"{gap:.1f} px",
                )

    def rest_checks(self):
        self.win.away(self.rest_point())
        time.sleep(0.3)
        a = self.win.shot(f"{self.name}-rest")
        self.dialog_width(a)
        for c in self.controls():
            if c["kind"] not in KINDS:
                continue
            bg = self.container(a, c)
            want = expected_fill(c, "rest", bg)
            if want is not None:
                got = fill_sample(a, c, hair(self.s) + 1)
                self.ok(
                    "rest-colour",
                    got is not None and near(got, want),
                    name_of(c),
                    want,
                    got,
                )
            if c["kind"] == "segment" and c.get("checked") and c["state"] != "focus":
                self.chosen_edge(a, c, bg)
            fill = want if want is not None else bg
            if c.get("label_box") and c["label"] and KINDS[c["kind"]][2]:
                off = baseline_offset(a, c, self.s, fill)
                self.ok(
                    "text-centring",
                    off is not None and abs(off) <= CENTRE_TOL,
                    name_of(c),
                    f"baseline within {CENTRE_TOL} px of the row the centred one snaps to",
                    "no ink" if off is None else f"{off:+.2f} px",
                )
            if c.get("icon"):
                size = KINDS[c["kind"]][4] * self.s
                self.ok(
                    "icon-centring",
                    abs(c["icon"][2] - size) <= 0.5 and abs(c["icon"][3] - size) <= 0.5,
                    name_of(c) + " icon box",
                    f"{size:g} px square",
                    c["icon"][2:],
                )
                off = icon_centre_offset(a, c, fill)
                across = c["kind"] in ("icon-button", "card-button")
                # The rulebook's +-0.5 px, in logical px as every size it gives: a 14 px icon in a 28 px button is
                # 21 device px in 42 at 1.5, whose edges on whole pixels leave it exactly half a device pixel off
                # centre, so a device-pixel tolerance of 0.5 left no room for the ink's antialiased edges.
                tol = CENTRE_TOL * self.s
                good = (
                    off is not None
                    and abs(off[1]) <= tol
                    and (not across or abs(off[0]) <= tol)
                )
                self.ok(
                    "icon-centring",
                    good,
                    name_of(c),
                    f"within {tol:g} px of the middle",
                    "no ink" if off is None else f"{off[0]:+.2f}, {off[1]:+.2f} px",
                )
            if not c["enabled"] and c.get("label_box"):
                x, y, w, h = c["box"]
                lx, _, lw, _ = c["label_box"]
                region = a[int(y) : int(y + h), int(lx) : int(lx + lw)].mean(axis=2)
                limit = round(blend(bg, FOREGROUND, DISABLED_ALPHA))
                # The ink's strongest pixel is the one farthest from the ground toward the foreground: the brightest
                # in a dark theme, the darkest in a light one. It reaches at most the disabled blend, and is drawn.
                if FOREGROUND >= bg:
                    peak = int(region.max()) if region.size else 0
                    good = peak <= limit + COLOUR_TOL and peak >= bg + 20
                    want = f"brightest at most {limit} (+{COLOUR_TOL}) and drawn"
                else:
                    peak = int(region.min()) if region.size else 255
                    good = peak >= limit - COLOUR_TOL and peak <= bg - 20
                    want = f"darkest at least {limit} (-{COLOUR_TOL}) and drawn"
                self.ok("disabled", good, name_of(c) + " label ink", want, peak)

    def chosen_edge(self, a, c, bg):
        """The chosen segment at rest, read inward from the middle of its left edge and of its top edge: hair(scale)
        pixels of its edge (none in a dark theme), then its fill; a disabled one is faded whole over the tray."""
        edge = border_blend(c, SELECTED_SEGMENT)
        want = [edge] * hair(self.s) + [SELECTED_SEGMENT]
        if not c["enabled"]:
            want = [blend(bg, v, DISABLED_ALPHA) for v in want]
        x, y, w, h = (int(round(v)) for v in c["box"])
        for side, got in (
            ("left", [grey(a, x + i, y + h // 2) for i in range(len(want))]),
            ("top", [grey(a, x + w // 2, y + i) for i in range(len(want))]),
        ):
            self.ok(
                "border-width",
                all(near(g, v) for g, v in zip(got, want)),
                f"{name_of(c)} at rest, {side} edge inward",
                [round(v) for v in want],
                got,
            )

    def hover_checks(self):
        for c in self.record["controls"]:
            if c["kind"] not in KINDS or not self.is_open():
                self.open()
            cid = c["id"]
            cx, cy = centre(c["box"])
            self.win.move(cx, cy)
            if c["enabled"]:
                if not self.ok(
                    "hit-box",
                    self.wait_state(cid, "hover"),
                    name_of(c) + " under the pointer",
                    "hover",
                    (self.control(cid) or {}).get("state"),
                ):
                    continue
            else:
                time.sleep(0.3)
                hovered = [d["label"] for d in self.controls() if d["state"] == "hover"]
                self.ok(
                    "disabled",
                    not hovered
                    and (self.control(cid) or {}).get("state") == "disabled",
                    name_of(c) + " under the pointer",
                    "stays disabled, nothing hovered",
                    f"{(self.control(cid) or {}).get('state')}, hovered {hovered}",
                )
            pointer = getattr(self.win, "cursor_reader", None)
            if pointer is not None:
                want = cursor_shape.control_shape(c)
                self.ok(
                    "cursor",
                    (got := pointer.wait(want)) == want,
                    name_of(c) + " under the pointer",
                    want,
                    got,
                )
            time.sleep(0.15)
            a = self.win.shot(f"{self.name}-hover-{cid}")
            bg = self.container(a, c)
            want = expected_fill(c, "hover", bg)
            if want is not None:
                got = fill_sample(a, c, hair(self.s) + 1)
                self.ok(
                    "hover-colour" if c["enabled"] else "disabled",
                    got is not None and near(got, want),
                    name_of(c),
                    want,
                    got,
                )
            if not c["enabled"]:
                continue
            if want is not None and want != bg:
                x, y, w, h = (int(round(v)) for v in c["box"])
                rad = int(math.ceil(radius_px(c["kind"], c["box"], self.s)))
                ex = x + rad + 1
                pairs = (
                    ((x, cy), (x - 1, cy), "left"),
                    ((x + w - 1, cy), (x + w, cy), "right"),
                    ((ex, y), (ex, y - 1), "top"),
                    ((ex, y + h - 1), (ex, y + h), "bottom"),
                )
                exact = radius_px(c["kind"], c["box"], self.s)
                for (ix, iy), (ox, oy), side in pairs:
                    gi, go = grey(a, ix, iy), grey(a, ox, oy)
                    edge = border_blend(c, want)
                    if side in ("left", "right"):
                        edge = bg + side_coverage((x, y, w, h), exact, ix, iy) * (
                            edge - bg
                        )
                    outside = self.outside_fill(c, ox, oy, bg)
                    self.ok(
                        "whole-pixels",
                        near(gi, edge) and near(go, outside),
                        f"{name_of(c)} {side} edge",
                        f"{edge:.0f} then {outside}",
                        f"{gi} then {go}",
                    )
            # The pointer 1 px inside each edge hovers the control; 1 px outside does not.
            x, y, w, h = c["box"]
            ex = int(x + radius_px(c["kind"], c["box"], self.s) + 1)
            probes = (
                ((x, cy), (x - 1, cy)),
                ((x + w - 1, cy), (x + w, cy)),
                ((ex, y), (ex, y - 1)),
                ((ex, y + h - 1), (ex, y + h)),
            )
            for (ix, iy), (ox, oy) in probes:
                self.win.move(ix, iy)
                st = self.wait_state(cid, "hover", 1.5)
                self.ok(
                    "hit-box",
                    bool(st),
                    f"{name_of(c)} pointer at {ix},{iy}, 1 px inside",
                    "hover",
                    (self.control(cid) or {}).get("state"),
                )
                if not any(
                    d["id"] != cid and inside(d["box"], ox, oy) for d in self.controls()
                ):
                    # From inside, hovered, to 1 px outside: the record follows the pointer a frame later, a busy
                    # machine much later, so the hover is given as long to go as it was given to come. A hit box that
                    # reaches the outside point keeps it.
                    self.win.move(ox, oy)
                    self.wait_leave(cid, 1.5)
                    st = (self.control(cid) or {}).get("state")
                    self.ok(
                        "hit-box",
                        st != "hover",
                        f"{name_of(c)} pointer at {ox},{oy}, 1 px outside",
                        "not hovered",
                        st,
                    )

    def outside_fill(self, ctl, x, y, bg):
        """What lies just outside a control's edge: its container, or the rest fill of a neighbouring row drawn in
        `accent` because it is the list's selected row (a list's rows touch, 28 px apart). A control holding this one
        (the active tab around its close button) is its container, not a neighbour: `container` already sampled it."""
        for d in self.controls():
            if (
                d["id"] != ctl["id"]
                and d.get("checked")
                and inside(d["box"], x, y)
                and not contains(d["box"], ctl["box"])
            ):
                want = expected_fill(d, "rest", bg)
                return bg if want is None else want
        return bg

    def layout(self):
        """The screen's layout as one string: every control's id, box, checked value and label, and the popover."""
        r = self.current() or {}
        return json.dumps(
            [[c["id"], c["box"], c.get("checked"), c.get("label")] for c in r.get("controls", [])]
            + [r.get("popover")]
        )

    def settle_layout(self, quiet=1.2, timeout=10.0):
        """Waits until the screen's layout has stayed the same for `quiet` s (one status tick: the window takes the
        server's workspace changes, such as another tab becoming active, at its 1 s tick); True once it has, False
        when it still changed after `timeout` s."""
        last, since = self.layout(), time.monotonic()
        deadline = since + timeout
        while time.monotonic() < deadline:
            time.sleep(0.1)
            now = self.layout()
            if now != last:
                last, since = now, time.monotonic()
            elif time.monotonic() - since >= quiet:
                return True
        return False

    def press_checks(self):
        """Press each enabled control, the harmless one first: the pressed look and size, nothing fired on press,
        then a move out and a release outside, which fires nothing. The presses start from a settled layout, and a
        release is judged only if the pressed control kept its box from the press to the release: when the layout
        moved meanwhile (a tab growing as it takes the needs-you dot slid one under the release point, 2026-11-26),
        the press is noted with both boxes and tried once more from the settled layout, and a second move fails."""
        enabled = [
            c for c in self.record["controls"] if c["enabled"] and c["kind"] in KINDS
        ]
        enabled.sort(key=lambda c: c["label"] != self.spec["harmless"])
        if not self.settle_layout():
            self.ok(
                "release",
                False,
                "the screen's layout before the presses",
                "unchanged for 1.2 s",
                "still changing after 10 s",
            )
            return
        for c in enabled:
            for attempt in (1, 2):
                if not self.is_open():
                    self.open()
                    self.settle_layout()
                c = self.control(c["id"]) or c
                ok, after, moved = self.press_once(c, judge_last=attempt == 2)
                if moved is None or attempt == 2:
                    break
                print(
                    f"note: {name_of(c)}: layout moved during the press ({moved[0]} then {moved[1]}); "
                    "pressed again from the settled layout",
                    flush=True,
                )
                self.settle_layout()
            if not ok or after:
                break  # a control that fires on its own would run every action of the screen

    def tab_order(self):
        """The session's tabs in order and the active one (the owner API's workspace), or None without an owner API
        (the simulated window)."""
        owner = getattr(self.win, "owner", None)
        if owner is None:
            return None
        workspace = owner.call(3, "workspace_get")
        return [g["focus"] for g in workspace["groups"]], workspace["active"]

    def press_once(self, c, judge_last):
        """One press of control `c`, a move out and a release outside. Returns (nothing fired on press, the number
        fired by the release, None or the (press, release) boxes when the control moved in between). A release
        after a move is judged only when `judge_last`, as a failure naming both boxes."""
        cid = c["id"]
        self.win.move(*centre(c["box"]))
        self.wait_state(cid, "hover", 1.5)
        fired = len(self.win.activations(self.record_name))
        order = self.tab_order()
        self.win.x("mousedown", "1")
        pressed = self.wait_state(cid, "pressed", 2)
        self.ok(
            "pressed-colour",
            pressed,
            name_of(c) + " state on press",
            "pressed",
            (self.control(cid) or {}).get("state")
            if self.is_open()
            else "screen closed",
        )
        time.sleep(0.15)
        a = self.win.shot(f"{self.name}-pressed-{cid}")
        on_press = len(self.win.activations(self.record_name)) - fired
        ok = self.ok(
            "release",
            on_press == 0,
            name_of(c) + " on press",
            "fires nothing",
            f"fired {on_press}",
        )
        if pressed:
            bg = self.container(a, c)
            want = expected_fill(c, "pressed", bg)
            if want is not None:
                got = fill_sample(a, c, hair(self.s) + 1)
                self.ok(
                    "pressed-colour",
                    got is not None and near(got, want),
                    name_of(c),
                    want,
                    got,
                )
            if want is not None and want != bg:
                rad = radius_px(c["kind"], c["box"], self.s)
                hh = fill_height(a, c["box"], want, rad, border_blend(c, want))
                self.ok(
                    "height",
                    abs(hh - self.height_of(c)) <= EDGE_TOL,
                    name_of(c) + " drawn",
                    f"{self.height_of(c):g} px",
                    f"{hh} px",
                )
                r = corner_radius(a, c["box"], want, bg, rad, border_blend(c, want))
                self.ok(
                    "radius",
                    abs(r - rad) <= EDGE_TOL,
                    name_of(c),
                    f"{rad:g} px",
                    f"{r:.2f} px",
                )
        down_box = c["box"]  # the box as it was when the button went down
        self.win.move(*self.outside_point(c))
        time.sleep(0.2)
        up_box = (self.control(cid) or {}).get("box")
        self.win.x("mouseup", "1")
        time.sleep(0.4)
        after = len(self.win.activations(self.record_name)) - fired
        if down_box != up_box:
            if judge_last:
                self.ok(
                    "release",
                    False,
                    name_of(c) + " released outside",
                    "a layout that stays put from the press to the release",
                    f"layout moved during the press: box {down_box} then {up_box} (fired {after})",
                )
            return ok, 0 if not judge_last else after, (down_box, up_box)
        order_after = self.tab_order()
        self.ok(
            "release",
            after == 0 and self.is_open() and order_after == order,
            name_of(c) + " released outside",
            "fires nothing, screen stays open, the tabs' order and the active tab as before",
            f"fired {after}, open {self.is_open()}, tabs and active {order} then {order_after}",
        )
        return ok, after, None

    def tab_checks(self):
        if not self.reopen():
            return
        opens_on = self.spec.get("opens_on")
        if not opens_on:  # a pointer move would hide the ring of the control the screen opened on
            self.win.away(self.rest_point())
        expected = reading_order(tab_stops(self.all_at_open))
        start = None
        if opens_on:
            names = {c["id"]: c["label"] for c in self.all_at_open}
            start = (self.current() or {}).get("focus")
            self.ok("tab-order", names.get(start) == opens_on, "focus on open", opens_on, names.get(start))
            if start in expected:
                place = expected.index(start)
                expected = expected[place:] + expected[:place]
        visited, last = [], None
        for i in range(len(expected)):
            # The pane has the keyboard: Ctrl+F6 enters the controls at the first, then Tab walks them. A screen that
            # opens with the keyboard on a control starts there.
            if i or start is None:
                self.win.key("ctrl+F6" if i == 0 and not opens_on else "Tab")
            try:
                until(
                    lambda: (self.current() or {}).get("focus") not in (None, last),
                    "",
                    2,
                )
            except Fail:
                pass
            r = self.current() or {}
            last = r.get("focus")
            visited.append(last)
            c = self.control(last)
            if c is None:
                continue
            self.ok(
                "focus-colour",
                r.get("keyboard") is True and c["state"] == "focus",
                name_of(c) + " after Tab",
                "state focus, from the keyboard",
                f"{c['state']}, keyboard {r.get('keyboard')}",
            )
            if c["kind"] not in KINDS:
                continue
            time.sleep(0.15)
            a = self.win.shot(f"{self.name}-focus-{last}")
            hidden = self.out_of_view(a, c)
            if hidden:
                # Focus that leaves its control out of view is a failure of its own; its pixels are not there to read.
                self.ok(
                    "focus-colour",
                    False,
                    name_of(c) + " after Tab",
                    "its box inside the window and its scroll body",
                    hidden,
                )
                continue
            self.focus_look(a, c)
        names = {c["id"]: c["label"] for c in self.all_at_open}
        self.ok(
            "tab-order",
            visited == expected,
            "Ctrl+F6 from the pane, then Tab",
            [names.get(i) for i in expected],
            [names.get(i) for i in visited],
        )
        back = []
        for i in range(len(expected) - 1):
            self.win.key("shift+Tab")
            prev = back[-1] if back else last
            try:
                until(lambda: (self.current() or {}).get("focus") != prev, "", 2)
            except Fail:
                pass
            back.append((self.current() or {}).get("focus"))
        want_back = list(reversed(expected))[1:]
        self.ok(
            "tab-order",
            back == want_back,
            "Shift+Tab back",
            [names.get(i) for i in want_back],
            [names.get(i) for i in back],
        )

    def out_of_view(self, a, c):
        """Why control `c` cannot be seen in screenshot `a`, or None when it can: its box reaches outside the window,
        or the record marks it scrolled out of its body (`visible` false), or it straddles the Settings body's edge
        under the title bar or the footer."""
        x, y, w, h = c["box"]
        top, bottom = self.body_edges()
        straddles = top is not None and (y < top < y + h or y < bottom < y + h)
        if not c.get("visible", True) or straddles:
            return f"box outside the visible body (y={y})"
        height, width = a.shape[:2]
        if x < 0 or y < 0 or x + w > width or y + h > height:
            return f"box outside the window ({width}x{height} px): box {c['box']}"
        return None

    def focus_look(self, a, c):
        bg = self.container(a, c)
        want = expected_fill(c, "focus", bg)
        if want is not None:
            got = fill_sample(a, c, hair(self.s) + 2)
            self.ok(
                "focus-colour",
                got is not None and near(got, want),
                name_of(c),
                want,
                got,
            )
        x, y, w, h = c["box"]
        if c["kind"] == THEME_CARD:
            # A plate, not a ring: the two px between the card and its neighbour keep the ground.
            row = y + h - round(10 * self.s)
            outside = [grey(a, x - i, row) for i in (1, 2)]
            self.ok(
                "border-width",
                all(near(v, bg) for v in outside),
                name_of(c) + f" left of the plate, row {row}",
                f"the ground {bg} (no ring round the card)",
                outside,
            )
            return
        cy = int(y + h / 2)
        line = [
            grey(a, x + i, cy) for i in range(-ring_width(self.s) - 1, hair(self.s) + 1)
        ]
        ring_px = line[1 : 1 + ring_width(self.s)]
        border_px = line[1 + ring_width(self.s) : 1 + ring_width(self.s) + hair(self.s)]
        inner = line[-1]
        ring_want = blend(bg, RING, RING_ALPHA)
        inner_want = want if want is not None else bg
        if c["kind"] == "segment" and c.get("checked"):
            # A selected segment keeps its own raised fill in every state (rulebook amendment of 2026-11-17: hover's
            # accent is for unselected segments only; the raised look is the maintainer's decision of 2026-11-26).
            inner_want = SELECTED_SEGMENT
        good = (
            all(near(v, ring_want) for v in ring_px)
            and all(near(v, RING) for v in border_px)
            and near(inner, inner_want)
        )
        self.ok(
            "border-width",
            good,
            name_of(c) + f" left edge, row {cy}",
            f"ring {ring_want:.1f} x {ring_width(self.s)}, border {RING} x {hair(self.s)}, then {inner_want}",
            f"{ring_px} {border_px} {inner}",
        )

    def arrow_checks(self):
        groups = {}
        for c in self.record["controls"]:
            # A set of theme cards is a grid whose arrows preview themes: gate_themes.py walks it.
            if c.get("group") and c["enabled"] and c["kind"] != THEME_CARD:
                groups.setdefault((c["group"], c.get("axis")), []).append(c)
        for (group, axis), members in groups.items():
            if len(members) < 2 or not self.reopen():
                continue
            self.win.away(self.rest_point())
            order = reading_order(members)
            names = {c["id"]: c["label"] for c in members}
            if not self.focus_on(order[0]):
                self.ok(
                    "arrows",
                    False,
                    f"group {group}",
                    "its first member reached by Tab",
                    "never focused",
                )
                continue
            fwd, back = ("Down", "Up") if axis != "horizontal" else ("Right", "Left")
            seen = []
            for k in (fwd, back):
                before = (self.current() or {}).get("focus")
                self.win.key(k)
                try:
                    until(lambda: (self.current() or {}).get("focus") != before, "", 2)
                except Fail:
                    pass
                seen.append((self.current() or {}).get("focus"))
            want = [order[1], order[0]]
            self.ok(
                "arrows",
                seen == want,
                f"group {group}: {fwd}, {back} from its first member",
                [names.get(i) for i in want],
                [names.get(i) for i in seen],
            )

    def harmless(self):
        return next(
            (
                c
                for c in self.record["controls"]
                if c["label"] == self.spec["harmless"] and c["enabled"]
            ),
            None,
        )

    def focus_on(self, cid):
        for _ in range(len(self.controls()) + 1):
            if (self.current() or {}).get("focus") == cid:
                return True
            before = (self.current() or {}).get("focus")
            self.win.key("Tab" if before is not None else "ctrl+F6")
            try:
                until(lambda: (self.current() or {}).get("focus") != before, "", 2)
            except Fail:
                pass
        return (self.current() or {}).get("focus") == cid

    def fire_checks(self):
        if self.spec["harmless"] is None:
            return
        h = self.harmless()
        if h is None:
            self.ok(
                "activate-keys",
                False,
                "harmless control",
                "one named for this screen and enabled",
                self.spec["harmless"],
            )
            self.ok(
                "release",
                False,
                "harmless control",
                "one named for this screen and enabled",
                self.spec["harmless"],
            )
            return
        pop = bool(self.record.get("popover"))
        for key in ("Return", "space"):
            if not self.reopen():
                return
            self.win.away(self.rest_point())
            if not self.focus_on(h["id"]):
                self.ok(
                    "activate-keys",
                    False,
                    f"{name_of(h)} {key}",
                    "reached by Tab",
                    "never focused",
                )
                continue
            fired = len(self.win.activations(self.record_name))
            terminals = tab_ids(self.win)
            self.win.key(key)
            time.sleep(0.6)
            new = self.win.activations(self.record_name)[fired:]
            self.settle(terminals)
            good = (
                len(new) == 1
                and new[0]["id"] == h["id"]
                and new[0]["via"] == "key"
                and (not pop or self.spec.get("stays_open") or not self.is_open())
            )
            self.ok(
                "activate-keys",
                good,
                f"{name_of(h)} {key}",
                "fires once by key"
                + (", closes" if pop and not self.spec.get("stays_open") else ""),
                f"{[(n['label'], n['via']) for n in new]}, open {self.is_open()}",
            )
        if not self.reopen():
            return
        cx, cy = centre(h["box"])
        self.win.move(cx, cy)
        self.wait_state(h["id"], "hover", 1.5)
        fired = len(self.win.activations(self.record_name))
        terminals = tab_ids(self.win)
        self.win.x("mousedown", "1")
        time.sleep(0.4)
        on_press = len(self.win.activations(self.record_name)) - fired
        self.win.x("mouseup", "1")
        time.sleep(0.6)
        new = self.win.activations(self.record_name)[fired:]
        self.settle(terminals)
        good = (
            on_press == 0
            and len(new) == 1
            and new[0]["id"] == h["id"]
            and new[0]["via"] == "release"
        )
        self.ok(
            "release",
            good,
            f"{name_of(h)} pressed and released inside",
            "nothing on press, once on release",
            f"{on_press} on press, then {[(n['label'], n['via']) for n in new]}",
        )

    def switch_checks(self):
        for c in [
            c for c in self.record["controls"] if c["kind"] == "switch" and c["enabled"]
        ]:
            if not self.reopen():
                return
            self.win.away(self.rest_point())
            if not self.focus_on(c["id"]):
                self.ok(
                    "switch-space", False, name_of(c), "reached by Tab", "never focused"
                )
                continue
            before = (self.control(c["id"]) or {}).get("checked")
            self.win.key("space")
            time.sleep(0.5)
            after = (self.control(c["id"]) or {}).get("checked")
            self.ok(
                "switch-space",
                before is not None and after == (not before),
                name_of(c),
                f"{before} flipped",
                after,
            )

    def escape_checks(self):
        if not self.record.get("popover") or not self.reopen():
            return
        pop = self.current()["popover"]
        self.win.key("Escape")
        try:
            until(lambda: not self.is_open(), "", 2)
        except Fail:
            pass
        self.ok(
            "escape",
            not self.is_open(),
            "Esc",
            "closes the popover",
            f"open {self.is_open()}",
        )
        if pop.get("opener_id") is not None:
            owners = [
                r
                for r in (self.win.screen(s) for s in SCREENS)
                if r and r.get("focus") == pop["opener_id"]
            ]
            self.ok(
                "escape",
                bool(owners) and owners[0].get("keyboard"),
                "focus after Esc",
                f"the opener {pop['opener_id']}",
                [(r["screen"], r.get("focus")) for r in owners],
            )
        elif pop.get("opener_pane"):
            mark = f"zq-focus-{self.s:g}".replace(".", "-")
            self.win.type(f"echo {mark}")
            self.win.key("Return")
            try:
                until(
                    lambda: self.win.pane_text(pop["opener_pane"]).count(mark) >= 2,
                    "",
                    4,
                )
                got = True
            except Fail:
                got = False
            self.ok(
                "escape",
                got,
                "typing after Esc",
                f"reaches pane {pop['opener_pane']}",
                got,
            )

    def click_focus_checks(self):
        """A pointer click on a bar control leaves the focus with the pane: typing afterwards reaches the pane."""
        if not self.spec.get("click_focus") or not self.reopen():
            return
        target = next(
            (
                c
                for c in self.controls()
                if c["enabled"]
                and c["kind"] not in ("field", "text-area", "menu-item")
                and c["label"] == self.spec["harmless"]
            ),
            None,
        )
        if target is None:
            self.ok(
                "click-focus",
                False,
                "a bar control to click",
                self.spec["harmless"],
                "none",
            )
            return
        self.win.move(*centre(target["box"]))
        self.win.x("mousedown", "1")
        self.win.x("mouseup", "1")
        time.sleep(0.4)
        focus = (self.current() or {}).get("focus")
        self.ok(
            "click-focus",
            focus is None,
            f"a click on {name_of(target)}",
            "no control has the focus",
            focus,
        )
        mark = f"zq-click-{self.s:g}".replace(".", "-")
        self.win.type(f"echo {mark}")
        self.win.key("Return")
        # The pane the window shows: the active tab's focused pane (main-window opens on the last tab). The simulated
        # window has no owner API and one pane.
        if hasattr(self.win, "owner"):
            workspace = self.win.owner.call(3, "workspace_get")
            pane = workspace["groups"][workspace["active"]]["focus"]
        else:
            pane = self.win.first_pane()
        try:
            until(lambda: self.win.pane_text(pane).count(mark) >= 2, "", 4)
            got = True
        except Fail:
            got = False
        self.ok(
            "click-focus", got, "typing after the click", f"reaches pane {pane}", got
        )

    def tab_stable_checks(self):
        """Switching tabs moves only `checked`: every tab keeps the box it had."""
        if not self.spec.get("click_focus") or not self.reopen():
            return

        def tab_boxes():
            tabs = [c for c in self.controls() if c["kind"] == "tab"]
            return {c["id"]: c["box"] for c in tabs}, {
                c["id"]: c["checked"] for c in tabs
            }

        before, active_before = tab_boxes()
        other = next(
            (c for c in self.controls() if c["kind"] == "tab" and not c["checked"]),
            None,
        )
        if other is None:
            self.ok("tab-stable", False, "an inactive tab to switch to", "one", "none")
            return
        self.win.move(*centre(other["box"]))
        self.win.x("mousedown", "1")
        self.win.x("mouseup", "1")
        time.sleep(0.5)
        self.win.away(self.rest_point())
        time.sleep(0.3)
        after, active_after = tab_boxes()
        self.ok(
            "tab-stable",
            active_after != active_before,
            "a click on another tab",
            "the active tab changes",
            active_after,
        )
        changed = {
            i: (before[i], after.get(i)) for i in before if after.get(i) != before[i]
        }
        self.ok(
            "tab-stable",
            not changed,
            "switching tabs",
            "every tab keeps its box",
            changed,
        )

    def main_focus(self):
        return (self.win.screen("main-window") or {}).get("focus")

    def focus_return_checks(self):
        """Esc closes the popover and the focus is back on the control that had it when the popover opened."""
        pop = self.record.get("popover")
        if not pop:
            return
        if pop.get("opener_id") is None and pop.get("opener_pane"):
            self.pane_focus_return()
            return
        self.close()
        self.win.key("ctrl+u")  # clears any line typed to open the popover
        self.win.away(self.rest_point())
        # The pane has the keyboard: Ctrl+F6 gives it to the first control.
        self.win.key("ctrl+F6")
        before = self.main_focus()
        if before is None:
            self.ok(
                "focus-return",
                False,
                "Esc",
                "a main-window control focused before opening",
                "none",
            )
            return
        if not self.open():
            return
        self.win.key("Escape")
        try:
            until(lambda: not self.is_open(), "", 2)
        except Fail:
            pass
        after = self.main_focus()
        self.ok(
            "focus-return",
            after == before,
            "Esc",
            f"the focus back on control {before}",
            f"control {after}",
        )

    def pane_focus_return(self):
        """A popover opened by a press in a pane, which takes the keyboard before the popover opens: Esc gives the
        keyboard back to that pane, so a command typed after it runs there (its line and its output both show). A
        popover that cannot be opened for the check fails it: a window that lost the keyboard on an earlier Esc no
        longer opens its popovers from a key."""
        if not self.is_open() and not self.reopen():
            self.ok(
                "focus-return",
                False,
                "Esc",
                "the popover opens again for the check",
                "it did not open",
            )
            return
        pane = self.current()["popover"]["opener_pane"]
        self.win.key("Escape")
        try:
            until(lambda: not self.is_open(), "", 2)
        except Fail:
            pass
        mark = f"zq-back-{self.s:g}".replace(".", "-")
        self.win.type(f"echo {mark}")
        self.win.key("Return")
        try:
            until(lambda: self.win.pane_text(pane).count(mark) >= 2, "", 4)
            got = True
        except Fail:
            got = False
        self.ok(
            "focus-return",
            got,
            "Esc",
            f"typing reaches the opener pane {pane}",
            got,
        )

    def tab_inside_checks(self):
        """While a popover is open Tab moves among its own controls and never to the window behind."""
        if (
            not self.record.get("popover")
            or self.spec.get("tab_completes")
            or not self.reopen()
        ):
            return
        ids = {c["id"] for c in self.controls() if c["enabled"]}
        behind = self.main_focus()
        for _ in range(len(ids) + 2):
            self.win.key("Tab")
            time.sleep(0.15)
            focus = (self.current() or {}).get("focus")
            self.ok(
                "tab-inside",
                focus in ids and self.main_focus() == behind,
                "Tab while open",
                f"focus on one of the popover's controls {sorted(ids)}, the window behind unchanged",
                f"popover focus {focus}, behind {self.main_focus()}",
            )

    def tab_complete_checks(self):
        """A completion list's Tab, with no row holding the keyboard, puts the highlighted row in and closes the list;
        the window behind keeps its focus, and Enter then runs the completed line in the opener's pane."""
        if not self.spec.get("tab_completes"):
            return
        self.close()
        self.win.key("ctrl+u")
        self.clear_focus()
        if not self.open():
            return
        pop = self.current()["popover"]
        first = next((c for c in self.controls() if c.get("checked")), None)
        behind = self.main_focus()
        self.win.key("Tab")
        try:
            until(lambda: not self.is_open(), "", 2)
        except Fail:
            pass
        self.ok(
            "tab-completes",
            not self.is_open() and self.main_focus() == behind,
            "Tab with the list open",
            f"the list closes, the window behind keeps focus {behind}",
            f"open {self.is_open()}, focus {(self.current() or {}).get('focus')}, behind {self.main_focus()}",
        )
        pane = pop.get("opener_pane")
        if pane is None or first is None or self.is_open():
            return
        before = self.win.pane_text(pane).count(first["label"])
        self.win.key("Return")
        try:
            until(
                lambda: self.win.pane_text(pane).count(first["label"]) >= before + 2,
                "",
                4,
            )
            ran = True
        except Fail:
            ran = False
        self.ok(
            "tab-completes",
            ran,
            "Enter after Tab",
            f"runs the line with {first['label']!r} in pane {pane} (the command and its output)",
            ran,
        )

    def filter_checks(self):
        """Typing narrows the list to the rows whose label contains the text, case folded."""
        if not self.spec.get("filter") or not self.reopen():
            return
        labels = [c["label"] for c in self.controls()]
        prefix = self.spec.get("query") or next(
            (
                p
                for p in (label[:2].lower() for label in labels)
                if 0 < sum(p in label.lower() for label in labels) < len(labels)
            ),
            None,
        )
        if prefix is None:
            self.ok(
                "filter",
                False,
                "a prefix some rows share and others do not",
                "one",
                labels,
            )
            return
        self.win.type(prefix)
        keeps = self.spec.get("filter_keeps", ())
        want = [label for label in labels if prefix in label.lower() or label in keeps]
        if self.spec.get("filter") == "ranked":
            # The palette shows only its first rows, so the expected list comes from its whole command list (its
            # source's order, expected_floating.py) for the harness's window: two tabs named after the HIH folder, the
            # first active, top tabs, Post-AI off.
            master = expected_floating.palette_commands(other_tabs=("HIH",))
            want = ranked_matches(master, prefix)
        try:
            until(lambda: [c["label"] for c in self.controls()] == want, "", 3)
        except Fail:
            pass
        got = [c["label"] for c in self.controls()]
        if self.spec.get("run_row"):
            # The last row offers to run what was typed in the pane: "Run “ne” in this pane".
            want = want + [f"Run \u201c{prefix}\u201d in …"]
            if got and got[-1].startswith(f"Run \u201c{prefix}\u201d in "):
                got = got[:-1] + [want[-1]]
        if self.spec.get("filter") == "ranked" and len(want) > expected_floating.PALETTE_VISIBLE_ROWS:
            # The palette draws its first PALETTE_VISIBLE_ROWS rows. With the run row past them the check could not
            # see it go (planted fault palette-no-run), so a query that no longer fits fails instead of passing.
            self.ok(
                "filter",
                False,
                f"typed {prefix!r}: the matches and the run row fit the visible rows",
                f"at most {expected_floating.PALETTE_VISIBLE_ROWS} rows",
                f"{len(want)} rows: pick another query",
            )
            return
        self.ok("filter", got == want, f"typed {prefix!r}", want, got)

    def idle_checks(self):
        """No frame is drawn while the popover stays open and nothing happens."""
        if not self.spec.get("idle") or not self.reopen():
            return
        time.sleep(1.0)
        first = self.win.frame_count()
        time.sleep(2.5)
        drawn = self.win.frame_count() - first
        self.ok(
            "idle-frames",
            drawn == 0,
            "popover open, nothing touched for 2.5 s",
            "0 frames",
            f"{drawn} frames",
        )

    def find_checks(self):
        """The find bar: opens, takes the text, marks the current match, Enter goes on to the next, Esc closes."""
        if not self.spec.get("find"):
            return
        self.close()
        # The pane takes the keyboard back from whatever an earlier check left it on, as a click in it does.
        self.win.move(*self.win.menu_point())
        self.win.x("click", "1")
        time.sleep(0.3)
        self.win.type("echo g1 g1 g1")
        self.win.key("Return")
        time.sleep(0.5)
        if not self.open():
            self.ok(
                "find-open",
                False,
                "Ctrl+F",
                "the find bar's controls in the record",
                "no record",
            )
            return
        self.ok(
            "find-open",
            any(c["kind"] == "field" for c in self.controls()),
            "Ctrl+F",
            "a find field",
            "none",
        )
        self.win.type("g1")
        try:
            until(
                lambda: (self.control_by_kind("field") or {}).get("label") == "g1",
                "",
                3,
            )
        except Fail:
            pass
        field = self.control_by_kind("field") or {}
        self.ok(
            "find-type",
            field.get("label") == "g1",
            "typed g1",
            "the field reads g1",
            field.get("label"),
        )
        first = self.match_box()
        panes = self.win.landmarks().get("pane", [])
        self.ok(
            "find-match",
            bool(first) and any(inside(p, first[0], first[1]) for p in panes),
            "a match for g1",
            "a match box inside a pane",
            first,
        )
        total = self.win.text_count("g1")
        self.ok(
            "find-count",
            self.landmark_text("find-count") == count_label("g1", total),
            "g1 typed",
            f"{count_label('g1', total)!r}, the count of g1 in the pane's text from the server",
            repr(self.landmark_text("find-count")),
        )
        if first:
            a = self.win.shot(f"{self.name}-find-match")
            got = grey(a, first[0] + 1, first[1] + 1)
            want = grey_of(EXPECTED, "selection")
            self.ok(
                "find-highlight",
                near(got, want),
                "the current match's top left cell corner",
                f"the selection colour, grey {want}",
                got,
            )
        self.win.key("Return")
        time.sleep(0.4)
        second = self.match_box()
        self.ok(
            "find-next",
            bool(first) and bool(second) and second != first,
            "Enter",
            "the next match, a different box",
            f"{first} then {second}",
        )
        self.win.key("shift+Return")
        time.sleep(0.4)
        back = self.match_box()
        self.ok(
            "find-previous",
            bool(first) and back == first,
            "Shift+Enter after Enter",
            f"the first match again, {first}",
            back,
        )
        self.win.key("Escape")
        try:
            until(lambda: not self.is_open(), "", 2)
        except Fail:
            pass
        self.ok(
            "find-close",
            not self.is_open() and not self.match_box(),
            "Esc",
            "the bar closed and no match marked",
            f"open {self.is_open()}, match {self.match_box()}",
        )

    def landmark_text(self, name):
        """The words of the last line written for a landmark that carries text."""
        lines = [
            r
            for r in self.win.records()
            if r.get("record") == "landmark" and r.get("name") == name
        ]
        return lines[-1].get("text") if lines else None

    def control_by_kind(self, kind):
        return next((c for c in self.controls() if c["kind"] == kind), None)

    def match_box(self):
        found = self.win.landmarks().get("find-match")
        box = found[0] if found else None
        return box if box and box[2] > 0 else None

    def flip_checks(self):
        if not self.spec.get("flip"):
            return
        self.close()
        # In the lower pane's output, above its command bar: the menu has no room right of it or below it.
        at = (self.win.pw - int(30 * self.s), int(0.8 * self.win.ph))
        r = self.open(at=at)
        if not r or not r.get("popover"):
            self.ok(
                "popover", False, f"opened at {at}", "a popover", r and r.get("popover")
            )
            return
        b, opener = r["popover"]["box"], r["popover"]["opener"]
        on = (
            b[0] >= 0
            and b[1] >= 0
            and b[0] + b[2] <= self.win.pw
            and b[1] + b[3] <= self.win.ph
        )
        self.ok(
            "popover",
            on,
            f"opened by the bottom-right corner at {at}",
            f"inside the window 0,0 {self.win.pw}x{self.win.ph}",
            b,
        )
        self.ok(
            "popover",
            not covers(b, opener),
            f"opened by the bottom-right corner at {at}",
            f"clear of its opener {opener}",
            b,
        )
        self.close()

    # -- G4: pages that scroll, and the config file ------------------------------------------------------------

    def wheel(self, notches):
        """Turns the wheel over the Settings body; returns the scroll position it ends at."""
        panel = self.win.landmarks()["settings-panel"][0]
        self.win.move(panel[0] + panel[2] // 2, panel[1] + panel[3] * 3 // 4)
        before = (self.current() or {}).get("scroll", {}).get("top")
        for _ in range(abs(notches)):
            self.win.x("click", "5" if notches > 0 else "4")
        try:
            until(
                lambda: (self.current() or {}).get("scroll", {}).get("top") != before,
                "",
                1.5,
            )
        except Fail:
            pass
        return (self.current() or {}).get("scroll", {}).get("top")

    def scroll_checks(self):
        """A long page: scroll it down notch by notch; what comes into view is checked like the first screenful
        (record, resting colour, hover), and the last control must come into view."""
        if not self.spec.get("scroll") or not self.reopen():
            return
        total = len(self.all_at_open)
        seen = {c["id"] for c in self.controls()}
        for _ in range(40):
            scroll = (self.current() or {}).get("scroll") or {}
            if scroll.get("top", 0) >= scroll.get("max", 0):
                break
            top = self.wheel(2)
            self.ok(
                "scroll",
                top is not None and top > scroll["top"],
                "the wheel over the page body",
                "scrolls it",
                f"{scroll['top']} then {top}",
            )
            fresh = [c for c in self.controls() if c["id"] not in seen]
            if fresh:
                seen |= {c["id"] for c in fresh}
                self.record = self.in_view(self.current())
                for step in (self.static_checks, self.rest_checks, self.hover_checks):
                    step()
        self.ok(
            "scroll",
            len(seen) == total,
            "scrolling to the end of the page",
            f"all {total} controls came into view",
            f"{len(seen)} did",
        )
        self.wheel(-60)

    def bring_into_view(self, label, kind, group=None):
        """The control of a row, scrolled into the body (the page back to its top first). Option labels such as
        "On" repeat from row to row, so a segment is found by its row's group as well."""

        def find():
            r = self.current() or {}
            return next(
                (
                    c
                    for c in r.get("controls", [])
                    if c["label"] == label
                    and c["kind"] == kind
                    and (group is None or c["group"] == group)
                ),
                None,
            )

        self.wheel(-60)
        for _ in range(40):
            control = find()
            if control is None or control.get("visible", True):
                return self.at_rest(find)
            self.wheel(2)
        return self.at_rest(find)

    def at_rest(self, find):
        """What `find` gives once its box has stood still for 0.3 s: the page glides after a turn of the wheel, and a
        click at a box read on the way lands beside the control."""
        control = find()
        still = time.monotonic()
        end = still + 4
        while control is not None and time.monotonic() < end:
            time.sleep(0.05)
            now = find()
            if now is None or now["box"] != control["box"]:
                still = time.monotonic()
            elif time.monotonic() - still >= 0.3:
                return now
            control = now
        return control

    def config_refusal(self):
        """The error the window shows for its config file once it has had 2.5 s to read it, or None."""
        records = getattr(self.win, "records", None)
        if records is None:  # a simulated window reads any file
            return None
        time.sleep(2.5)
        banner = next(
            (r for r in reversed(records()) if r.get("record") == "landmark" and r.get("name") == "error-banner"),
            None,
        )
        return banner.get("text") if banner and banner["box"][2] else None

    def roundtrip_checks(self):
        """Every row of the page: change its control through the record, read the config file, compare with the
        value rows.json expects; then see the window show the stored value, and see an edit of the file reach the
        window. The values come from rows.json (the answers file's key list), never from the program."""
        if not self.spec.get("roundtrip"):
            return
        import config_model

        rows = [r for r in config_model.ROWS if r["page"] == self.spec["roundtrip"]]
        if not rows or not self.reopen():
            return
        path = getattr(self.win, "config_path", None)
        if path is None:
            self.ok(
                "config-roundtrip",
                False,
                "the config file",
                "the window's config path",
                "none",
            )
            return
        # Every setting starts from the value rows.json gives; the window takes the file up (live reload).
        config_model.write_config(path, config_model.initial_config())
        # A file the window refuses leaves the old settings in use, and no row would start from its value.
        refused = self.config_refusal()
        self.ok("config-roundtrip", not refused, "the starting config", "taken by the window", refused or "taken")
        first = next((r for r in rows if r["control"] == "switch"), None)
        if first is not None:
            try:
                until(
                    lambda: (
                        (
                            self.control(
                                (
                                    self.bring_into_view(first["label"], "switch") or {}
                                ).get("id")
                            )
                            or {}
                        ).get("checked")
                        == switch_shows(first, first["initial"])
                        or None
                    ),
                    "",
                    4,
                )
            except Fail:
                pass
        for row in rows:
            self.roundtrip_row(row, path, config_model)
        self.file_edit_reload(rows, path, config_model)

    def roundtrip_row(self, row, path, config_model):
        if row["control"] in ("stepper", "menu"):
            self.roundtrip_button_row(row, path, config_model)
            return
        kind = {
            "switch": "switch",
            "segments": "segment",
            "field": "field",
            "slider": "slider",
        }[row["control"]]
        label = row["set"] if kind == "segment" else row["label"]
        control = self.bring_into_view(
            label, kind, f"row:{row['key']}" if kind == "segment" else None
        )
        if control is None:
            self.ok(
                "config-roundtrip",
                False,
                row["label"],
                f"a {kind} control",
                "not in the record",
            )
            return
        self.win.move(*centre(control["box"]))
        tolerance = 1e-6
        if kind == "field":
            self.win.x("mousedown", "1")
            self.win.x("mouseup", "1")
            self.win.key("ctrl+a")
            self.win.type(str(row["set"]))
            self.win.key("Return")
        elif kind == "slider":
            x, y, w, h = control["box"]
            # A click lands on a whole device pixel, so the value can be off by half a pixel's worth of the range.
            tolerance = (control["max"] - control["min"]) / max(w - 1, 1) / 2 + 1e-6
            share = (row["set"] - control["min"]) / (control["max"] - control["min"])
            self.win.move(x + round(share * (w - 1)), y + h // 2)
            self.win.x("mousedown", "1")
            self.win.x("mouseup", "1")
        else:
            self.win.x("mousedown", "1")
            self.win.x("mouseup", "1")
        got = None
        try:
            until(
                lambda: (
                    values_match(
                        config_model.read_config(path).get(row["key"]),
                        row["expect"],
                        tolerance,
                    )
                    or None
                ),
                "",
                2.5,
            )
        except Fail:
            pass
        got = config_model.read_config(path).get(row["key"], "missing")
        self.ok(
            "config-roundtrip",
            values_match(got, row["expect"], tolerance),
            f"{row['label']} ({row['key']}) set to {row['set']}",
            f"config holds {row['expect']!r}",
            f"{got!r}",
        )
        want = {
            "switch": switch_shows(row, row["expect"]),
            "segment": True,
            "field": str(row["set"]),
            "slider": row["expect"],
        }[kind]

        def shown_now():
            shown = self.control(control["id"]) or {}
            return {
                "switch": shown.get("checked"),
                "segment": shown.get("checked"),
                "field": shown.get("field_text"),
                "slider": shown.get("value"),
            }[kind]

        # The file is written in the click's handler; the record shows the change only once the next frame is
        # drawn, so the window gets the same 2.5 s the file got.
        try:
            until(lambda: values_match(shown_now(), want, tolerance) or None, "", 2.5)
        except Fail:
            pass
        shown_value = shown_now()
        self.ok(
            "config-live",
            values_match(shown_value, want, tolerance),
            f"{row['label']} after the change",
            f"the window shows {want!r}",
            f"{shown_value!r}",
        )

    def roundtrip_button_row(self, row, path, config_model):
        """A row whose control is buttons in the row's group (RECORD.md, Y26): the Font size stepper, whose "−" and
        "+" step the value and carry the value shown between them as `value`; the Terminal font menu, a button
        labelled with the family in use that opens the popover screen font-menu, whose menu-item is picked."""
        group = f"row:{row['key']}"

        def stored():
            return config_model.read_config(path).get(row["key"], "missing")

        def wait_stored(test):
            try:
                until(lambda: test(stored()) or None, "", 2.5)
            except Fail:
                pass

        def in_group(label=None):
            r = self.current() or {}
            return next(
                (
                    c
                    for c in r.get("controls", [])
                    if c["kind"] == "button"
                    and c["group"] == group
                    and (label is None or c["label"] == label)
                ),
                None,
            )

        def press(control):
            self.win.move(*centre(control["box"]))
            self.win.x("mousedown", "1")
            self.win.x("mouseup", "1")

        if row["control"] == "stepper":
            for label in row["set"]:
                control = self.bring_into_view(label, "button", group)
                if control is None:
                    self.ok(
                        "config-roundtrip",
                        False,
                        row["label"],
                        f"a button {label!r} in group {group}",
                        "not in the record",
                    )
                    return
                before = stored()
                press(control)
                wait_stored(lambda got, b=before: got != b)
        else:
            opener = in_group()
            opener = opener and self.bring_into_view(opener["label"], "button", group)
            if opener is None:
                self.ok(
                    "config-roundtrip",
                    False,
                    row["label"],
                    f"a button in group {group}",
                    "not in the record",
                )
                return
            press(opener)

            def menu_items():
                line = self.win.screen("font-menu") or {}
                return [c for c in line.get("controls", []) if c["kind"] == "menu-item"]

            try:
                until(lambda: menu_items() or None, "", 2.5)
            except Fail:
                pass
            item = next((c for c in menu_items() if c["label"] == row["set"]), None)
            if item is None:
                self.ok(
                    "config-roundtrip",
                    False,
                    row["label"],
                    f"a menu-item {row['set']!r} in the font-menu screen",
                    [c["label"] for c in menu_items()],
                )
                self.win.key("Escape")
                return
            if item.get("visible", True):
                press(item)
            else:
                # A long menu shows part of its families: walk to the item with Down and pick it with Enter.
                for _ in range(len(menu_items()) + 1):
                    if (self.win.screen("font-menu") or {}).get("focus") == item["id"]:
                        break
                    self.win.key("Down")
                self.win.key("Return")
        wait_stored(lambda got: values_match(got, row["expect"], 1e-6))
        got = stored()
        self.ok(
            "config-roundtrip",
            values_match(got, row["expect"], 1e-6),
            f"{row['label']} ({row['key']}) set to {row['set']}",
            f"config holds {row['expect']!r}",
            f"{got!r}",
        )

        def shown_now():
            if row["control"] == "stepper":
                r = self.current() or {}
                return [
                    c.get("value")
                    for c in r.get("controls", [])
                    if c["kind"] == "button" and c["group"] == group
                ]
            return (in_group() or {}).get("label")

        want = [row["expect"]] * 2 if row["control"] == "stepper" else row["expect"]

        def shows():
            got = shown_now()
            if row["control"] == "stepper":
                return len(got) == 2 and all(
                    values_match(v, row["expect"], 1e-6) for v in got
                )
            return got == want

        # As for the other rows, the record shows the change once the next frame is drawn.
        try:
            until(lambda: shows() or None, "", 2.5)
        except Fail:
            pass
        self.ok(
            "config-live",
            shows(),
            f"{row['label']} after the change",
            f"the window shows {want!r}",
            f"{shown_now()!r}",
        )

    def file_edit_reload(self, rows, path, config_model):
        """A change to the config file made from outside is seen in the window within a few seconds."""
        row = next((r for r in rows if r["control"] == "switch"), None)
        if row is None:
            return
        values = config_model.read_config(path)
        values[row["key"]] = not values[row["key"]]
        config_model.write_config(path, values)
        control = (
            self.control(self.bring_into_view(row["label"], "switch")["id"])
            if self.bring_into_view(row["label"], "switch")
            else None
        )
        try:
            until(
                lambda: (
                    (self.control(control["id"]) or {}).get("checked")
                    == switch_shows(row, values[row["key"]])
                    or None
                ),
                "",
                4,
            )
        except (Fail, TypeError):
            pass
        shown = (self.control(control["id"]) or {}).get("checked") if control else None
        self.ok(
            "config-live",
            shown == switch_shows(row, values[row["key"]]),
            f"{row['label']} after the file was edited",
            f"the window shows {switch_shows(row, values[row['key']])!r}",
            f"{shown!r}",
        )

    def run(self):
        if not self.open():
            self.ok(
                "recorded",
                False,
                "controls",
                "drawn by the control set and in its record",
                "no record",
            )
            return
        steps = [
            self.static_checks,
            self.rest_checks,
            self.hover_checks,
            self.press_checks,
            self.tab_checks,
            self.arrow_checks,
            self.switch_checks,
            self.fire_checks,
            self.escape_checks,
            self.flip_checks,
            self.focus_return_checks,
            self.tab_inside_checks,
            self.tab_complete_checks,
            self.filter_checks,
            self.idle_checks,
            self.find_checks,
            self.click_focus_checks,
            self.tab_stable_checks,
            self.scroll_checks,
            self.roundtrip_checks,
        ]
        if FAULT:  # a planted fault needs only the check aimed at it, and its neighbours for the screen's state
            steps = {
                "border-2px": [self.tab_checks],
                "hit-larger": [self.static_checks, self.hover_checks],
                "press-fires": [self.press_checks, self.fire_checks],
                "tab-skip": [self.tab_checks],
                "popover-over-opener": [self.static_checks],
                "esc-loses-focus": [self.focus_return_checks],
                "idle-draw": [self.idle_checks],
                "find-count-off": [self.find_checks],
                "find-mark-accent": [self.find_checks],
                "shift-enter-next": [self.find_checks],
                "icon-off": [self.rest_checks],
                "tab-traps-completion": [self.tab_complete_checks],
                "click-takes-focus": [self.click_focus_checks],
                "active-tab-grows": [self.tab_stable_checks],
                "selected-segment-hover": [self.hover_checks],
                "palette-no-run": [self.filter_checks],
                "setting-not-written": [self.roundtrip_checks],
                "switch-hit-larger": [self.static_checks, self.hover_checks],
                "page-control-out-of-tab-order": [self.tab_checks],
                "tab-slot-own-middle": [self.press_checks, self.tab_stable_checks],
                # The pointer's shape is read in the hover pass.
                "cursor-arrow-on-controls": [self.hover_checks],
                "field-pointer": [self.hover_checks],
                "disabled-keeps-cursor": [self.hover_checks],
                "ask-chip-out-of-tab-order": [self.tab_checks],
                "help-card-out-of-tab-order": [self.tab_checks],
                "disabled-full-opacity": [self.rest_checks],
                "label-low": [self.rest_checks],
                "space-not-a-chord": [self.fire_checks],
                "dialog-opens-unfocused": [self.tab_checks],
                "dialog-wrapper-outline": [self.static_checks, self.tab_checks],
                "rename-ends-on-drag-out": [self.press_checks],
                # The cards are below the first screenful: the scrolled views are where they are judged.
                "theme-cards-wide": [self.static_checks, self.scroll_checks],
                "closed-dialog-hit-mismatch": [self.static_checks, self.hover_checks],
                "end-shells-wrong-focus": [self.tab_checks],
                # The page's disabled rows are below the first screenful: the scrolled views judge them too.
                "disabled-label-full-ink": [self.rest_checks, self.scroll_checks],
                "chosen-segment-no-edge": [self.rest_checks],
            }[FAULT]
        for step in steps:
            try:
                step()
            except Fail as e:
                self.ok(
                    step.__name__.replace("_checks", ""),
                    False,
                    "setup",
                    "the screen answers",
                    str(e),
                )
            if self.spec["close"] is None:
                continue
            if (
                step not in (self.static_checks, self.rest_checks)
                and not self.is_open()
                and step != self.flip_checks
            ):
                self.open()
        self.close()


def make_window(scale):
    if SIMULATE and SETTINGS:
        from simulated_settings import SimSettingsWindow

        return SimSettingsWindow(scale, THEME, FAULT)
    if SIMULATE and FLOATING:
        from simulated_floating import SimFloatingWindow

        return SimFloatingWindow(scale, THEME, FAULT)
    if SIMULATE:
        return SimWindow(scale, THEME, FAULT)
    win = RealWindow(scale, WORK, APP, CONFIG, FAULT, KEEP)
    try:
        # The pointer's shape as the user sees it, read from the window's Xvfb (cursor_shape.py).
        win.cursor_reader = cursor_shape.Pointer(win.env["DISPLAY"], SHAPES)
    except BaseException:
        win.close()
        raise
    return win


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: setup unknown fault {FAULT}")
        FAILED.append("setup")
        return
    names = arg("--screens", ",".join(SCREENS)).split(",")
    unknown = [n for n in names if n not in SCREENS]
    if unknown:
        print(f"FAIL: setup unknown screens {unknown}")
        FAILED.append("setup")
        return
    if not SIMULATE:
        for tool in ("Xvfb", "xdotool", "ffmpeg"):
            if not shutil.which(tool):
                FAILED.append(f"FAIL: setup {tool} missing")
                print(FAILED[-1])
                return
        global WORK
        if WORK_OVERRIDE:
            if WORK.exists():
                shutil.rmtree(WORK)
            WORK.mkdir(mode=0o700, parents=True)
        else:
            WORK = Path(
                tempfile.mkdtemp(
                    prefix="boltty-controls-gate-run.",
                    dir=os.environ.get("BOLTTY_GATE_TMP") or None,
                )
            )
        if KEEP:
            print(f"work folder: {WORK}", flush=True)
        global SHAPES
        cursor_shape.pin_theme()
        SHAPES = cursor_shape.Shapes()
    try:
        for s in SCALES:
            use_expected(s, THEME)
            win = make_window(s)
            try:
                for name in names:
                    Screen(win, name, SCREENS[name]).run()
            finally:
                if getattr(win, "cursor_reader", None) is not None:
                    win.cursor_reader.close()
                win.close()
    finally:
        if not SIMULATE and not KEEP:
            shutil.rmtree(WORK, ignore_errors=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:  # a crash still reports FAIL, never PASS
        FAILED.append(f"FAIL: gate crashed {type(e).__name__}: {e}")
        print(FAILED[-1])
    for (name, screen, scale), n in sorted(PASSED.items()):
        if not any(
            line.startswith(f"FAIL: {name} {screen} @{scale:g} ") for line in FAILED
        ):
            print(f"ok: {name} {screen} @{scale:g} ({n} checked)")
    if not FAILED and PASSED:
        print("PASS: controls")
        sys.exit(0)
    sys.exit(1)
