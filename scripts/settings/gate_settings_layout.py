#!/usr/bin/env python3
"""Gate for the Settings window's layout after Marc's Y26 (2026-11-25): the structure of the approved mockup
(mockups/settings-approved-2026-11-04.html) with the pages of docs/settings.md, dimmed
behind (Y31), and scaled down in narrow windows.

Usage: gate_settings_layout.py [--app PATH] [--fault NAME] [--keep] [--only L1|L2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 (device px =
logical px) in the side tabs harness, window 1200 x 800, one pane, top tabs. Boxes come from the control record
(scripts/window-chrome/RECORD.md); pixels from a screenshot.

Sources of the numbers, in this order (the maintainer's rule: the mockup only where the rulebook gives no value):
  [R]  the design rulebook, ~/git/agent-briefs/2026-11-16-boltty-design-rulebook.md: margin 12 around the panel
       (amendments, "Settings window sizes"); h_dialog_header 44; icons 16 in rows; hairline one device pixel.
  [M]  the approved mockup: the panel 780 x 600; the left section list 200 wide with the heading "Settings", its
       items 32 high; a title bar with the page's name and a Close button; one setting per row, at least 64 high, a 1 px divider between rows of a group; a
       footer "Changes apply and save as you go." with an "Open settings file" button.
  [Y]  Marc's decisions: Y26 the mockup's structure, Y31 a dim layer over the window behind Settings that closes it
       on a click outside; the plan: descriptions wrap rather than being cut, the panel scales down. Y36
       (decided 2026-11-25 on Marc's instruction): the mockup's 780 x 600 panel and 32 px section items,
       since the rulebook's 704 and 24 were made for the earlier card layout.

Record contract (the window writes these; to go into RECORD.md with the rebuild). Screen "settings" as today, plus:
  - each page in the section list: a control, kind list-row, group "settings-pages", axis vertical, label the page's
    name, checked on the open page, with its icon measured ("icon" not null);
  - landmarks: settings-nav (the section list's column), settings-nav-heading (with "text"), settings-title (the
    title bar's page name, with "text"), settings-row (each setting's row, index in reading order on the open page),
    settings-divider (each divider line, index in reading order), settings-row-description (each row's description
    text box, index as its row), settings-footer (with "text"), settings-scrim (the dim layer; [0,0,0,0] while
    Settings is closed); settings-panel and settings-header as today;
  - controls: the Close button, kind icon-button, label "Close", in the header; the footer's button, kind button,
    label "Open settings file".

Expected results, fixed before the run (W x H the window's size):
  L1 panel-place [M][R][Y36]: from the gear, with Ctrl+, and from the palette, and on each page,
     settings-panel is the same box: 780 wide, min(600, H - 24) high, centred (left = (W - 780) / 2, top =
     (H - height) / 2, each rounded either way).
  L2 section-list [M]: settings-nav is 200 wide (+-1) at the panel's left edge, as high as the panel; it holds
     settings-nav-heading with text "Settings" above one list-row item for each page of docs/settings.md, in its
     order, top to bottom, each 32 high [M][Y36], each with a 16 x 16 icon [R], the open page's checked;
     a click on "Keys" opens that page within 2 s (the settings line's "page" is "Keys", its item checked).
  L3 title-close [M]: settings-title's text is the open page's name (General when opened, Keys after L2's click);
     settings-header is 44 high [R]; an icon-button "Close" lies inside it; a click on it closes Settings within 2 s.
  L4 rows [M]: on General, at least 3 settings-row boxes, each at least 64 high, across the panel right of the
     section list; between each two rows of a group (no settings-group-label between them) exactly one
     settings-divider, 1 high [R], at least 90 % of the row's width.
  L5 footer [M]: settings-footer lies at the bottom of the content column, its text "Changes apply and save as you
     go.", and a button "Open settings file" inside it; a click on it shows an editor pane (an "editor-pane"
     landmark with an area) within 3 s.
  L6 scrim [Y31][M]: with Settings open, settings-scrim covers the window ([0, 0, W, H]). Dimming is measured on
     terminal text: with the tools panel off (so the pane reaches past the panel's left edge), the pane is first
     filled with lines of 90 bright white full blocks (U+2588, SGR 97; no line wraps), and the mean
     brightness of a 100 x 100 patch of them outside the panel (at least 120 with Settings closed, so the patch
     really is text) must be at most 60 % of that with Settings open. 60 % is the mockup's: it shows its dialogs on a
     backdrop mixed 40 % toward black (.stage, color-mix(... 60%, #000 40%)); the rulebook gives no value. A click on
     the scrim 40 px left of the panel closes Settings within 2 s, and the scrim's box is then [0,0,0,0].
  L7 descriptions-wrap [Y]: every settings-row-description on General lies wholly inside its row; after the window
     is made 640 x 480, every one still does, and at least one is taller than before (it wrapped, not cut).
  L8 narrow-window [R][Y]: in a 640 x 480 window settings-panel lies wholly inside the window at least 12 from
     every edge [R margin], is narrower than 780, and the section list is still 200 wide; every page's item still shows.

  L9 segment-contrast [R][M]: on the Appearance page, in the first row of segments (group row:*, one checked), the
     selected option must stand out two ways, each measured in the screenshot:
       text: the selected label's ink and an unselected label's ink (in each, the pixel inside label_box farthest
       in luminance from its segment's fill) differ by a WCAG contrast ratio of at least 2.0. The rulebook's
       hierarchy is foreground against muted_foreground ("never from a new grey"): #f7f7f7 / #a3a3a3 is 2.36 in
       dark, #111111 / #656565 3.2 in light; the mockup's selected label is --fg, the others --mfg.
       fill: the selected segment's fill and an unselected one's (each sampled 4 px inside the segment's left
       edge, at its vertical centre) differ by a contrast ratio of at least 1.4, a step a person sees at once. The
       rulebook gives no value; 1.4 is this gate's proposal (the earlier drawn lift, #434343 on the tray, is about
       1.7).
  L10 font-menu [Y][Y37 B]: on Appearance the "Terminal font" row's opener (the control in group row:font_family
     that is not its "Reset to default")
     opens a popover screen "font-menu" whose menu-item labels, read top to bottom while walking with Down to the
     end, are exactly, in this order: the installed monospace text fonts, `fc-list ':spacing=mono:color=false:lang=en'
     family` (each line's first name, without duplicates; color=false leaves out colour emoji fonts, lang=en keeps
     only fonts whose character set covers English, so symbol and icon fonts go), together with the bundled families
     (BUNDLED_FAMILIES: Geist Mono, JetBrains Mono and the six coding fonts of Y84 B), sorted without regard to case. The current family is checked (the window starts
     with font_family Liberation Mono, an installed one); a click on another family writes it as font_family to
     config.xml within 2 s. The opener is first brought into view as a person would, by turning the wheel over the
     page body until it is listed visible (at most 40 turns of 2 notches), and only then clicked: since the Blocks
     row came back to Appearance (dev.23) the font row starts below the body's fold, and a click on a control out of
     view lands on the footer instead.
  L11 font-stepper [Y]: on Appearance the "Font size" row has two buttons in group row:font_size, labelled "−"
     (U+2212) and "+". With font_size 16, "+" writes 17 within 2 s, then "−" twice writes 15; in a window started at
     32, "+" leaves 32, and in one started at 8, "−" leaves 8 (the range is 8 to 32). The stepper keeps to the
     range itself: after each press, Settings shows no error banner (the error-banner landmark has no text), so a
     stepper that tries to write 33 or 7 and is refused by the settings store fails too.

  L12 corners [R]: the panel's radius is 12 at all four corners, so nothing is painted outside it. In Graphite
     dark and light, on Appearance (section list, title bar and footer all there): at each corner of settings-panel
     the pixels (1,1), (2,1), (1,2), (2,2), (3,1) and (1,3) in from the corner, all outside a 12 px arc, show what
     is behind the panel (the pixel 2 px outside it on the same row), not the panel's fill: nearer to the one behind,
     the difference at most 4 grey levels or 35% of the fill's difference.

Prints one "PASS Ln name" or "FAIL Ln name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs), each failing its check:
  settings-moves L1, nav-drops-page L2, close-button-dead L3, rows-no-dividers L4, open-settings-file-dead L5,
  scrim-click-ignored and scrim-faint L6, descriptions-cut L7, settings-fixed-size L8, segment-flat L9,
  font-menu-drops-family L10, font-stepper-unbounded L11, settings-corners-square L12 (the section list, title bar
  and footer paint square corners over the panel's rounded ones).
"""

