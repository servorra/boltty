#!/usr/bin/env python3
"""About gate (Marc, 2026-11-28, Y87 A): the logo as the title bar's icon, which is also the window's menu
button, and an About dialog (logo, name, version, licence) reachable from that menu and from the palette, drawn with
the window's tokens.

Every box is the control record's, in device pixels ("s" below is the window's scale). Colours come from the theme
files the window uses by default (assets/themes/graphite-dark.json and graphite-light.json, their "colors": with
no theme_dark or theme_light set the window draws Graphite, window_theme.rs chosen_id). Reference
images are the bundled app icon PNGs (assets/icons/hicolor/<N>x<N>/apps/boltty.png), composited over the colour
they are drawn on; "matches" means a mean absolute difference over the R, G and B of every pixel of at most 4 (of
255).

Three windows (side_window.SideWindow; the third at scale 2 through GPUI_X11_SCALE_FACTOR):
  dark   scale 1, theme dark, top tabs
  light  scale 1, theme light, side tabs (tab_style vertical)
  big    scale 2, theme light, top tabs

Checks:
  A1 title-icon     In every window the control "Boltty menu" is the standard bar IconButton, [8s, 6s, 28s, 28s]
                    (SPACE_8 from the bar's left, BUTTON_HEIGHT_BAR 28 centred in the 40 px bar), left of every other
                    title-bar control; the landmark "title-icon" is the icon centred in it, [14s, 12s, 16s, 16s]; and
                    its pixels match the bundled PNG of the small-size drawing at 16s (16x16 at scale 1, 24x24 at
                    1.5, 32x32 at 2) over the button's rest fill (the pixel at (11s, 20s), inside the button and
                    clear of the icon). A failure says which way it fails: "nothing drawn" when every pixel of the
                    box is within 8 per channel of one another, and "nearer the full drawing" when the box is closer
                    to the 512 px PNG (a render of the scalable master) scaled to 16s than to the small-size PNG. The
                    expected value was 24 px at [8s, 8s] until 2026-11-28: a 24 px logo
                    in the 28 px button covers the fill that gate-controls.py reads (the commonest grey in the box)
                    and the corners it measures the radius at, so the two gates could not both pass; the maintainer chose
                    16 px in the standard button (Y87, A).
  A2 app-menu       dark: the control "Boltty menu" (kind icon-button, group "app-menu-button") has a hit box at least
                    24s each way (MIN_HIT_SIZE) that covers the title-icon box; a click on it shows, within 2 s, two
                    menu-item controls in group "app-menu", "Settings" then "About Boltty"; Escape closes them (none
                    listed within 1 s) and then the keyboard is the pane's: `echo a87-$((40+47))` and Return print
                    a87-87 within 5 s. Clicking "Settings" in the menu opens Settings (the "settings-panel" landmark,
                    a nonzero box, within 2 s).
  A3 about-menu     dark: menu, then a click on "About Boltty": the landmark "about" (a nonzero box) within 2 s, and no
                    app-menu item listed.
  A4 about-palette  light: Ctrl+Shift+P, "about" typed: the first palette-row (group palette-rows, top first) is
                    "About Boltty"; Return: the "about" landmark within 2 s.
  A5 content        dark: the landmark texts "about-name" "Boltty", "about-version" "Version V" and "about-licence"
                    "MIT OR Apache-2.0", where V is the last word of `boltty --version` of the binary under test,
                    which must also be the workspace version in Cargo.toml.
  A6 logo           dark and big: the landmark "about-logo" is 64s x 64s, its centre within 1 px of the dialog's
                    centre across, and its pixels match the 64x64 PNG (128x128 at scale 2) over the theme's card.
  A7 tokens         The "about" box is 360s wide and centred in the window, each way within 1 px. Its landmark
                    "about-title" has text "About Boltty"; the control "Close" (kind icon-button, group "about") has
                    its centre 22s below the dialog's top within 1 px (in the 44 px header) and its right edge at most
                    16s left of the dialog's right edge. In dark and light, the pixel 3s inside the dialog's left edge
                    at half its height is the theme's card, and the dialog's leftmost column at half its height is
                    the theme's border over the card, each within 3 per channel. big (light): the corner is the
                    radius_lg of 10: the area of the top-left corner left uncovered, estimated from a 2r x 2r device
                    px square (r = 10s) as the sum of each pixel's share of the outside colour (the outermost pixels
                    read against the border over the card, chrome_pixels.corner_area_radius, so the hairline counts
                    as covered), is r^2 (1 - pi/4)
                    within 15% (an 8 px radius leaves 36% less). light: the dialog dims the window as Settings does:
                    the pixel at (30s, H - 30s) with About open equals the same pixel with Settings open within 3 per
                    channel, and differs from it with neither open by at least 20.
  A8 keyboard       dark: Escape with About open: the "about" landmark absent within 1 s, then `echo a87-$((40+47))`
                    and Return print a87-87 within 5 s.
  A9 credit         dark, About open from the menu (Marc, 2026-11-29, Y100 A: the credit line Boltty carries in
                    NOTICE and the README): the landmark "about-credit" has exactly the text
                    "Created by Marc Mironescu (@rustytensor)"
                    with no full stop; its box lies inside the "about" box; its top is at or below the bottom of
                    "about-version" and at most 16s below it; and no other text landmark of the dialog (about-name,
                    about-licence, about-title) starts between the two.
  A10 copyright     dark, the same dialog (Marc, 2026-12-05, Y177 A): the landmark "about-copyright" has exactly the
                    text "© 2026 Servorra LLC" (U+00A9, one space after it); its box lies inside the "about" box; it
                    is on its own line under the credit: its top is at or below the bottom of "about-credit" and at
                    most 16s below it, and no other text landmark of the dialog starts between the two.
  A11 maker         dark, the same dialog: the landmark "about-maker" has exactly the text
                    "From Servorra, the makers of Larra", inside the "about" box, its top at or below the bottom of
                    "about-copyright" and at most 16s below it.

Prints one "PASS An name" or "FAIL An name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each failing its check:
  title-icon-missing A1 ("nothing drawn"), icon-from-master A1 ("nearer the full drawing": the master's full drawing
  shown at 16 px instead of the small-size drawing; drawn from a render of the master, since the 1024 px scalable
  file with its filters takes seconds to rasterise and would still be blank when the gate looks),
  app-menu-dead A2 (the button draws but its click does nothing, so A3 fails too), palette-no-about A4,
  about-version-stale A5 (a fixed version string), about-logo-missing A6, about-raw-colours A7 (the dark theme's
  colours in light), about-esc-dead A8, about-credit-missing A9 (the dialog draws no credit line),
  about-copyright-missing A10 (the dialog draws no copyright line), about-maker-missing A11.

With --fault, a fault that names its reason (FAULT_REASONS) must fail its check with that reason: otherwise the gate
prints "WRONG-REASON fault NAME: why" and exits 3, so a fault that fails for another fault's reason is not counted
as caught.

Usage: gate_about.py [--app PATH] [--fault NAME] [--only An] [--keep]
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
from PIL import Image

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
from chrome_harness import Fail, RealWindow, until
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

NAMES = {
    "A1": "title-icon",
    "A2": "app-menu",
    "A3": "about-menu",
    "A4": "about-palette",
    "A5": "content",
    "A6": "logo",
    "A7": "tokens",
    "A8": "keyboard",
    "A9": "credit",
    "A10": "copyright",
    "A11": "maker",
}
FAULTS = {
    "title-icon-missing": "A1",
    "icon-from-master": "A1",
    "app-menu-dead": "A2",
    "palette-no-about": "A4",
    "about-version-stale": "A5",
    "about-logo-missing": "A6",
    "about-raw-colours": "A7",
    "about-esc-dead": "A8",
    "about-credit-missing": "A9",
    "about-copyright-missing": "A10",
    "about-maker-missing": "A11",
}
# The reason a fault must fail its check with (a phrase of that check's message).
FAULT_REASONS = {
    "title-icon-missing": "nothing drawn",
    "icon-from-master": "nearer the full drawing",
}
BLANK_SPREAD = 8
MASTER_RENDER = 512
# app-menu-dead also fails A3 (no menu, so no About from it); FAULTS names the check each fault is aimed at.
ALSO_FAILS = {"app-menu-dead": ["A3"]}

ICONS = REPO / "assets/icons/hicolor"
THEMES = REPO / "assets/themes"
ABSENT = [0, 0, 0, 0]
MATCH_MEAN = 4.0
COLOUR_TOLERANCE = 3
DIM_AT_LEAST = 20
RADIUS = 10
RADIUS_TOLERANCE = 0.15
DIALOG_WIDTH = 360
HEADER = 44
SHOW_SECONDS = 2.0
HIDE_SECONDS = 1.0
ECHO_SECONDS = 5.0
SETTLE_SECONDS = 1.0
ECHO, ECHOED = "echo a87-$((40+47))", "a87-87"
LICENCE = "MIT OR Apache-2.0"
CREDIT = "Created by Marc Mironescu (@rustytensor)"
CREDIT_GAP = 16
COPYRIGHT = "© 2026 Servorra LLC"
MAKER = "From Servorra, the makers of Larra"

results = {}


def check(number, passed, why=""):
    if number in results and not results[number]:
        return  # a check seen in two windows keeps its first failure
    results[number] = passed
    if ONLY and number != ONLY:
        return
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def note(problems, number, why):
    problems.setdefault(number, []).append(why)


def not_reached(problems, numbers, why):
    """Checks a window could not get to fail, never pass by default."""
    for number in numbers:
        note(problems, number, f"not reached: {why}")


def wanted(number):
    return not ONLY or ONLY == number


# ---------------------------------------------------------------- windows


class ScaledWindow(SideWindow):
    """A SideWindow at another scale than 1 (the side tabs harness fixes 1)."""

    def __init__(
        self, scale, work, app, config, fault=None, extra_env=None, keep=False
    ):
        # SideWindow sets GPUI_X11_SCALE_FACTOR 1 and adds extra_env after it.
        self.extra_env = {**(extra_env or {}), "GPUI_X11_SCALE_FACTOR": f"{scale:g}"}
        self.config_file = None
        self.screen_size = None
        RealWindow.__init__(self, scale, work, app, config, fault, keep)


def config(theme, vertical=False):
    return {
        "theme": theme,
        "tab_style": "vertical" if vertical else "horizontal",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        "command_input": "editor",
    }


def with_window(scale, settings, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-about-"))
    try:
        env = {"SHELL": "/bin/bash"}
        if scale == 1:
            win = SideWindow(work, APP, settings, fault=FAULT, extra_env=env, keep=KEEP)
        else:
            win = ScaledWindow(
                scale, work, APP, settings, fault=FAULT, extra_env=env, keep=KEEP
            )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            step(win)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def wait_for(test, seconds):
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


# ---------------------------------------------------------------- the record


def all_controls(win):
    """The controls of the latest line of every screen (the main window's and any popover's)."""
    latest = {}
    for line in win.records():
        if line.get("record") == "screen":
            latest[line.get("screen")] = line
    return [c for line in latest.values() for c in line.get("controls", [])]


def control(win, test):
    return next((c for c in all_controls(win) if test(c)), None)


def menu_items(win):
    return [
        c
        for c in all_controls(win)
        if c.get("kind") == "menu-item" and c.get("group") == "app-menu"
    ]


def shown_box(win, name):
    box = win.landmark_box(name)
    return box if box and box != ABSENT else None


def landmark_text(win, name):
    line = win.landmark_lines(name).get(0) or {}
    return line.get("text")


def about_open(win):
    return shown_box(win, "about") is not None


def back_to_pane(win):
    """Whether typed keys reach the pane: the echo's output shows within ECHO_SECONDS."""
    before = win.text_count(ECHOED)
    win.type(ECHO)
    win.key("Return")
    return wait_for(lambda: win.text_count(ECHOED) > before, ECHO_SECONDS)


