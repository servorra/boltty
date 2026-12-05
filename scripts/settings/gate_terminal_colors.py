#!/usr/bin/python3
"""Gate for the single terminal colours on Settings > Terminal: Background, Foreground, Cursor, Selection and the 16
ANSI colours, written to terminal_colors.

Usage: gate_terminal_colors.py [--app PATH] [--fault NAME] [--only CHECK] [--keep]

Record contract (screen "settings", Settings > Terminal):
  - group "Terminal colours" above the scheme list's group "Colours": the rows with keys terminal_colors.background,
    .foreground, .cursor and .selection, each a field (kind field, labelled Background, Foreground, Cursor, Selection)
    in group row:<key> showing "#rrggbb", with a button "Reset" in the same group only while the value differs from
    what the row shows with the key unset.
  - the sixteen ANSI colours follow them as rows of the same shape: keys terminal_colors.ansi.0 to .15, labelled
    Black, Red, Green, Yellow, Blue, Magenta, Cyan, White and "Bright black" to "Bright white".
  - a refused value is said in the error banner, starting with the row's label.

Expected results, fixed before the run, on theme catppuccin-mocha (assets/themes): background #1e1e2e, foreground
#cdd6f4, no cursor colour (so the foreground), no selection colour (so the accent, #313244), ANSI as the file lists
them.
  TR1 rows          With no terminal_colors: the 20 rows in that order, each showing the theme's value, no Reset
                    anywhere; a dragged selection paints #313244.
                    Fault selection-shows-blend.
  TR2 one colour    Background "#1b2a3a", Enter: the file holds terminal_colors {background} only and the pane paints
                    it. Then Foreground "e0f0a0" (typed without #, written "#e0f0a0"), Cursor "#ff00aa" and Selection
                    "#7a3fbf": each adds only its key and the pane paints it. Fault terminal-colour-not-written.
  TR3 one ANSI      ANSI 5 "#123456" with no ansi in the file: ansi is the theme's 16 with index 5 "#123456"; a cell
                    printed on ANSI 5 paints it and one on ANSI 4 paints the theme's #89b4fa.
                    Fault ansi-write-zeroes-others.
  TR4 reset         From background and foreground set: Reset on Background leaves {foreground}; Reset on Foreground
                    removes terminal_colors. Fault reset-removes-all-colours.
  TR4a ANSI reset   From ansi = the theme's with 5 changed: Reset on it removes terminal_colors. With 1 and 5 changed:
                    Reset on 5 keeps ansi with 5 the theme's and 1 changed.
  TR5 scheme        Choose Dracula: the file holds Dracula's 20 colours and the four rows show them, each with Reset.
                    Cursor "#123456": only the cursor changes in the file and the list marks no scheme. "Follow the
                    window theme": no terminal_colors, the rows show the theme's, no Reset.
                    Fault scheme-colour-keeps-mark.
  TR5a ANSI scheme  Choose Dracula, then ANSI 1 "#123456": Dracula's 20 with only ANSI 1 changed.
  TR6 bad input     Background "#12345", "red" and empty: config.xml stays byte for byte, and the banner starts
                    "Background:". Fault bad-colour-written.
  TR7 page reset    Background, foreground, cursor, selection and ANSI 1 set: Reset page to defaults removes
                    terminal_colors.
                    Fault page-reset-keeps-terminal-colors.

Prints one "PASS TRn name" or "FAIL TRn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults
go in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import json
import sys
import time

import numpy as np
import rows_kit as kit

THEME = json.loads((kit.REPO / "assets/themes/catppuccin-mocha.json").read_text(encoding="utf-8"))
SCHEMES = json.loads((kit.REPO / "assets/terminal-schemes/schemes.json").read_text(encoding="utf-8"))
DRACULA = next(s for s in SCHEMES if s["id"] == "dracula")
NAMED = ("background", "foreground", "cursor", "selection")
LABELS = ("Background", "Foreground", "Cursor", "Selection")
UNSET = {
    "background": "#1e1e2e",
    "foreground": "#cdd6f4",
    "cursor": "#cdd6f4",
    "selection": "#313244",
}
ANSI = [colour.lower() for colour in THEME["ansi"]]
HUES = ("black", "red", "green", "yellow", "blue", "magenta", "cyan", "white")
ANSI_LABELS = [h.capitalize() for h in HUES] + [f"Bright {h}" for h in HUES]
PICKED = {"background": "#1b2a3a", "foreground": "#e0f0a0", "cursor": "#ff00aa", "selection": "#7a3fbf"}
MOCHA = {"theme": "dark", "theme_dark": "catppuccin-mocha", "command_input": "classic"}
SCHEME_GROUP = "terminal-schemes"
BLOCKS = "█" * 10

GATE = kit.Gate(
    names={
        "TR1": "rows",
        "TR2": "one-colour",
        "TR3": "one-ansi",
        "TR4": "reset",
        "TR4a": "ansi-reset",
        "TR5": "scheme",
        "TR5a": "ansi-scheme",
        "TR6": "bad-input",
        "TR7": "page-reset",
    },
    faults={
        "selection-shows-blend": "TR1",
        "terminal-colour-not-written": "TR2",
        "ansi-write-zeroes-others": "TR3",
        "reset-removes-all-colours": "TR4",
        "scheme-colour-keeps-mark": "TR5",
        "bad-colour-written": "TR6",
        "page-reset-keeps-terminal-colors": "TR7",
    },
)


def window(colours=None):
    return GATE.window({**MOCHA, **({"terminal_colors": colours} if colours else {})})


def changed(index, colour, base=None):
    ansi = list(base or ANSI)
    ansi[index] = colour
    return ansi


# ---------------------------------------------------------------- the rows


def key_of(name):
    return f"terminal_colors.{name}"


def group_of(name):
    return f"row:{key_of(name)}"


def shown(win, name):
    return kit.row_value(win, key_of(name)).lower()


def has_reset(win, name):
    kit.reach(win, group_of(name), kind="field")
    return kit.on_page(win, group_of(name), "Reset")


def put(win, name, text):
    kit.type_into(win, kit.reach(win, group_of(name), kind="field"), text)


def reset(win, name):
    kit.click(win, kit.reach(win, group_of(name), "Reset"))


def put_ansi(win, index, text):
    put(win, f"ansi.{index}", text)


def reset_ansi(win, index):
    reset(win, f"ansi.{index}")


def terminal_page(win):
    kit.open_page(win, "Terminal")


# ---------------------------------------------------------------- the pane


def pane_pixels(win):
    box = win.landmark_box("pane")
    if not box or not any(box):
        raise kit.Fail("no pane landmark")
    x, y, w, h = box
    return win.shot("pane")[y : y + h, x : x + w].astype(int), (x, y)


def matching(image, colour, tolerance=3):
    want = np.array([int(colour[i : i + 2], 16) for i in (1, 3, 5)])
    return np.abs(image - want).max(axis=2) <= tolerance


def background_is(win, colour):
    image, _ = pane_pixels(win)
    return bool(matching(image[-30:-29, -30:-29], colour).all())


def paints(win, colour, least):
    image, _ = pane_pixels(win)
    return int(matching(image, colour).sum()) >= least


def sample(win):
    """Clears the pane and prints ten full blocks, which paint the foreground."""
    kit.close_settings(win)
    win.send(0, f"clear; printf '{BLOCKS}\\n'\r")
    time.sleep(1.2)


def select(win, foreground):
    """Drags along the sample's line, from its blocks into the empty cells after them."""
    image, (x, y) = pane_pixels(win)
    mask = matching(image, foreground)
    rows = np.flatnonzero(mask.sum(axis=1) >= 40)
    if not rows.size:
        raise kit.Fail(f"no sample line in {foreground} in the pane")
    row = int(rows[0])
    columns = np.flatnonzero(mask[row])
    left, right = int(columns[0]), int(columns[-1])
    win.move(x + left + 2, y + row + 6)
    time.sleep(0.2)
    win.x("mousedown", "1")
    time.sleep(0.1)
    win.move(x + right + (right - left), y + row + 6)
    time.sleep(0.2)
    win.x("mouseup", "1")
    time.sleep(0.5)
    win.away()


