#!/usr/bin/env python3
"""Gate: the chosen button of a switcher stands out from its switcher, in light themes too.

Usage: gate_chosen_button.py [--app PATH] [--only CBn] [--keep]

Each check opens a window (SideWindow, Xvfb, scale 1, no animations) in one theme and reads the pixels of the chosen
buttons (control record: kind segment, checked true): those of the main window (the tools panel's switcher at least),
those in view on Settings > General, and one of a row there that is greyed out ("On the same side", which has no say
while the side tabs and the tools panel are on different sides).

Expected, worked out from the themes' colours before the run. In a light theme the fill is the lighter of the theme's
background and card (0.2126 R + 0.7152 G + 0.0722 B) and the outermost device pixel is the theme's border colour over
it. In a dark theme there is no edge, and the fill is muted, 12 % of the way to foreground.
  CB1 graphite-light    fill 255 255 255 (background; card is 243), edge 232 232 232 (black at 23/255 over the fill)
  CB2 paper-light       fill 255 250 240 (card; background is 250 244 232), edge 216 203 180
  CB3 catppuccin-latte  fill 239 241 245 (background; card is 230 233 239), edge 188 192 204
  CB4 graphite-dark     fill 67 67 67, edge 67 67 67 (none)
In each: from the middle of all four sides inward, one pixel of the edge and then the fill, each channel within 2; and
in a light theme the fill is lighter than the switcher beside it. The greyed-out pair is the same drawing at half
strength over its switcher: (colour + switcher) / 2, the switcher read inside the button beside it.

A build from before the rule (2.7.1) is the proof that this check can fail: CB1, CB2 and CB3 fail there (no edge, and in
CB1 and CB3 the card's colour as the fill), CB4 passes.

Prints one "PASS CBn name" or "FAIL CBn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import sys
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "settings"))
import rows_kit as kit
from chrome_harness import Fail, until

TOLERANCE = 2
DISABLED_STRENGTH = 0.5
BODY_MARGIN = 4
# theme: (its mode, the chosen button's fill, its outermost pixel)
THEMES = {
    "graphite-light": ("light", (255, 255, 255), (232, 232, 232)),
    "paper-light": ("light", (255, 250, 240), (216, 203, 180)),
    "catppuccin-latte": ("light", (239, 241, 245), (188, 192, 204)),
    "graphite-dark": ("dark", (67, 67, 67), (67, 67, 67)),
}
NAMES = {f"CB{place}": theme for place, theme in enumerate(THEMES, 1)}


def lightness(colour):
    return 0.2126 * colour[0] + 0.7152 * colour[1] + 0.0722 * colour[2]


def near(got, want):
    return all(abs(g - w) <= TOLERANCE for g, w in zip(got, want, strict=True))


def shown(colour):
    return " ".join(f"{value:.0f}" for value in colour)


def pixel(image, x, y):
    return tuple(int(value) for value in image[y, x][:3])


def common_colour(image, box):
    """The commonest colour well inside a box: its fill, whatever its label."""
    x, y, w, h = (round(v) for v in box)
    inner = image[y + 3 : y + h - 3, x + 3 : x + w - 3, :3].reshape(-1, 3)
    colours, counts = np.unique(inner, axis=0, return_counts=True)
    return tuple(int(value) for value in colours[counts.argmax()])


def segments(controls):
    return [c for c in controls if c["kind"] == "segment" and c.get("visible", True)]


def judge(image, controls, chosen, theme):
    """What is wrong with the drawing of the segment `chosen`; the switcher's own colour is read beside it."""
    mode, fill, edge = THEMES[theme]
    what = f"{chosen.get('group')} {chosen['label']!r}{'' if chosen['enabled'] else ' (greyed out)'}"
    beside = next(
        (c for c in segments(controls) if c.get("group") == chosen.get("group") and not c.get("checked")),
        None,
    )
    if beside is None:
        return [f"{what}: no unchosen button in view beside it"]
    switcher = common_colour(image, beside["box"])
    if not chosen["enabled"]:
        fill, edge = (
            tuple(s + (value - s) * DISABLED_STRENGTH for value, s in zip(colour, switcher, strict=True))
            for colour in (fill, edge)
        )
    wrong = []
    got = common_colour(image, chosen["box"])
    if not near(got, fill):
        wrong.append(f"{what}: fill {shown(got)}, want {shown(fill)}")
    if mode == "light" and lightness(got) <= lightness(switcher):
        wrong.append(f"{what}: fill {shown(got)} is not lighter than its switcher {shown(switcher)}")
    x, y, w, h = (round(v) for v in chosen["box"])
    middle_x, middle_y = x + w // 2, y + h // 2
    sides = {
        "left": ((x, middle_y), (x + 1, middle_y)),
        "right": ((x + w - 1, middle_y), (x + w - 2, middle_y)),
        "top": ((middle_x, y), (middle_x, y + 1)),
        "bottom": ((middle_x, y + h - 1), (middle_x, y + h - 2)),
    }
    for side, points in sides.items():
        pixels = [pixel(image, *point) for point in points]
        if not (near(pixels[0], edge) and near(pixels[1], fill)):
            seen = " then ".join(shown(p) for p in pixels)
            wrong.append(f"{what}: {side} side {seen}, want {shown(edge)} then {shown(fill)}")
    return wrong


def judge_all(win, name, controls, chosen, theme):
    win.away()
    image = np.asarray(win.shot(name))
    return [problem for one in chosen for problem in judge(image, controls, one, theme)]


def chosen_in(controls, enabled):
    return [c for c in segments(controls) if c.get("checked") and c["enabled"] == enabled]


def on_page(win, enabled):
    """The chosen buttons lying wholly between Settings' title bar and its footer, clear of both."""
    header, footer = (win.landmark_box(name) for name in ("settings-header", "settings-footer"))
    return [
        c
        for c in chosen_in(kit.ui.controls(win), enabled)
        if c["box"][1] >= header[1] + header[3] + BODY_MARGIN and c["box"][1] + c["box"][3] <= footer[1] - BODY_MARGIN
    ]


def theme_check(gate, theme):
    mode = THEMES[theme][0]
    config = {"theme": mode, f"theme_{mode}": theme, "tools_panel": "on"}

    def check():
        wrong = []
        with gate.window(config) as win:
            controls = (win.screen("main-window") or {}).get("controls", [])
            chosen = chosen_in(controls, True)
            if not any(c.get("group") == "tools" for c in chosen):
                raise Fail(f"no chosen tool in the tools panel; groups: {sorted({str(c.get('group')) for c in chosen})}")
            wrong += judge_all(win, "main", controls, chosen, theme)

            kit.open_page(win, "General")
            chosen = until(lambda: on_page(win, True), "a chosen button on General", 3)
            controls = kit.ui.controls(win)
            wrong += judge_all(win, "general", controls, chosen[:1], theme)

            chosen = kit.ui.scroll_to(win, lambda: on_page(win, False))
            controls = kit.ui.controls(win)
            wrong += judge_all(win, "greyed-out", controls, chosen[:1], theme)
        return wrong

    return check


def main():
    gate = kit.Gate(NAMES, {})
    return gate.run({number: theme_check(gate, theme) for number, theme in NAMES.items()})


if __name__ == "__main__":
    sys.exit(main())