import itertools
import os
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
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

PANEL_WIDTH, PANEL_MAX_HEIGHT = 780, 600  # [M], Y36
PANEL_MARGIN = 12  # [R]
HEADER_HEIGHT = 44  # [R] h_dialog_header
NAV_WIDTH = 200  # [M]
NAV_ITEM_HEIGHT = 32  # [M], Y36
ICON = 16  # [R] icons in rows
ROW_MIN_HEIGHT = 64  # [M]
HAIRLINE = 1  # [R] at scale 1
# AI help sits between Agents and History (AI help, Marc 2026-11-27); Post-AI mode hides it, which
# scripts/ai-help/gate_ai_settings.py S5 checks.
# The pages in docs/settings.md, in its order.
PAGES = [
    "General",
    "Accounts & models",
    "Appearance",
    "Terminal",
    "Sessions",
    "Servers",
    "Editor",
    "Agents",
    "AI help",
    "History",
    "Keys",
]
FOOTER_TEXT = "Changes apply and save as you go."  # [M]
OPEN_FILE = "Open settings file"  # [M]
DIM_MAX = 0.60  # [M] the patch's brightness with Settings open, at most this share of it closed
TEXT_PATCH_MIN = (
    120  # the patch's brightness with Settings closed: it really is bright text
)
INK_CONTRAST_MIN = 2.0  # [R] foreground against muted_foreground is 2.36 in dark
FILL_CONTRAST_MIN = 1.4  # proposed: a fill step a person sees at once
FONT_SIZE_RANGE = (8, 32)
MENU_SCREENFUL = 20  # more items than the font menu shows at once
NARROW = (640, 480)
LIVE_SECONDS = 2.0
EDITOR_SECONDS = 3.0
SETTLE_SECONDS = 1.0

