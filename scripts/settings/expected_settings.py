#!/usr/bin/env python3
"""Expected values for G4's Settings window, in device pixels, from the rulebook, the mockup and the font files only.

Usage: python3 scripts/settings/expected_settings.py --scale S --theme graphite-dark > expected-settings-S.json

It extends floating/expected_floating.py (itself window-chrome/expected.py) with the Settings window's sizes (the
`settings` section of rulebook-tokens.json: the panel and its scrim, the section list, the title bar, the rows and
their groups, the footer) and with where the measured text's ink starts, worked out from the Inter files' own
metrics: a line box puts a glyph's top (ascender minus the glyph's top) below the box's top, and a glyph's ink starts
its left side bearing in. Nothing here reads the program under test.
"""

import argparse
import json
import sys
from pathlib import Path

from fontTools.ttLib import TTFont

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR.parent / "window-chrome"))
sys.path.insert(0, str(SCRIPT_DIR.parent / "floating"))
import expected as chrome
import expected_floating


def glyph_offsets(weight, char, px):
    """(left side bearing, distance from the font's ascender down to the glyph's top) of a glyph, in px."""
    font = TTFont(str(chrome.FONT_FILES[weight]))
    glyf = font["glyf"]
    glyph = glyf[font.getBestCmap()[ord(char)]]
    glyph.recalcBounds(glyf)
    em = font["head"].unitsPerEm
    return glyph.xMin * px / em, (font["hhea"].ascent - glyph.yMax) * px / em


def settings_values(tokens, scale):
    edge = tokens["tolerance"]["edge_px"]
    values = {}
    for name, entry in tokens["settings"].items():
        if "px" in entry:
            values[name] = chrome.measure(entry["px"], scale, edge, entry["src"])
        else:
            values[name] = {"value": entry["value"], "src": entry["src"]}
    return values


def offsets(tokens, scale):
    """Where the measured ink starts, in device px, each from the edge its rule names.

    The checks measure on the Appearance page: its first row is "Tools panel" (a T), its group labels "Panels" and
    "Theme" (a P and a T, both flat-topped capitals at the cap height); the title is measured on the Terminal page (a T);
    the footer's text starts with "C" and the section list's heading with "S"."""
    settings = tokens["settings"]
    title = tokens["text"]["text_title"]
    footer = tokens["text"]["text_ui"]
    heading_weight = settings["heading_weight"]["value"]
    heading_px = settings["nav_heading_size"]["px"] * scale
    label_weight = settings["group_label_weight"]["value"]
    label_px = settings["group_label_size"]["px"] * scale
    title_bearing, title_drop = glyph_offsets(title["weight"], "T", title["px"] * scale)
    _, label_drop = glyph_offsets(label_weight, "L", label_px)
    _, label_t_drop = glyph_offsets(label_weight, "T", label_px)
    page_bearing, _ = glyph_offsets(
        heading_weight, "T", settings["title_size"]["px"] * scale
    )
    footer_bearing, _ = glyph_offsets(footer["weight"], "C", footer["px"] * scale)
    heading_bearing, heading_drop = glyph_offsets(heading_weight, "S", heading_px)

    def px(name):
        return settings[name]["px"] * scale

    return {
        "row_title_x": {
            "device": px("padding_side") + title_bearing,
            "rule": "from the page column's left: 28 x scale + the left side bearing of T (Inter Medium, 12.5 px)",
        },
        "row_title_y": {
            "device": px("row_padding_y") + title_drop,
            "rule": "from the row's top: 14 x scale + (ascender - top of T) at 12.5 px",
        },
        "group_label_first": {
            "device": px("padding_top") + label_drop,
            "rule": "from the title bar's bottom: 8 x scale (0 above the first label) + (ascender - top of L), "
            "Inter Medium 12 px",
        },
        "group_label_above": {
            "device": px("group_gap") + label_t_drop,
            "rule": "from the bottom of the row above: 20 x scale + (ascender - top of T), Inter Medium 12 px",
        },
        "group_label_under": {
            "device": px("group_label_gap"),
            "rule": "from the label's line box to the next row's top: 4 x scale",
        },
        "group_label_cap": {
            "device": chrome.cap_height_px(
                label_weight, settings["group_label_size"]["px"]
            )
            * scale,
            "rule": "the cap height of Inter Medium at 12 px",
        },
        "title_x": {
            "device": px("title_inset") + page_bearing,
            "rule": "from the page column's left: 28 x scale + the left side bearing of T (Inter SemiBold, 16 px)",
        },
        "title_centre": {
            "device": px("header_height") / 2,
            "rule": "from the title bar's top: the middle of its 44 x scale, where the cap's middle sits",
        },
        "footer_text_x": {
            "device": px("footer_inset") + footer_bearing,
            "rule": "from the page column's left: 28 x scale + the left side bearing of C (Inter Regular, 12 px)",
        },
        "nav_heading_y": {
            "device": px("nav_padding_y") + heading_drop,
            "rule": "from the section list's top: 16 x scale + (ascender - top of S), Inter SemiBold 16 px",
        },
        "nav_heading_x": {
            "device": px("nav_padding_x") + px("nav_heading_inset") + heading_bearing,
            "rule": "from the section list's left: (8 + 8) x scale + the left side bearing of S",
        },
        "nav_padding_x": {
            "device": px("nav_padding_x"),
            "rule": "from the section list's left to the open page's item: 8 x scale",
        },
        "nav_item_pitch": {
            "device": px("nav_item_height") + px("nav_gap"),
            "rule": "from one item's top to the next one's: (32 + 2) x scale",
        },
        "scrim_share": {
            "value": 1 - settings["scrim_black_alpha"]["value"],
            "rule": "what is left of a colour under black at 45 %: each channel x 0.55",
        },
    }


def build(scale, theme):
    tokens = chrome.load_tokens()
    values = expected_floating.build(
        scale, theme
    )  # the chrome's values and the floating shadow, the panel's too
    values["settings"] = settings_values(tokens, scale)
    values["settings_offsets"] = offsets(tokens, scale)
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--scale", type=float, required=True)
    parser.add_argument("--theme", default="graphite-dark")
    arguments = parser.parse_args()
    json.dump(build(arguments.scale, arguments.theme), sys.stdout, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