def painted(wrong, what, test):
    ok, _ = kit.settles(test, True, kit.LIVE_SECONDS)
    if not ok:
        wrong.append(f"the pane does not paint {what}")


# ---------------------------------------------------------------- the checks


def tr1():
    wrong = []
    with window() as win:
        terminal_page(win)
        names = list(NAMED) + [f"ansi.{n}" for n in range(16)]
        want = [UNSET[n] for n in NAMED] + ANSI
        for name, label, value in zip(names, list(LABELS) + ANSI_LABELS, want):
            got = shown(win, name)
            if got != value:
                wrong.append(f"{label} shows {got!r}, want {value!r}")
            control = kit.reach(win, group_of(name), kind="field")
            if control.get("label") != label:
                wrong.append(f"{name} is labelled {control.get('label')!r}, want {label!r}")
            if has_reset(win, name):
                wrong.append(f"{label} has Reset while unset")
        # The record lists every control at its laid-out place, in view or not, so one reading gives the order.
        boxes = {c.get("group"): c["box"] for c in kit.ui.controls(win) if c["kind"] == "field"}
        places = [(boxes[group_of(n)][1], boxes[group_of(n)][0]) for n in names]
        if places != sorted(places):
            wrong.append(f"the rows are out of order: {places}")
        schemes = [c["box"][1] for c in kit.ui.controls(win) if c.get("group") == SCHEME_GROUP]
        if not schemes or places[-1][0] > min(schemes):
            wrong.append("the colour rows are not above the scheme list")
        sample(win)
        select(win, UNSET["foreground"])
        image, _ = pane_pixels(win)
        count = int(matching(image, UNSET["selection"], 2).sum())
        if count < 200:
            wrong.append(f"a selection paints {count} pixels of {UNSET['selection']}")
    return wrong