def open_menu(win):
    button = control(win, lambda c: c.get("label") == "Boltty menu")
    if button is None:
        raise Fail('no "Boltty menu" control')
    win.click_box(button["box"])
    if not wait_for(lambda: len(menu_items(win)) >= 2, SHOW_SECONDS):
        raise Fail(
            f"a click on the menu button shows no menu within {SHOW_SECONDS:g} s"
        )
    return button


def open_about_from_menu(win):
    open_menu(win)
    item = next((c for c in menu_items(win) if c.get("label") == "About Boltty"), None)
    if item is None:
        raise Fail('the menu has no "About Boltty"')
    win.click_box(item["box"])
    if not wait_for(lambda: about_open(win), SHOW_SECONDS):
        raise Fail(f"About Boltty shows no dialog within {SHOW_SECONDS:g} s")


def close_about(win):
    win.key("Escape")
    return wait_for(lambda: not about_open(win), HIDE_SECONDS)


# ---------------------------------------------------------------- pixels


def theme_colours(theme):
    return json.loads((THEMES / f"graphite-{theme}.json").read_text())["colors"]


def rgba(text):
    text = text.lstrip("#")
    values = [int(text[i : i + 2], 16) for i in range(0, len(text), 2)]
    return values + [255] * (4 - len(values))


