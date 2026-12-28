#!/usr/bin/env python3
"""Expected values for G3's floating screens, in device pixels, from the rulebook and the font files only.

Usage: python3 scripts/floating/expected_floating.py --scale S --theme graphite-dark > expected-floating-S-graphite-dark.json

It extends window-chrome/expected.py (the chrome, controls, cap heights and colours) with the popover rows, the
popover edge and its shadow profile. Nothing here reads the program under test.

The shadow: a box shadow `0 12 32` in black at 35 %. CSS defines the blur radius as twice the standard deviation, so
sigma is 16 logical px. A Gaussian blur of a sharp rectangle is separable: the share of the shadow at a point is the
product of the horizontal and the vertical shares, each a difference of two normal distribution functions at the
shadow rectangle's edges. The expected grey at a point is the background under the popover times (1 - 0.35 x share).
"""

import argparse
import json
import math
import sys
from pathlib import Path

SCRIPT_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPT_DIR.parent / "window-chrome"))
import expected as chrome  # noqa: E402

# The command palette's commands, in its list's order (boltty_state::command_palette, `commands` and
# `SHORTCUT_COMMANDS`): the window's own commands, then every other action with a shortcut (Marc, Y34: the palette lists
# every action that has a shortcut), the agent ones flagged because Post-AI mode leaves them out; then a "Go to" entry
# for each tab but the active one. The worktree commands stand between Search history and About Boltty, as the
# worktree tab mockup names them. The names and their order are docs/shortcuts.md's table (Command palette).
PALETTE_OWN_COMMANDS = (
    "New tab",
    "Split right",
    "Split down",
    "Close pane",
    "Show or hide the tools panel",
)
PALETTE_SETTINGS = "Settings"
# Right after Settings: the pages and servers, the history panel's entry (it names Ctrl+R, the input's own key) and the
# About dialog.
PALETTE_AFTER_SETTINGS = (
    ("Accounts & models\u2026", True),
    ("Servers\u2026", False),
    ("Compact the conversation", True),
    ("Search history", False),
    ("New worktree tab", False),
    ("Start an agent in a new worktree", True),
    ("Worktrees", False),
    ("Connect to host\u2026", False),
    ("About Boltty", False),
)
PALETTE_SHORTCUT_COMMANDS = (
    ("Next session", False),
    ("Rename tab", False),
    ("Move tab up", False),
    ("Move tab down", False),
    ("New window", False),
    # Grouping per project (Marc 2026-11-27, R3): the user switches between projects.
    ("Switch project", False),
    ("Pane to the left", False),
    ("Pane to the right", False),
    ("Pane above", False),
    ("Pane below", False),
    ("Copy", False),
    ("Paste", False),
    ("Copy mode", False),
    ("Find", False),
    ("Open file", False),
    ("Compose", False),
    ("Larger text", False),
    ("Smaller text", False),
    ("Reset zoom", False),
    ("Block cards", False),
    ("Window controls", False),
    ("Start an agent", True),
    # AI help's two commands (AI help: Ask on Ctrl+Shift+K and the panel on Ctrl+Shift+H, Marc 2026-11-27,
    # Y52 to Y63); Post-AI mode shows none of AI help, so they are flagged like the agent ones.
    ("Ask for a command", True),
    ("Help panel", True),
    # Follows the Help panel wherever that is listed.
    ("Open in its own window", True),
    ("Side shell", False),
    ("Pane agent access", True),
    ("Stop agents", True),
    # No shortcut: it follows Stop agents, the command it undoes.
    ("Resume agents", True),
    ("Pane Classic mode", False),
    ("Move project up", False),
    ("Move project down", False),
)
# A local window's: its session server, then the windows of that server (one window, so no other to move a tab to).
PALETTE_LOCAL_COMMANDS = (
    "Restart session server",
    "Reset session server\u2026",
    "Update the session server",
    "Stop session server",
    "Move tab to new window",
    "Merge all windows into this one",
    "Reopen closed window\u2026",
)
# The most rows the palette shows at once (crates/boltty/src/tokens.rs, PALETTE_VISIBLE_ROWS).
PALETTE_VISIBLE_ROWS = 10


