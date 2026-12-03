#!/usr/bin/env python3
"""The fixture themes of gate_omarchy_theme.py and the window colours Boltty must make of them (docs/themes.md).

Run it to write fake-a.toml, fake-b.toml, fake-light.toml, fake-legacy.toml and fake-bad.toml into a folder (the first
argument) and to print the expected window tokens and terminal colours of each. The numbers follow from the mapping and
from Omarchy's own rules for missing keys, not from any build of Boltty.
"""

import sys
from pathlib import Path

ACCENTS = ("red", "green", "yellow", "blue", "magenta", "cyan")


def theme(mode, surfaces, text, marks, colours, bright):
    keys = ("background", "dark_background", "darker_background", "lighter_background")
    values = {"mode": mode, **dict(zip(keys, surfaces, strict=True))}
    keys = ("foreground", "dark_foreground", "light_foreground", "bright_foreground")
    values.update(zip(keys, text, strict=True))
    values.update(zip(("accent", "selection", "muted"), marks, strict=True))
    values.update(zip(ACCENTS + ("orange", "brown"), colours, strict=True))
    values.update(zip((f"bright_{name}" for name in ACCENTS), bright, strict=True))
    return values


FIXTURES = {
    "fake-a": theme(
        "dark",
        ("#101820", "#0c1218", "#080c10", "#1c2630"),
        ("#d0d8e0", "#607080", "#b0bcc8", "#f0f4f8"),
        ("#40c0e0", "#2a3c50", "#506070"),
        ("#e06070", "#60c080", "#e0c060", "#6090e0", "#b080e0", "#50c0c0", "#e09050", "#806040"),
        ("#f08090", "#80e0a0", "#f0e080", "#80b0f0", "#d0a0f0", "#70e0e0"),
    ),
    "fake-b": theme(
        "dark",
        ("#201008", "#180c06", "#100804", "#302018"),
        ("#e8dcd0", "#807060", "#c8b8a8", "#fff6ee"),
        ("#e0a040", "#503c2a", "#706050"),
        ("#d05040", "#90b040", "#d0a030", "#5080b0", "#b06090", "#40a090", "#d07030", "#705030"),
        ("#e87060", "#b0d060", "#f0c050", "#70a0d0", "#d080b0", "#60c0b0"),
    ),
    "fake-light": theme(
        "light",
        ("#f4f0e8", "#e8e4dc", "#dcd8d0", "#ece8e0"),
        ("#403830", "#908880", "#585048", "#201810"),
        ("#2060c0", "#d0ccc4", "#b0aca4"),
        ("#b02030", "#307030", "#906000", "#2050a0", "#803080", "#106868", "#a04810", "#604020"),
        ("#c03040", "#408040", "#a07010", "#3060b0", "#904090", "#207878"),
    ),
}


# A theme of the older kind: no mode, no semantic names, the sixteen colours by number. color0 and color7 differ from
# the background and foreground on purpose: Omarchy puts those two in their place.
LEGACY = {
    "background": "#1a1a20",
    "foreground": "#c8c8d0",
    "accent": "#4070d0",
    **{
        f"color{place}": colour
        for place, colour in enumerate(
            (
                *("#000000", "#c04048", "#48a060", "#c0a048", "#4870c0", "#a060c0", "#48a0a0", "#ffffff"),
                *("#585868", "#e06068", "#68c080", "#e0c068", "#6890e0", "#c080e0", "#68c0c0", "#f0f0f8"),
            )
        )
    },
}


def legacy_resolved():
    """What Omarchy's own cascade (omarchy-theme-color) makes of LEGACY."""
    colour = LEGACY.__getitem__
    ground, text = colour("background"), colour("foreground")
    return theme(
        "dark",
        (ground, mix(ground, "#000000", 25), mix(ground, "#000000", 50), ground),
        (text, colour("color8"), text, colour("color15")),
        (colour("accent"), colour("color8"), colour("color8")),
        tuple(colour(f"color{place}") for place in (1, 2, 3, 4, 5, 6, 3)) + (mix(colour("color3"), "#000000", 50),),
        tuple(colour(f"color{place}") for place in (9, 10, 11, 12, 13, 14)),
    )