def over(base, colour):
    """`colour` (RGBA) painted over the opaque `base` (RGB)."""
    alpha = colour[3] / 255
    return [round(b + (c - b) * alpha) for b, c in zip(base, colour[:3])]


def reference(size, background):
    """The bundled size x size icon over `background` (RGB), as an int array."""
    icon = Image.open(ICONS / f"{size}x{size}/apps/boltty.png").convert("RGBA")
    base = Image.new("RGBA", icon.size, tuple(background) + (255,))
    return np.asarray(Image.alpha_composite(base, icon).convert("RGB")).astype(int)


def master_reference(size, background):
    """The scalable master's full drawing at size x size (its 512 px render, scaled down) over `background`."""
    icon = Image.open(
        ICONS / f"{MASTER_RENDER}x{MASTER_RENDER}/apps/boltty.png"
    ).convert("RGBA")
    icon = icon.resize((size, size), Image.Resampling.LANCZOS)
    base = Image.new("RGBA", icon.size, tuple(int(v) for v in background) + (255,))
    return np.asarray(Image.alpha_composite(base, icon).convert("RGB")).astype(int)


def crop(image, box):
    x, y, w, h = box
    return image[y : y + h, x : x + w]


def mean_difference(a, b):
    if a.shape != b.shape:
        return None
    return float(np.abs(a - b).mean())