def tr2():
    wrong = []
    with window() as win:
        held = {}
        for name in NAMED:
            terminal_page(win)
            typed = PICKED[name][1:] if name == "foreground" else PICKED[name]
            put(win, name, typed)
            held[name] = PICKED[name]
            if not kit.expect(wrong, f"after {name}", lambda: kit.colours_of(win), dict(held)):
                return wrong
            sample(win)
            if name == "background":
                painted(wrong, name, lambda: background_is(win, PICKED["background"]))
            elif name == "selection":
                select(win, PICKED["foreground"])
                painted(wrong, name, lambda colour=PICKED[name]: paints(win, colour, 200))
            else:
                painted(wrong, name, lambda colour=PICKED[name]: paints(win, colour, 40))
    return wrong


def tr3():
    wrong = []
    with window() as win:
        terminal_page(win)
        put_ansi(win, 5, "#123456")
        kit.expect(wrong, "terminal_colors", lambda: kit.colours_of(win), {"ansi": changed(5, "#123456")})
        kit.close_settings(win)
        win.send(0, "clear; printf '\\033[45m          \\033[0m\\n\\033[44m          \\033[0m\\n'\r")
        time.sleep(1.2)
        painted(wrong, "ANSI 5 #123456", lambda: paints(win, "#123456", 200))
        painted(wrong, f"ANSI 4 {ANSI[4]}", lambda: paints(win, ANSI[4], 200))
    return wrong


def tr4():
    wrong = []
    with window({"background": "#1b2a3a", "foreground": "#e0f0a0"}) as win:
        terminal_page(win)
        for name in ("background", "foreground"):
            if not has_reset(win, name):
                wrong.append(f"no Reset on {name}")
        if has_reset(win, "cursor"):
            # The cursor follows the foreground while unset, so it differs from nothing.
            wrong.append("Reset on the unset cursor")
        reset(win, "background")
        if not kit.expect(wrong, "after Reset background", lambda: kit.colours_of(win), {"foreground": "#e0f0a0"}):
            return wrong
        reset(win, "foreground")
        kit.expect(wrong, "after Reset foreground", lambda: kit.colours_of(win), None)
    return wrong