NAMES = {
    "L1": "panel-place",
    "L2": "section-list",
    "L3": "title-close",
    "L4": "rows",
    "L5": "footer",
    "L6": "scrim",
    "L7": "descriptions-wrap",
    "L8": "narrow-window",
    "L9": "segment-contrast",
    "L10": "font-menu",
    "L11": "font-stepper",
    "L12": "corners",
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


def wait_for(test, seconds):
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


# ---------------------------------------------------------------- reading the record


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def inside(box, area, margin=0):
    return (
        box[0] >= area[0] + margin
        and box[1] >= area[1] + margin
        and box[0] + box[2] <= area[0] + area[2] - margin
        and box[1] + box[3] <= area[1] + area[3] - margin
    )


def near(a, b, tolerance=1):
    return abs(a - b) <= tolerance


def settings_line(win):
    return win.screen("settings")


def is_open(win):
    line = settings_line(win)
    return bool(line and line.get("controls"))


def page(win):
    line = settings_line(win)
    return line.get("page") if line and line.get("controls") else None


def controls(win):
    line = settings_line(win)
    return line.get("controls", []) if line else []


def control(win, kind, label, group=None):
    return next(
        (
            c
            for c in controls(win)
            if c.get("kind") == kind
            and c.get("label") == label
            and (group is None or c.get("group") == group)
        ),
        None,
    )


def nav_items(win):
    """The section list's items, top to bottom."""
    items = [
        c
        for c in controls(win)
        if c.get("kind") == "list-row" and c.get("group") == "settings-pages"
    ]
    return sorted(items, key=lambda c: c["box"][1])


def landmark(win, name, index=0):
    return win.landmark_lines(name).get(index) or {}


def landmarks(win, name):
    """{index: line} of landmark `name` with an area, in index order."""
    return {
        index: line
        for index, line in sorted(win.landmark_lines(name).items())
        if shown(line.get("box"))
    }


def panel(win):
    return landmark(win, "settings-panel").get("box")


# ---------------------------------------------------------------- acting


def open_with_gear(win):
    gear = next(
        (c for c in win.screen("main-window")["controls"] if c.get("id") == 3), None
    )
    if gear is None:
        raise Fail("no gear (main-window control 3)")
    win.click_box(gear["box"])
    win.away()
    if not wait_for(lambda: is_open(win), LIVE_SECONDS):
        raise Fail("the gear did not open Settings")
    time.sleep(0.5)


def close(win):
    for _ in range(2):
        if not is_open(win):
            break
        win.key("Escape")
        wait_for(lambda: not is_open(win), LIVE_SECONDS)
    win.away()


def go_to(win, name):
    """Opens page `name` from the section list."""
    item = next((c for c in nav_items(win) if c.get("label") == name), None)
    if item is None:
        raise Fail(f"no section-list item {name!r}")
    win.click_box(item["box"])
    win.away()
    if not wait_for(lambda: page(win) == name, LIVE_SECONDS):
        raise Fail(f"a click on {name!r} did not open that page (page {page(win)!r})")
    time.sleep(0.4)


def expected_panel(width, height):
    panel_height = min(PANEL_MAX_HEIGHT, height - 2 * PANEL_MARGIN)
    return (
        (width - PANEL_WIDTH) / 2,
        (height - panel_height) / 2,
        PANEL_WIDTH,
        panel_height,
    )


def resize(win, width, height):
    win.x("windowsize", "--sync", win.wid, str(width), str(height))
    time.sleep(SETTLE_SECONDS)


def brightness(win, box):
    x, y, w, h = (int(v) for v in box)
    return float(np.asarray(win.shot("patch"))[y : y + h, x : x + w].mean())


# ---------------------------------------------------------------- the checks


def panel_place(win):
    seen = []
    open_with_gear(win)
    seen.append(("the gear", panel(win)))
    for name in PAGES:
        go_to(win, name)
        seen.append((f"page {name}", panel(win)))
    close(win)
    win.key("ctrl+comma")
    wait_for(lambda: is_open(win), LIVE_SECONDS)
    time.sleep(0.5)
    seen.append(("Ctrl+,", panel(win)))
    close(win)
    win.key("ctrl+shift+p")
    time.sleep(0.5)
    win.type("settings")
    time.sleep(0.5)
    win.key("Return")
    wait_for(lambda: is_open(win), LIVE_SECONDS)
    time.sleep(0.5)
    seen.append(("the palette", panel(win)))
    close(win)
    want = expected_panel(win.pw, win.ph)
    wrong = [
        (how, box)
        for how, box in seen
        if not box or not all(near(a, b) for a, b in zip(box, want))
    ]
    check(
        "L1",
        not wrong,
        f"the panel should be {[round(v, 1) for v in want]} each time; different: {wrong}",
    )


def section_list(win):
    open_with_gear(win)
    problems = []
    box, nav = panel(win), landmark(win, "settings-nav").get("box")
    if not shown(nav):
        problems.append("no settings-nav landmark")
    elif not (
        near(nav[2], NAV_WIDTH) and near(nav[0], box[0]) and near(nav[3], box[3], 2)
    ):
        problems.append(
            f"settings-nav {nav} should be {NAV_WIDTH} wide at the panel's left edge, panel high (panel {box})"
        )
    heading = landmark(win, "settings-nav-heading")
    if heading.get("text") != "Settings":
        problems.append(
            f"the section list's heading should be 'Settings' (observed {heading.get('text')!r})"
        )
    items = nav_items(win)
    labels = [c.get("label") for c in items]
    if labels != PAGES:
        problems.append(
            f"the section list should hold {PAGES} top to bottom (observed {labels})"
        )
    for item in items:
        icon = item.get("icon")
        if not near(item["box"][3], NAV_ITEM_HEIGHT) or not (
            icon and near(icon[2], ICON) and near(icon[3], ICON)
        ):
            problems.append(
                f"item {item.get('label')!r}: box {item['box']} should be {NAV_ITEM_HEIGHT} high with a "
                f"{ICON} x {ICON} icon (icon {icon})"
            )
    checked = [c.get("label") for c in items if c.get("checked")]
    if items and checked != [page(win)]:
        problems.append(
            f"the checked item should be the open page {page(win)!r} (checked {checked})"
        )
    if items and not problems:
        keys = next(c for c in items if c.get("label") == "Keys")
        win.click_box(keys["box"])
        win.away()
        if not wait_for(
            lambda: (
                page(win) == "Keys"
                and [c.get("label") for c in nav_items(win) if c.get("checked")]
                == ["Keys"]
            ),
            LIVE_SECONDS,
        ):
            problems.append(f"a click on 'Keys' should open Keys (page {page(win)!r})")
    close(win)
    check("L2", not problems, "; ".join(problems))


def title_close(win):
    open_with_gear(win)
    problems = []
    title = landmark(win, "settings-title")
    if title.get("text") != page(win):
        problems.append(
            f"the title should be the page's name {page(win)!r} (observed {title.get('text')!r})"
        )
    header = landmark(win, "settings-header").get("box")
    if not header or not near(header[3], HEADER_HEIGHT):
        problems.append(
            f"settings-header should be {HEADER_HEIGHT} high (observed {header})"
        )
    button = control(win, "icon-button", "Close")
    if button is None or not header or not inside(button["box"], header):
        problems.append(
            f"an icon-button 'Close' should lie in the header (observed {button and button['box']})"
        )
    else:
        win.click_box(button["box"])
        win.away()
        if not wait_for(lambda: not is_open(win), LIVE_SECONDS):
            problems.append(
                f"a click on Close did not close Settings within {LIVE_SECONDS:g} s"
            )
    close(win)
    check("L3", not problems, "; ".join(problems))


def rows(win):
    open_with_gear(win)
    go_to(win, "General")
    problems = []
    box, nav = panel(win), landmark(win, "settings-nav").get("box")
    content = (
        [nav[0] + nav[2], box[1], box[0] + box[2] - nav[0] - nav[2], box[3]]
        if shown(nav)
        else box
    )
    found = [line["box"] for line in landmarks(win, "settings-row").values()]
    if len(found) < 3:
        problems.append(
            f"{len(found)} settings-row landmarks on General (want 3 or more)"
        )
    # The body scrolls: a row below the fold keeps the box it would have (RECORD.md), so the rows are checked to lie
    # across the content column, right of the section list, and to start below its top. General outgrew the panel
    # when the Layout group moved onto it (side panels, Marc 2026-11-27).
    for row in found:
        across = row[0] >= content[0] and row[0] + row[2] <= content[0] + content[2]
        if row[3] < ROW_MIN_HEIGHT or not across or row[1] < content[1]:
            problems.append(
                f"row {row} should be at least {ROW_MIN_HEIGHT} high, across the content {content} and below its top"
            )
    labels = [line["box"] for line in landmarks(win, "settings-group-label").values()]
    dividers = [line["box"] for line in landmarks(win, "settings-divider").values()]
    ordered = sorted(found, key=lambda b: b[1])
    for upper, lower in itertools.pairwise(ordered):
        if any(upper[1] < label[1] < lower[1] for label in labels):
            continue
        between = [
            d
            for d in dividers
            if upper[1] < d[1] <= lower[1]
            and d[3] == HAIRLINE
            and d[2] >= 0.9 * upper[2]
        ]
        if len(between) != 1:
            problems.append(
                f"between rows {upper} and {lower}: {len(between)} dividers 1 high and 90 % wide (want 1)"
            )
    close(win)
    check("L4", not problems, "; ".join(problems[:4]))


def footer(win):
    open_with_gear(win)
    problems = []
    foot = landmark(win, "settings-footer")
    box = panel(win)
    if foot.get("text") != FOOTER_TEXT:
        problems.append(
            f"settings-footer's text should be {FOOTER_TEXT!r} (observed {foot.get('text')!r})"
        )
    elif not near(foot["box"][1] + foot["box"][3], box[1] + box[3], 2):
        problems.append(
            f"the footer {foot['box']} should end at the panel's bottom {box}"
        )
    button = control(win, "button", OPEN_FILE)
    if (
        button is None
        or not shown(foot.get("box"))
        or not inside(button["box"], foot["box"])
    ):
        problems.append(
            f"a button {OPEN_FILE!r} should lie in the footer (observed {button and button['box']})"
        )
    else:
        win.click_box(button["box"])
        win.away()
        if not wait_for(lambda: landmarks(win, "editor-pane"), EDITOR_SECONDS):
            problems.append(
                f"{OPEN_FILE!r} showed no editor pane within {EDITOR_SECONDS:g} s"
            )
    close(win)
    check("L5", not problems, "; ".join(problems))


def scrim(win):
    block = "\\342\\226\\210"  # U+2588 in UTF-8, as printf's octal escapes
    win.send(
        0,
        f"clear; for i in $(seq 40); do printf '\\033[97m'; printf '{block}%.0s' $(seq 90); printf '\\033[0m\\n'; done\r",
    )
    time.sleep(1.5)
    want = expected_panel(win.pw, win.ph)
    patch = [int(want[0]) - 140, int(win.ph / 2) - 50, 100, 100]
    before = brightness(win, patch)
    open_with_gear(win)
    problems = []
    if before < TEXT_PATCH_MIN:
        problems.append(
            f"the text patch {patch} is too dark to measure ({before:.0f}, want {TEXT_PATCH_MIN} or more)"
        )
    layer = landmark(win, "settings-scrim").get("box")
    if layer != [0, 0, win.pw, win.ph]:
        problems.append(
            f"settings-scrim should be [0, 0, {win.pw}, {win.ph}] (observed {layer})"
        )
    after = brightness(win, patch)
    if not after <= DIM_MAX * before:
        problems.append(
            f"terminal text outside the panel should dim to at most {DIM_MAX:.0%} "
            f"(brightness {before:.0f} -> {after:.0f}, {after / max(before, 1):.0%})"
        )
    box = panel(win)
    win.move(box[0] - 40, box[1] + box[3] / 2)
    time.sleep(0.15)
    win.x("click", "1")
    time.sleep(0.3)
    win.away()
    if not wait_for(lambda: not is_open(win), LIVE_SECONDS):
        problems.append(
            f"a click on the scrim did not close Settings within {LIVE_SECONDS:g} s"
        )
    elif shown(landmark(win, "settings-scrim").get("box")):
        problems.append(
            f"the scrim stays after Settings closed ({landmark(win, 'settings-scrim').get('box')})"
        )
    close(win)
    check("L6", not problems, "; ".join(problems))


def descriptions(win):
    """{index: (description box, row box)} on the open page."""
    rows_by_index = {
        i: line["box"] for i, line in landmarks(win, "settings-row").items()
    }
    return {
        i: (line["box"], rows_by_index.get(i))
        for i, line in landmarks(win, "settings-row-description").items()
    }


def descriptions_wrap(win):
    open_with_gear(win)
    go_to(win, "General")
    problems = []
    wide = descriptions(win)
    if not wide:
        problems.append("no settings-row-description landmarks on General")
    resize(win, *NARROW)
    narrow = descriptions(win)
    for label, found in (("wide", wide), ("narrow", narrow)):
        for i, (text, row) in found.items():
            if not row or not inside(text, row):
                problems.append(
                    f"{label}: description {i} {text} is not inside its row {row}"
                )
    if wide and not any(i in wide and narrow[i][0][3] > wide[i][0][3] for i in narrow):
        problems.append("in the narrow window no description grew taller: none wrapped")
    resize(win, win.pw, win.ph)
    close(win)
    check("L7", not problems, "; ".join(problems[:4]))


def narrow_window(win):
    resize(win, *NARROW)
    open_with_gear(win)
    problems = []
    box = panel(win)
    area = [0, 0, *NARROW]
    if not box or not inside(box, area, PANEL_MARGIN) or box[2] >= PANEL_WIDTH:
        problems.append(
            f"in a {NARROW[0]} x {NARROW[1]} window the panel {box} should lie {PANEL_MARGIN} or more inside every "
            f"edge and be narrower than {PANEL_WIDTH}"
        )
    nav = landmark(win, "settings-nav").get("box")
    if not shown(nav) or not near(nav[2], NAV_WIDTH):
        problems.append(
            f"the section list should stay {NAV_WIDTH} wide (observed {nav})"
        )
    labels = [c.get("label") for c in nav_items(win)]
    if labels != PAGES:
        problems.append(
            f"the section list should still hold the {len(PAGES)} pages (observed {labels})"
        )
    close(win)
    resize(win, win.pw, win.ph)
    check("L8", not problems, "; ".join(problems))


def luminance(colour):
    """WCAG relative luminance of an sRGB colour."""

    def channel(value):
        value /= 255
        return value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4

    r, g, b = (channel(v) for v in colour[:3])
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    high, low = sorted((luminance(a), luminance(b)), reverse=True)
    return (high + 0.05) / (low + 0.05)


def segment_colours(image, segment):
    """(fill, ink) of a segment: the fill 4 px inside its left edge at its vertical centre, the ink the pixel inside
    its label_box farthest in luminance from that fill."""
    x, y, _, h = segment["box"]
    fill = tuple(int(v) for v in image[y + h // 2, x + 4])
    lx, ly, lw, lh = segment.get("label_box") or segment["box"]
    part = image[ly : ly + lh, lx : lx + lw].reshape(-1, 3)
    target = luminance(fill)
    ink = max(
        (tuple(int(v) for v in p) for p in part),
        key=lambda p: abs(luminance(p) - target),
    )
    return fill, ink


def segment_contrast(win):
    open_with_gear(win)
    go_to(win, "Appearance")
    groups = {}
    for c in controls(win):
        if (
            c.get("kind") == "segment"
            and str(c.get("group", "")).startswith("row:")
            and c.get("visible", True)
        ):
            groups.setdefault(c["group"], []).append(c)
    row = next(
        (
            g
            for g in groups.values()
            if len(g) >= 2 and sum(bool(c.get("checked")) for c in g) == 1
        ),
        None,
    )
    if row is None:
        check(
            "L9",
            False,
            "no visible row of segments with exactly one checked on Appearance",
        )
        close(win)
        return
    image = np.asarray(win.shot("segments"))
    selected = next(c for c in row if c.get("checked"))
    other = next(c for c in row if not c.get("checked"))
    (fill_on, ink_on), (fill_off, ink_off) = (
        segment_colours(image, selected),
        segment_colours(image, other),
    )
    ink, fill = contrast(ink_on, ink_off), contrast(fill_on, fill_off)
    close(win)
    check(
        "L9",
        ink >= INK_CONTRAST_MIN and fill >= FILL_CONTRAST_MIN,
        f"{selected['group']}: selected {selected['label']!r} against {other['label']!r}: ink {ink_on} vs {ink_off} "
        f"contrast {ink:.2f} (want {INK_CONTRAST_MIN} or more); fill {fill_on} vs {fill_off} contrast {fill:.2f} "
        f"(want {FILL_CONTRAST_MIN} or more)",
    )


# Shipped with Boltty, not installed for fontconfig (crates/boltty/src/fonts.rs, BUNDLED): Geist Mono and
# JetBrains Mono, and the six coding fonts of the bundled-fonts rule (Marc, 2026-11-27, Y84 B).
BUNDLED_FAMILIES = (
    "Geist Mono",
    "JetBrains Mono",
    "Fira Code",
    "Cascadia Code",
    "Monaspace Neon",
    "Maple Mono",
    "IBM Plex Mono",
    "Iosevka",
)


def mono_families():
    """The font menu's expected families in order: the installed monospace text fonts as fontconfig names them (each
    line's first name, without duplicates) and the bundled ones, sorted without regard to case."""
    out = subprocess.run(
        ["fc-list", ":spacing=mono:color=false:lang=en", "family"],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    installed = {
        line.split(",")[0].strip() for line in out.splitlines() if line.strip()
    }
    return sorted(installed | set(BUNDLED_FAMILIES), key=str.casefold)


def menu_items(win):
    line = win.screen("font-menu")
    return [
        c
        for c in (line.get("controls", []) if line else [])
        if c.get("kind") == "menu-item"
    ]


def config_value(win, key):
    try:
        found = ET.parse(win.config_path).getroot().find(key)
    except (ET.ParseError, OSError):
        return None
    return (found.text or "").strip() if found is not None else None


def into_view(win, test, turns=40):
    """The Settings control `test` picks, after wheel turns over the page body (towards it, 2 notches at a time)
    have brought it whole into view ("visible"); None when there is no such control or it never comes into view."""
    for _ in range(turns):
        found = next((c for c in controls(win) if test(c)), None)
        if found is None or found.get("visible", True):
            return found
        panel = landmark(win, "settings-panel").get("box")
        if not shown(panel):
            return None
        _, y, _, h = panel
        before = (win.screen("settings") or {}).get("scroll")
        win.wheel(found["box"][0], y + h // 2, 2, down=found["box"][1] > y + h // 2)
        time.sleep(0.2)
        if (win.screen("settings") or {}).get("scroll") == before:
            break
    found = next((c for c in controls(win) if test(c)), None)
    return found if found is not None and found.get("visible", True) else None


def font_menu(win):
    open_with_gear(win)
    go_to(win, "Appearance")
    if not any(c.get("group") == "row:font_family" for c in controls(win)):
        check("L10", False, "no control in group row:font_family on Appearance")
        close(win)
        return
    # A changed row also holds "Reset to default" in its group (RECORD.md, Reset in Settings): the opener is the other.
    opener = into_view(
        win, lambda c: c.get("group") == "row:font_family" and c.get("label") != "Reset to default"
    )
    if opener is None:
        check("L10", False, "the font row's opener did not come into view with the wheel over the page body")
        close(win)
        return
    win.click_box(opener["box"])
    win.away()
    if not wait_for(lambda: menu_items(win), LIVE_SECONDS):
        check("L10", False, "the font row's opener opened no font-menu with menu items")
        close(win)
        return
    seen, checked, unchanged = {}, set(), 0
    while unchanged <= MENU_SCREENFUL and len(seen) < 400:
        before = len(seen)
        for item in sorted(menu_items(win), key=lambda c: c["box"][1]):
            seen.setdefault(item["label"], item)
            if item.get("checked"):
                checked.add(item["label"])
        unchanged = unchanged + 1 if len(seen) == before else 0
        win.key("Down")
        time.sleep(0.1)
    want = mono_families()
    problems = []
    if list(seen) != want:
        problems.append(
            f"the menu, top to bottom, {list(seen)} should be {want} (missing {sorted(set(want) - set(seen))}, "
            f"extra {sorted(set(seen) - set(want))})"
        )
    current = config_value(win, "font_family") or opener.get("label")
    if checked != {current}:
        problems.append(
            f"the checked family should be the current one {current!r} (checked {sorted(checked)})"
        )
    win.key("Escape")
    time.sleep(0.3)
    win.click_box(opener["box"])
    win.away()
    wait_for(lambda: menu_items(win), LIVE_SECONDS)
    target = next(
        (
            c
            for c in menu_items(win)
            if c.get("label") != current and c.get("visible", True)
        ),
        None,
    )
    if target is None:
        problems.append("no other family visible in the menu to choose")
    else:
        win.click_box(target["box"])
        win.away()
        if not wait_for(
            lambda: config_value(win, "font_family") == target["label"], LIVE_SECONDS
        ):
            problems.append(
                f"choosing {target['label']!r} should write it as font_family (config holds "
                f"{config_value(win, 'font_family')!r})"
            )
    close(win)
    check("L10", not problems, "; ".join(problems))


def font_size(win):
    value = config_value(win, "font_size")
    try:
        return float(value)
    except (TypeError, ValueError):
        return None


def stepper(win, label):
    """The font size row's `label` button, scrolled whole into view first: below the fold the footer covers it and
    a click would land on the footer's "Open settings file"."""
    return into_view(
        win,
        lambda c: c.get("kind") == "button" and c.get("label") == label and c.get("group") == "row:font_size",
    )


def font_stepper(start, presses):
    """One window at font_size `start`; `presses` is a list of (label, expected font_size after it)."""
    results_here = []

    def run(win):
        open_with_gear(win)
        go_to(win, "Appearance")
        for label, want in presses:
            button = stepper(win, label)
            if button is None:
                results_here.append(
                    f"from {start}: no button {label!r} in group row:font_size"
                )
                break
            win.click_box(button["box"])
            win.away()
            ok = wait_for(
                lambda w=want: (
                    font_size(win) is not None and abs(font_size(win) - w) < 0.01
                ),
                LIVE_SECONDS,
            )
            time.sleep(0.5)
            if not ok or abs((font_size(win) or 0) - want) >= 0.01:
                results_here.append(
                    f"from {start}: after {label!r} font_size should be {want:g} (is {font_size(win)})"
                )
                break
            banner = landmark(win, "error-banner").get("text")
            if banner:
                results_here.append(
                    f"from {start}: after {label!r} Settings shows an error: {banner!r}"
                )
                break
        close(win)

    return run, results_here


# ---------------------------------------------------------------- the windows


CORNER_POINTS = ((1, 1), (2, 1), (1, 2), (2, 2), (3, 1), (1, 3))


def corner_problems(image, box, theme):
    """The corner points of the panel at `box` that show its fill instead of what is behind it."""
    x, y, w, h = (int(v) for v in box)
    problems = []

    def grey(px, py):
        return float(image[py, px, :3].mean())

    for name, left, top in (("top left", True, True), ("top right", False, True),
                            ("bottom left", True, False), ("bottom right", False, False)):
        def at(ox, oy, left=left, top=top):
            return (x + ox if left else x + w - 1 - ox), (y + oy if top else y + h - 1 - oy)

        # The panel's own fill next to this corner, clear of the arc and of any text.
        fill = grey(*at(16, 3))
        wrong = []
        for ox, oy in CORNER_POINTS:
            px, py = at(ox, oy)
            behind = grey(x - 2 if left else x + w + 1, py)
            if abs(grey(px, py) - behind) > max(4.0, 0.35 * abs(fill - behind)):
                wrong.append(f"({ox},{oy}) {grey(px, py):.0f} behind {behind:.0f} fill {fill:.0f}")
        if wrong:
            problems.append(f"{theme} {name}: " + ", ".join(wrong[:3]))
    return problems


def corners(theme, problems):
    def step(win):
        open_with_gear(win)
        go_to(win, "Appearance")
        win.away()
        time.sleep(SETTLE_SECONDS)
        image = np.asarray(win.shot("corners"))
        problems.extend(corner_problems(image, panel(win), theme))

    return step


def write_config(extra=""):
    """A config.xml writer: one pane, top tabs, the dark theme unless `extra` names one (the system theme follows the
    desktop, and there is none here), and the lines in `extra`."""
    if "<theme>" not in extra:
        extra = "  <theme>dark</theme>\n" + extra

    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <tab_style>horizontal</tab_style>\n" + extra + "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def run_window(number, step, config=None):
    work = Path(tempfile.mkdtemp(prefix="boltty-settings-layout-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                keep=KEEP,
                config_file=config or write_config(),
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
    steps = {
        "L1": panel_place,
        "L2": section_list,
        "L3": title_close,
        "L4": rows,
        "L5": footer,
        "L7": descriptions_wrap,
        "L8": narrow_window,
        "L9": segment_contrast,
    }
    for number, step in steps.items():
        if not ONLY or number == ONLY:
            run_window(number, step)
    if not ONLY or ONLY == "L6":
        run_window("L6", scrim, write_config("  <tools_panel>off</tools_panel>\n"))
    if not ONLY or ONLY == "L10":
        # An installed family, so the menu has a current family to check (the bundled default is not in fc-list).
        run_window(
            "L10",
            font_menu,
            write_config("  <font_family>Liberation Mono</font_family>\n"),
        )
    if not ONLY or ONLY == "L11":
        low, high = FONT_SIZE_RANGE
        problems = []
        for start, presses in (
            (16, [("+", 17), ("\u2212", 16), ("\u2212", 15)]),
            (high, [("+", high)]),
            (low, [("\u2212", low)]),
        ):
            step, found = font_stepper(start, presses)
            run_window("L11", step, write_config(f"  <font_size>{start}</font_size>\n"))
            problems += found
        if "L11" not in results:
            check("L11", not problems, "; ".join(problems))
    if not ONLY or ONLY == "L12":
        problems = []
        for theme in ("dark", "light"):
            run_window("L12", corners(theme, problems), write_config(f"  <theme>{theme}</theme>\n"))
        if "L12" not in results:
            check("L12", not problems, "; ".join(problems[:6]))
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