def colour_off(pixel, want):
    return max(abs(int(p) - int(w)) for p, w in zip(pixel, want))


def uncovered_area(image, box, scale, card, border):
    """The estimated device px area of the dialog's top-left corner the rounding leaves uncovered, through
    chrome_pixels.corner_area_radius on grey levels: the outside is the square's own corner pixel, and the corner's
    outermost pixels are the border's (the hairline A7 requires), so they are read against the border over the card
    and do not count as partly uncovered; card pixels within 3 count whole."""
    from chrome_pixels import corner_area_radius

    outside = float(image[box[1], box[0]].mean())
    fill, edge = float(np.mean(card)), float(np.mean(border))
    if abs(fill - outside) < 40:
        return None
    measured = corner_area_radius(
        image.astype(float), box, fill, outside, RADIUS * scale, edge=edge
    )
    return measured * measured * (1 - math.pi / 4)


# ---------------------------------------------------------------- the checks, window by window


def title_icon(win, scale, problems):
    s = scale
    button = control(win, lambda c: c.get("label") == "Boltty menu")
    want_button = [round(8 * s), round(6 * s), round(28 * s), round(28 * s)]
    if button is None or button.get("box") != want_button:
        got = button.get("box") if button else None
        note(
            problems,
            "A1",
            f"at scale {s:g} the menu button's box is {got}, want {want_button}",
        )
    box = shown_box(win, "title-icon")
    want = [round(14 * s), round(12 * s), round(16 * s), round(16 * s)]
    if box != want:
        note(problems, "A1", f"at scale {s:g} the title-icon box is {box}, want {want}")
        return
    bar = shown_box(win, "title-bar")
    left_of = [
        c
        for c in (win.screen("main-window") or {}).get("controls", [])
        if bar
        and c.get("box")
        and c["box"][1] < bar[1] + bar[3]
        and c["box"][0] < box[0]
        and c.get("label") != "Boltty menu"
    ]
    if left_of:
        note(problems, "A1", f"{left_of[0].get('label')!r} is left of the icon")
    image = win.shot("icon")
    background = image[round(20 * s), round(11 * s)]
    size = round(16 * s)
    shown = crop(image, box)
    spread = int((shown.reshape(-1, 3).max(0) - shown.reshape(-1, 3).min(0)).max())
    if spread <= BLANK_SPREAD:
        note(
            problems,
            "A1",
            f"at scale {s:g} nothing drawn in the icon box (every pixel within {spread} of one another)",
        )
        return
    diff = mean_difference(shown, reference(size, background))
    if diff is None or diff > MATCH_MEAN:
        full = mean_difference(shown, master_reference(size, background))
        why = f"at scale {s:g} the icon differs from the {size} px PNG by {diff} (at most {MATCH_MEAN:g})"
        if full is not None and diff is not None and full < diff:
            why += f"; it is nearer the full drawing (the {MASTER_RENDER} px PNG scaled, off by {full:.1f})"
        note(problems, "A1", why)