def tr4a():
    wrong = []
    with window({"ansi": changed(5, "#123456")}) as win:
        terminal_page(win)
        reset_ansi(win, 5)
        kit.expect(wrong, "after the only change is reset", lambda: kit.colours_of(win), None)
    with window({"ansi": changed(5, "#123456", changed(1, "#654321"))}) as win:
        terminal_page(win)
        reset_ansi(win, 5)
        kit.expect(wrong, "with ANSI 1 changed", lambda: kit.colours_of(win), {"ansi": changed(1, "#654321")})
    return wrong


def dracula():
    colours = {name: DRACULA[name].lower() for name in NAMED}
    colours["ansi"] = [c.lower() for c in DRACULA["ansi"]]
    return colours


def choose(win, label):
    kit.click(win, kit.reach(win, SCHEME_GROUP, label))


def marked(win):
    kit.reach(win, SCHEME_GROUP)
    return [c.get("label") for c in kit.ui.controls(win) if c.get("group") == SCHEME_GROUP and c.get("checked")]


def tr5():
    wrong = []
    with window() as win:
        terminal_page(win)
        choose(win, "Dracula")
        kit.expect(wrong, "Dracula", lambda: kit.colours_of(win), dracula())
        for name in NAMED:
            if shown(win, name) != DRACULA[name].lower() or not has_reset(win, name):
                wrong.append(f"after Dracula {name} shows {shown(win, name)!r}, Reset {has_reset(win, name)}")
        put(win, "cursor", "#123456")
        kit.expect(wrong, "after Cursor", lambda: kit.colours_of(win), {**dracula(), "cursor": "#123456"})
        ok, got = kit.settles(lambda: marked(win), [], 2)
        if not ok:
            wrong.append(f"the list still marks {got}")
        choose(win, "Follow the window theme")
        kit.expect(wrong, "after Follow the window theme", lambda: kit.colours_of(win), None)
        for name in NAMED:
            if shown(win, name) != UNSET[name] or has_reset(win, name):
                wrong.append(f"followed: {name} shows {shown(win, name)!r}, Reset {has_reset(win, name)}")
    return wrong


def tr5a():
    wrong = []
    with window() as win:
        terminal_page(win)
        choose(win, "Dracula")
        kit.expect(wrong, "Dracula", lambda: kit.colours_of(win), dracula())
        put_ansi(win, 1, "#123456")
        want = {**dracula(), "ansi": changed(1, "#123456", dracula()["ansi"])}
        kit.expect(wrong, "after ANSI 1", lambda: kit.colours_of(win), want)
    return wrong


def tr6():
    wrong = []
    with window() as win:
        terminal_page(win)
        before = kit.raw(win)
        for text in ("#12345", "red", ""):
            put(win, "background", text)
            kit.unchanged(wrong, repr(text), win, before)
            said = kit.banner(win)
            if not said.startswith("Background:"):
                wrong.append(f"{text!r}: the banner says {said!r}")
            if kit.ui.settings_open(win):
                win.key("Escape")
                time.sleep(0.4)
            terminal_page(win)
    return wrong


def tr7():
    wrong = []
    with window({**PICKED, "ansi": changed(1, "#123456")}) as win:
        terminal_page(win)
        kit.until(lambda: kit.colours_of(win), "the file holds the colours", 3)
        kit.page_reset(win)
        kit.expect(wrong, "after Reset page", lambda: kit.colours_of(win), None)
    return wrong


if __name__ == "__main__":
    sys.exit(
        GATE.run(
            {
                "TR1": tr1,
                "TR2": tr2,
                "TR3": tr3,
                "TR4": tr4,
                "TR4a": tr4a,
                "TR5": tr5,
                "TR5a": tr5a,
                "TR6": tr6,
                "TR7": tr7,
            }
        )
    )