# A theme with faults: fake-a with a red that is no colour, no yellow at all, and no accent. Omarchy's cascade derives a
# missing accent from blue; nothing derives red or yellow, so what uses them takes Graphite dark's own value.
BAD = {key: value for key, value in FIXTURES["fake-a"].items() if key not in ("accent", "yellow")} | {"red": "tomato"}
GRAPHITE_DARK = {"err": "#e97e7e", 1: "#f0716a", 3: "#e2b64f"}
BAD_NOTICE = "Omarchy theme: using Graphite for red, yellow (missing or not #rrggbb in colors.toml)"


def bad_expected():
    """The window tokens and terminal colours of BAD."""
    values = dict(FIXTURES["fake-a"], accent=FIXTURES["fake-a"]["blue"])
    window, found = tokens(values), terminal(values)
    window["err"] = GRAPHITE_DARK["err"]
    found["ansi"][1], found["ansi"][3] = GRAPHITE_DARK[1], GRAPHITE_DARK[3]
    return window, found


def show(name, mode, window, found):
    print(f"## {name} ({mode})")
    for token, colour in window.items():
        print(f"  {token:<19}{colour}")
    print(f"  ansi 0-7   {' '.join(found['ansi'][:8])}")
    print(f"  ansi 8-15  {' '.join(found['ansi'][8:])}")
    print(f"  selection  {found['selection']}  cursor {found['cursor']}")


def rgb(colour):
    return tuple(int(colour[place : place + 2], 16) for place in (1, 3, 5))


def mix(start, end, percent):
    """Omarchy's own rounding: per channel, floor((start*(100-p) + end*p + 50) / 100)."""
    pairs = zip(rgb(start), rgb(end), strict=True)
    return "#" + "".join(f"{(a * (100 - percent) + b * percent + 50) // 100:02x}" for a, b in pairs)


def tokens(values):
    surface = values["lighter_background" if values["mode"] == "dark" else "dark_background"]
    foreground, background, accent = values["foreground"], values["background"], values["accent"]
    raised = mix(surface, foreground, 7)
    return {
        "sidebar": surface,
        "background": background,
        "card": surface,
        "muted": raised,
        "foreground": foreground,
        "muted_foreground": values["light_foreground"],
        "accent": raised,
        "pressed": mix(surface, foreground, 12),
        "border": foreground + "17",
        "input": foreground + "21",
        "ring": accent,
        "primary": accent,
        "primary_foreground": background,
        "sidebar_accent": raised,
        "ok": values["green"],
        "err": values["red"],
        "agent": values["orange"],
        "primary_pressed": mix(accent, background, 8),
    }


def terminal(values):
    order = ("red", "green", "yellow", "blue", "magenta", "cyan")
    ansi = [values["background"], *(values[name] for name in order), values["foreground"]]
    ansi += [values["muted"], *(values[f"bright_{name}"] for name in order), values["bright_foreground"]]
    return {"ansi": ansi, "selection": values["selection"], "cursor": values["bright_foreground"]}


def toml(values):
    return "".join(f'{key} = "{value}"\n' for key, value in values.items())


def main():
    folder = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    if folder:
        folder.mkdir(parents=True, exist_ok=True)
        for name, values in (*FIXTURES.items(), ("fake-legacy", LEGACY), ("fake-bad", BAD)):
            (folder / f"{name}.toml").write_text(toml(values))
    for name, values in (*FIXTURES.items(), ("fake-legacy", legacy_resolved())):
        show(name, values["mode"], tokens(values), terminal(values))
    show("fake-bad", "dark", *bad_expected())
    print(f"  notice     {BAD_NOTICE}")


if __name__ == "__main__":
    main()