def logo(win, scale, theme, problems):
    s = scale
    about = shown_box(win, "about")
    box = shown_box(win, "about-logo")
    size = round(64 * s)
    if not box or box[2:] != [size, size]:
        note(
            problems,
            "A6",
            f"at scale {s:g} the about-logo box is {box}, want {size} x {size}",
        )
        return
    across = abs((box[0] + box[2] / 2) - (about[0] + about[2] / 2))
    if across > 1:
        note(problems, "A6", f"the logo's centre is {across:.1f} px off the dialog's")
    card = rgba(theme_colours(theme)["card"])[:3]
    diff = mean_difference(crop(win.shot("logo"), box), reference(size, card))
    if diff is None or diff > MATCH_MEAN:
        note(
            problems,
            "A6",
            f"at scale {s:g} the logo differs from the {size} px PNG by {diff} (at most {MATCH_MEAN:g})",
        )


def tokens(win, scale, theme, problems):
    s = scale
    about = shown_box(win, "about")
    width = round(DIALOG_WIDTH * s)
    if abs(about[2] - width) > 1:
        note(problems, "A7", f"the dialog is {about[2]} px wide, want {width}")
    for axis, size in ((0, win.pw), (1, win.ph)):
        off = abs(about[axis] + about[axis + 2] / 2 - size / 2)
        if off > 1:
            note(
                problems,
                "A7",
                f"the dialog is {off:.1f} px off centre {'across' if axis == 0 else 'down'}",
            )
    title = landmark_text(win, "about-title")
    if title != "About Boltty":
        note(problems, "A7", f"the about-title text is {title!r}")
    close = control(
        win,
        lambda c: (
            c.get("label") == "Close"
            and c.get("group") == "about"
            and c.get("kind") == "icon-button"
        ),
    )
    if close is None:
        note(problems, "A7", 'no "Close" icon-button in group "about"')
    else:
        x, y, w, h = close["box"]
        if abs(y + h / 2 - (about[1] + HEADER * s / 2)) > 1:
            note(
                problems,
                "A7",
                f"Close's centre is not {HEADER * s / 2:g} px below the dialog's top",
            )
        gap = about[0] + about[2] - (x + w)
        if not 0 <= gap <= 16 * s:
            note(
                problems,
                "A7",
                f"Close is {gap} px from the dialog's right edge (0 to {16 * s:g})",
            )
    colours = theme_colours(theme)
    card = rgba(colours["card"])[:3]
    border = over(card, rgba(colours["border"]))
    image = win.shot("tokens")
    middle = about[1] + about[3] // 2
    inside = image[middle, about[0] + round(3 * s)]
    edge = image[middle, about[0]]
    if colour_off(inside, card) > COLOUR_TOLERANCE:
        note(
            problems,
            "A7",
            f"in {theme} the dialog's inside is {list(inside)}, the card is {card}",
        )
    if colour_off(edge, border) > COLOUR_TOLERANCE:
        note(
            problems,
            "A7",
            f"in {theme} the dialog's edge is {list(edge)}, the border is {border}",
        )
    return image