def palette_commands(other_tabs=(), side_tabs=False, post_ai=False):
    """The palette's full list for a window whose inactive tabs are titled `other_tabs`."""
    switch = "Switch to top tabs" if side_tabs else "Switch to side tabs"
    after, shortcuts = (
        [label for label, agent in group if not (agent and post_ai)]
        for group in (PALETTE_AFTER_SETTINGS, PALETTE_SHORTCUT_COMMANDS)
    )
    return (
        list(PALETTE_OWN_COMMANDS)
        + [switch, PALETTE_SETTINGS, *after]
        + shortcuts
        + list(PALETTE_LOCAL_COMMANDS)
        + [f"Go to {title}" for title in other_tabs]
    )


SHADOW_SAMPLE_STEP_DEVICE_PX = 2
SHADOW_TOLERANCE_LEVELS = 3  # the same as the colour tolerance of the chrome gates


def normal_cdf(value):
    return 0.5 * (1 + math.erf(value / math.sqrt(2)))


def shadow_share(position, low, high, sigma):
    """The share of a Gaussian-blurred segment [low, high] that reaches `position`, on one axis."""
    return normal_cdf((position - low) / sigma) - normal_cdf((position - high) / sigma)


def shadow_alpha(point, box, shadow, scale):
    """The black the shadow lays over `point` (device px) for a popover with `box` [x, y, w, h] (device px)."""
    sigma = shadow["blur"] / 2 * scale
    x0, y0 = box[0], box[1] + shadow["offset_y"] * scale
    x1, y1 = box[0] + box[2], y0 + box[3]
    horizontal = shadow_share(point[0], x0, x1, sigma)
    vertical = shadow_share(point[1], y0, y1, sigma)
    return shadow["black_alpha"] * horizontal * vertical


def shadow_profile(box, background_grey, shadow, scale):
    """Expected greys at the pixels below the popover's bottom edge, along its middle column."""
    middle = box[0] + box[2] // 2
    reach = int(shadow["offset_y"] * scale + 3 * shadow["blur"] / 2 * scale)
    profile = []
    for below in range(0, reach, SHADOW_SAMPLE_STEP_DEVICE_PX):
        y = box[1] + box[3] + below
        alpha = shadow_alpha((middle + 0.5, y + 0.5), box, shadow, scale)
        profile.append(
            {"below_device_px": below, "grey": background_grey * (1 - alpha)}
        )
    return profile


def floating_values(tokens, scale):
    edge = tokens["tolerance"]["edge_px"]
    result = {}
    for name, entry in tokens["floating"].items():
        if "px" in entry:
            result[name] = chrome.measure(entry["px"], scale, edge, entry["src"])
        else:
            result[name] = {
                "device": entry["device_px"],
                "tolerance_px": 0,
                "tolerance_src": "a border is exactly one whole device pixel (rulebook:160-161)",
                "src": entry["src"],
            }
    return result


def build(scale, theme):
    tokens = chrome.load_tokens()
    values = chrome.build(scale, theme)
    values["floating"] = floating_values(tokens, scale)
    shadow = tokens["shadows"]["popover"]
    values["popover_shadow"] = {
        "offset_y": shadow["offset_y"],
        "blur": shadow["blur"],
        "sigma_logical": shadow["blur"] / 2,
        "black_alpha": shadow["black_alpha"],
        "tolerance_levels": SHADOW_TOLERANCE_LEVELS,
        "model": "Gaussian of a sharp rectangle, separable; see this file's docstring",
        "src": shadow["src"],
    }
    return values


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--scale", type=float, required=True)
    parser.add_argument(
        "--theme", required=True, choices=sorted(chrome.load_tokens()["themes"])
    )
    arguments = parser.parse_args()
    if arguments.scale <= 0:
        sys.exit("expected_floating.py: --scale must be greater than zero")
    json.dump(build(arguments.scale, arguments.theme), sys.stdout, indent=2)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