def radius(win, scale, problems):
    about = shown_box(win, "about")
    colours = theme_colours("light")
    card = rgba(colours["card"])[:3]
    border = over(card, rgba(colours["border"]))
    r = RADIUS * scale
    want = r * r * (1 - math.pi / 4)
    area = uncovered_area(win.shot("corner"), about, scale, card, border)
    if area is None or abs(area - want) > RADIUS_TOLERANCE * want:
        note(
            problems,
            "A7",
            f"the corner leaves {area} px uncovered, a {RADIUS} px radius leaves {want:.1f} (within "
            f"{RADIUS_TOLERANCE:.0%})",
        )


def dimming(win, problems):
    s = win.scale
    point = (round(win.ph - 30 * s), round(30 * s))
    plain = win.shot("plain")[point]
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+comma")
    if not wait_for(lambda: shown_box(win, "settings-panel") is not None, SHOW_SECONDS):
        note(problems, "A7", "Ctrl+, did not open Settings")
        return
    time.sleep(0.5)
    settings = win.shot("settings")[point]
    win.key("Escape")
    wait_for(lambda: shown_box(win, "settings-panel") is None, SHOW_SECONDS)
    win.away()
    open_about_from_palette(win)
    time.sleep(0.5)
    about = win.shot("about")[point]
    close_about(win)
    if colour_off(about, settings) > COLOUR_TOLERANCE:
        note(
            problems,
            "A7",
            f"behind About the window is {list(about)}, behind Settings {list(settings)}",
        )
    if colour_off(about, plain) < DIM_AT_LEAST:
        note(
            problems,
            "A7",
            f"About does not dim the window ({list(about)} against {list(plain)})",
        )


def open_about_from_palette(win):
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+p")
    time.sleep(0.5)
    win.type("about")
    time.sleep(0.5)
    rows = sorted(
        (
            c
            for c in all_controls(win)
            if c.get("kind") == "palette-row" and c.get("group") == "palette-rows"
        ),
        key=lambda c: c["box"][1],
    )
    first = rows[0].get("label") if rows else None
    if first != "About Boltty":
        win.key("Escape")
        raise Fail(f'the first palette row for "about" is {first!r}')
    win.key("Return")
    if not wait_for(lambda: about_open(win), SHOW_SECONDS):
        raise Fail(f"Return on About Boltty shows no dialog within {SHOW_SECONDS:g} s")


def credit(win, scale, problems):
    """A9: the credit line, exact, inside the dialog and directly under the version."""
    s = scale
    text = landmark_text(win, "about-credit")
    if text != CREDIT:
        note(problems, "A9", f"about-credit is {text!r}, want {CREDIT!r}")
    about = shown_box(win, "about")
    version = shown_box(win, "about-version")
    box = shown_box(win, "about-credit")
    if not box:
        note(problems, "A9", "no about-credit landmark box")
        return
    if about and not (
        about[0] <= box[0]
        and about[1] <= box[1]
        and box[0] + box[2] <= about[0] + about[2]
        and box[1] + box[3] <= about[1] + about[3]
    ):
        note(problems, "A9", f"the credit {box} is not inside the dialog {about}")
    if not version:
        note(problems, "A9", "no about-version landmark box to place the credit under")
        return
    below = version[1] + version[3]
    gap = box[1] - below
    if not 0 <= gap <= CREDIT_GAP * s:
        note(
            problems,
            "A9",
            f"the credit's top is {gap} px below the version's bottom (0 to {CREDIT_GAP * s:g})",
        )
    for other in ("about-name", "about-licence", "about-title"):
        top = (shown_box(win, other) or [0, -1])[1]
        if below <= top < box[1]:
            note(problems, "A9", f"{other} starts between the version and the credit")


def copyright_line(win, scale, problems):
    """A10: the copyright line, exact, inside the dialog and on its own line directly under the credit."""
    s = scale
    text = landmark_text(win, "about-copyright")
    if text != COPYRIGHT:
        note(problems, "A10", f"about-copyright is {text!r}, want {COPYRIGHT!r}")
    about = shown_box(win, "about")
    credit_box = shown_box(win, "about-credit")
    box = shown_box(win, "about-copyright")
    if not box:
        note(problems, "A10", "no about-copyright landmark box")
        return
    if about and not (
        about[0] <= box[0]
        and about[1] <= box[1]
        and box[0] + box[2] <= about[0] + about[2]
        and box[1] + box[3] <= about[1] + about[3]
    ):
        note(problems, "A10", f"the copyright line {box} is not inside the dialog {about}")
    if not credit_box:
        note(problems, "A10", "no about-credit landmark box to place the copyright line under")
        return
    below = credit_box[1] + credit_box[3]
    gap = box[1] - below
    if not 0 <= gap <= CREDIT_GAP * s:
        note(
            problems,
            "A10",
            f"the copyright line's top is {gap} px below the credit's bottom (0 to {CREDIT_GAP * s:g})",
        )
    for other in ("about-name", "about-version", "about-licence", "about-title"):
        top = (shown_box(win, other) or [0, -1])[1]
        if below <= top < box[1]:
            note(problems, "A10", f"{other} starts between the credit and the copyright line")


def maker_line(win, scale, problems):
    """A11: the line on what else the company makes, exact, inside the dialog, directly under the copyright line."""
    text = landmark_text(win, "about-maker")
    if text != MAKER:
        note(problems, "A11", f"about-maker is {text!r}, want {MAKER!r}")
    about, above, box = (shown_box(win, name) for name in ("about", "about-copyright", "about-maker"))
    if not (about and box):
        note(problems, "A11", "no about-maker landmark box")
        return
    if box[0] < about[0] or box[0] + box[2] > about[0] + about[2] or box[1] + box[3] > about[1] + about[3]:
        note(problems, "A11", f"the line {box} is not inside the dialog {about}")
    # The planted fault of A10 takes the line above away.
    gap = box[1] - above[1] - above[3] if above else 0
    if not 0 <= gap <= CREDIT_GAP * scale:
        note(problems, "A11", f"its top is {gap} px below the copyright line's bottom (0 to {CREDIT_GAP * scale:g})")


def version_wanted():
    said = subprocess.run(
        [str(APP), "--version"], capture_output=True, text=True, check=False
    ).stdout
    built = said.split()[-1] if said.split() else ""
    cargo = re.search(
        r'^version\s*=\s*"([^"]+)"', (REPO / "Cargo.toml").read_text(), re.MULTILINE
    )
    return built, cargo.group(1) if cargo else None


def dark_window(problems):
    def step(win):
        title_icon(win, 1, problems)
        # A2: the menu button and its menu.
        try:
            button = control(win, lambda c: c.get("label") == "Boltty menu")
            icon = shown_box(win, "title-icon")
            if button is None:
                raise Fail('no "Boltty menu" control')
            if (
                button.get("kind") != "icon-button"
                or button.get("group") != "app-menu-button"
            ):
                note(
                    problems,
                    "A2",
                    f"the menu button is kind {button.get('kind')!r}, group {button.get('group')!r}",
                )
            hit = button.get("hit") or button.get("box")
            if hit[2] < 24 or hit[3] < 24:
                note(problems, "A2", f"the menu button's hit box {hit} is under 24 px")
            if icon and not (
                hit[0] <= icon[0]
                and hit[1] <= icon[1]
                and hit[0] + hit[2] >= icon[0] + icon[2]
                and hit[1] + hit[3] >= icon[1] + icon[3]
            ):
                note(
                    problems, "A2", f"the hit box {hit} does not cover the icon {icon}"
                )
            open_menu(win)
            labels = [
                c.get("label")
                for c in sorted(menu_items(win), key=lambda c: c["box"][1])
            ]
            if labels != ["Settings", "About Boltty"]:
                note(problems, "A2", f"the menu holds {labels}")
            win.key("Escape")
            if not wait_for(lambda: not menu_items(win), HIDE_SECONDS):
                note(problems, "A2", "Escape does not close the menu")
            elif not back_to_pane(win):
                note(problems, "A2", "after Escape the keyboard is not the pane's")
            open_menu(win)
            item = next(
                (c for c in menu_items(win) if c.get("label") == "Settings"), None
            )
            if item:
                win.click_box(item["box"])
                if not wait_for(
                    lambda: shown_box(win, "settings-panel") is not None, SHOW_SECONDS
                ):
                    note(problems, "A2", "Settings in the menu does not open Settings")
                win.key("Escape")
                wait_for(lambda: shown_box(win, "settings-panel") is None, SHOW_SECONDS)
            win.away()
        except Fail as error:
            note(problems, "A2", str(error))
        # A3, then A5, A9, A6, A7 (dark) and A8 on the dialog it opens.
        try:
            open_about_from_menu(win)
            if menu_items(win):
                note(problems, "A3", "the menu is still listed with About open")
        except Fail as error:
            note(problems, "A3", str(error))
            not_reached(
                problems,
                ("A5", "A6", "A7", "A8", "A9", "A10", "A11"),
                "no About dialog from the menu",
            )
            return
        built, cargo = version_wanted()
        if built != cargo:
            note(
                problems,
                "A5",
                f"the binary says {built!r}, Cargo.toml {cargo!r}: not built from this tree",
            )
        for name, want in (
            ("about-name", "Boltty"),
            ("about-version", f"Version {built}"),
            ("about-licence", LICENCE),
        ):
            text = landmark_text(win, name)
            if text != want:
                note(problems, "A5", f"{name} is {text!r}, want {want!r}")
        credit(win, 1, problems)
        copyright_line(win, 1, problems)
        maker_line(win, 1, problems)
        logo(win, 1, "dark", problems)
        tokens(win, 1, "dark", problems)
        if not close_about(win):
            note(
                problems, "A8", f"Escape does not close About within {HIDE_SECONDS:g} s"
            )
        elif not back_to_pane(win):
            note(problems, "A8", "after Escape the keyboard is not the pane's")

    with_window(1, config("dark"), step)


def light_window(problems):
    def step(win):
        title_icon(win, 1, problems)
        try:
            open_about_from_palette(win)
        except Fail as error:
            note(problems, "A4", str(error))
            not_reached(problems, ("A7",), "no About dialog from the palette (light)")
            return
        tokens(win, 1, "light", problems)
        close_about(win)
        win.away()
        try:
            dimming(win, problems)
        except Fail as error:
            note(problems, "A7", f"the dimming: {error}")

    with_window(1, config("light", vertical=True), step)


def big_window(problems):
    def step(win):
        title_icon(win, 2, problems)
        try:
            open_about_from_palette(win)
        except Fail as error:
            note(problems, "A6", f"at scale 2: {error}")
            not_reached(problems, ("A7",), "no About dialog at scale 2")
            return
        logo(win, 2, "light", problems)
        radius(win, 2, problems)

    with_window(2, config("light"), step)


def main():
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(
            f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}",
            file=sys.stderr,
        )
        return 2
    problems = {}
    windows = [
        (("A1", "A2", "A3", "A5", "A6", "A7", "A8", "A9", "A10", "A11"), dark_window),
        (("A1", "A4", "A7"), light_window),
        (("A1", "A6", "A7"), big_window),
    ]
    ran = set()
    for numbers, run in windows:
        if ONLY and ONLY not in numbers:
            continue
        ran.update(numbers)
        try:
            run(problems)
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            for number in numbers:
                note(problems, number, f"stopped: {error!r}")
    for number in NAMES:
        if number in ran and wanted(number):
            found = problems.get(number, [])
            check(number, not found, "; ".join(found))
    passed = all(results.get(n) for n in NAMES if wanted(n))
    print("PASS" if passed else "FAIL")
    reason = FAULT_REASONS.get(FAULT)
    aimed = FAULTS.get(FAULT)
    if reason and wanted(aimed):
        found = problems.get(aimed, [])
        if not any(reason in why for why in found):
            print(
                f"WRONG-REASON fault {FAULT}: {aimed} did not fail with {reason!r} ({'; '.join(found) or 'it passed'})"
            )
            return 3
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
