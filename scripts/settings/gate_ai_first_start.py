#!/usr/bin/env python3
"""Gate for the AI features first-start card: AI features are on by default, and a card says so once.

Marc reversed Y93 C on 2026-11-29: AI features (Ask, the help panel, coding agents in panes) are ON by
default, and the first-start card, turned around, tells the user so and offers to turn them off. Until then this gate
expected them off with a card asking to turn them on; every expected value below that changed says so. The answer is
kept in a second key, ai_features_asked, so Reset to default on the AI features row turns AI back on without
bringing the card back (the maintainer's R1 A). The config key stays post_ai (true: AI off). "Keep them on" (the primary
button; Enter chooses it) and Escape (it closes the card keeping the default) write ai_features_asked true and no
post_ai, so the user stays on the default; "Turn off" writes post_ai true and ai_features_asked true. The card shows
when the settings file holds neither key (a fresh config, or an existing one from before the card), never with
--post-ai, and never while the file does not parse (an answer would overwrite it). Unanswered, nothing is written and
AI stays on (the default); the next start shows the card again.

Usage: gate_ai_first_start.py [--app PATH] [--only C1,C2,...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness at scale 1 (side_window.py with ask_ai true, so the harness adds no choice), tools_panel on and
command_input classic, so typed keys that reach the shell show in the pane. Settings files are config.xml, written by
the gate.

Record contract (to go into scripts/window-chrome/RECORD.md):
  ai-first-start   landmark, index 0: the card's box, with "title" (empty: the turned-around card has no title line)
                   and "text" (the body) as drawn; absent while no card shows. The card's buttons are controls of the
                   main-window screen in group "ai-first-start": button "Keep them on" (primary true) and button
                   "Turn off", in that order.

Expected results, fixed before the run (seconds are the longest wait):
  C1 first-start      (a) no settings file (no --config) and (b) a config.xml with theme dark and tab_style vertical
                      and no post_ai: within 3 s of the first main-window line the ai-first-start landmark is drawn
                      with an empty title and text BODY, and the group ai-first-start holds exactly the buttons
                      ["Keep them on", "Turn off"], the first primary. The card has the keyboard: "zz" typed leaves
                      the pane's text unchanged. Nothing is chosen by itself: 5 s later the file has neither post_ai
                      nor ai_features_asked, AI is on (the segment "Agents" in group tools and the icon-button "Help
                      panel" show; until the reversal: off) and the card still shows. No card within 3 s for: post_ai
                      true, post_ai false, ai_features_asked true alone, --post-ai with no key, and a file that does
                      not parse.
  C2 saved-once       a click on "Keep them on": within 1 s the file holds ai_features_asked true and no post_ai, the
                      "Agents" segment shows and the card is gone; a new window on that file shows no card within 3 s.
                      Enter (a fresh file): the same as "Keep them on". A click on "Turn off" (a fresh file): post_ai
                      true and ai_features_asked true within 1 s, no "Agents" segment, no card in a new window. Escape
                      (a fresh file): the same as "Keep them on" (until the reversal: "Not now", off).
  C3 no-answer        the card left unanswered for 5 s: AI on the whole time; the window closed, a new window on the
                      same file shows the card again within 3 s (no answer is no answer) and the file still holds
                      neither key.
  C4 settings-row     after "Turn off": Settings (Ctrl+,) > General's switch "AI features" is unchecked and its row
                      (group row:post_ai) holds a button-small "Reset to default" with the tooltip "Reset to default:
                      on" (until the reversal: off); a click on it: within 2 s the file has no post_ai and still has
                      ai_features_asked true, the switch is checked, and the "Agents" segment shows; a new window on
                      that file shows no card. After "Keep them on": the switch is checked and the row has no reset.
  C5 tokens           the card, in a dark and a light window (theme dark, theme light), against the About dialog's
                      rules (gate_about.py A7): its box is 400 wide at scale 1 and centred in the window within 1 px
                      both ways; the pixel 30 px below its top and 30 px in from its left is the theme's card colour
                      (graphite card, dark #1d1d1d, light #f3f3f3) within 3; the pixel at its left edge halfway down
                      is the theme's border over the card within 3; its top-left corner leaves r^2 (1 - pi/4) uncovered
                      for r = 10 (RADIUS_LARGE) within 15%, read by chrome_pixels.corner_area_radius with the border
                      as the edge; the pixel 30 px in from the window's bottom-left is the same, within 3, as behind
                      Settings (the same scrim), and it is the undimmed pixel under black at SETTINGS_SCRIM_OPACITY
                      .45: each channel round(0.55 x undimmed) within 3 (until 2026-11-29 this said "at least 20
                      away from the undimmed window", which a dark window's #242424 dimmed to #141414, 16 away, can
                      never meet; the scrim's own colour and opacity give the exact value).

BODY = "AI features are on: Ask, the help panel and coding agents in panes. Nothing is sent to a model until you add
one." (one line, the words joined by one space)

Prints one "PASS Cn name" or "FAIL Cn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT, a boltty built with control-faults); each must make its check fail (turned around with
the default on 2026-11-29: the faults now push towards off):
  card-skipped C1   card-auto-choice C1 (chooses "Turn off" by itself after 1 s)   card-not-modal C1
  card-not-saved C2   esc-turns-off C2   no-answer-turns-off C3   reset-keeps-off C4   card-raw-colours C5
"""

import math
import os
import shutil
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from chrome_harness import Fail, until
from chrome_pixels import corner_area_radius
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set(arg("--only", "").split(",")) - {""}
KEEP = "--keep" in ARGS

# Marc's reversal (2026-11-29): AI features on by default; the card says so and offers to turn them off.
TITLE = ""
BODY = "AI features are on: Ask, the help panel and coding agents in panes. Nothing is sent to a model until you add one."
KEEP_ON, TURN_OFF = "Keep them on", "Turn off"
BUTTONS = [KEEP_ON, TURN_OFF]
SHOW_SECONDS, ANSWER_SECONDS, IDLE_SECONDS = 3.0, 1.0, 5.0
CARD_WIDTH, RADIUS, RADIUS_TOLERANCE = 400, 10, 0.15
COLOUR_TOLERANCE = 3
SCRIM_OPACITY = 0.45  # tokens.rs SETTINGS_SCRIM_OPACITY: black over the window behind Settings, About and the card
THEMES = REPO / "assets/themes"
BASE = [
    "  <theme>dark</theme>",
    "  <tab_style>vertical</tab_style>",
    "  <tools_panel>on</tools_panel>",
    "  <command_input>classic</command_input>",
    "  <animations>false</animations>",
    "  <restore_layout>false</restore_layout>",
]
BROKEN = '<?xml version="1.0"?>\n<boltty version="1">\n  <theme>dark</theme>\n'

NAMES = {
    "C1": "first-start",
    "C2": "saved-once",
    "C3": "no-answer",
    "C4": "settings-row",
    "C5": "tokens",
}
FAULTS = {
    "card-skipped": ["C1"],
    "card-auto-choice": ["C1"],
    "card-not-modal": ["C1"],
    "card-not-saved": ["C2"],
    "esc-turns-off": ["C2"],
    "no-answer-turns-off": ["C3"],
    "reset-keeps-off": ["C4"],
    "card-raw-colours": ["C5"],
}
problems = {number: [] for number in NAMES}
ran = set()


def chosen(number):
    return not ONLY or number in ONLY


def note(number, why):
    problems[number].append(why)


def wait(test, seconds, step=0.15):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


# ---------------------------------------------------------------- settings files and windows


def xml_file(lines):
    """A config_file function writing config.xml with `lines` (None: no file and no --config)."""

    def write(folder):
        if lines is None:
            return None
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            + "\n".join(lines)
            + "\n</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def raw_file(text):
    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(text, encoding="utf-8")
        return path

    return write


def keep_file(source):
    """A config_file function giving a new window a copy of an earlier window's settings file."""

    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        shutil.copyfile(source, path)
        return path

    return write


class Window:
    """One window in its own scratch folder; `path` is its settings file (also when it was made by the window)."""

    def __init__(self, config_file, args=()):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-ai-card-"))
        self.win = SideWindow(
            self.work,
            APP,
            {},
            fault=FAULT,
            keep=KEEP,
            config_file=config_file,
            args=args,
            extra_env={"SHELL": "/bin/bash"},
            ask_ai=True,
        )
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.path = Path(
            self.win.config_path or self.win.work / "config/boltty/config.xml"
        )

    def settings(self):
        try:
            root = ET.parse(self.path).getroot()
        except (ET.ParseError, OSError):
            return {}
        return {child.tag: (child.text or "").strip() for child in root}

    def close(self):
        self.win.close()

    def remove(self):
        if not KEEP:
            shutil.rmtree(self.work, ignore_errors=True)


def card(win):
    line = win.landmark_lines("ai-first-start").get(0)
    return line if line and line.get("box") not in (None, [0, 0, 0, 0]) else None


def buttons(win):
    return [c for c in win.controls() if c.get("group") == "ai-first-start"]


def button(win, label):
    return next((c for c in buttons(win) if c.get("label") == label), None)


def ai_on(win):
    return any(
        c.get("kind") == "segment"
        and c.get("label") == "Agents"
        and c.get("group") == "tools"
        for c in win.controls()
    )


def help_button(win):
    return any(
        c.get("kind") == "icon-button" and c.get("label") == "Help panel"
        for c in win.controls()
    )


def focus(win):
    line = win.screen("main-window") or {}
    return line.get("focus")


def answered(w, post_ai):
    """The file holds ai_features_asked true and post_ai as given (None: no post_ai key, the default kept)."""
    keys = w.settings()
    return keys.get("post_ai") == post_ai and keys.get("ai_features_asked") == "true"


def no_choice(w):
    keys = w.settings()
    return "post_ai" not in keys and "ai_features_asked" not in keys


# ---------------------------------------------------------------- the checks


def c1():
    for label, lines in (
        ("no file", None),
        ("an existing config without post_ai", BASE),
    ):
        w = Window(xml_file(lines))
        try:
            win = w.win
            if not wait(lambda win=win: card(win), SHOW_SECONDS):
                note("C1", f"{label}: no ai-first-start card within {SHOW_SECONDS:g} s")
                continue
            line = card(win)
            if (line.get("title"), line.get("text")) != (TITLE, BODY):
                note(
                    "C1",
                    f"{label}: the card says {line.get('title')!r} / {line.get('text')!r}",
                )
            got = [
                (c.get("kind"), c.get("label"), bool(c.get("primary")))
                for c in buttons(win)
            ]
            want = [("button", BUTTONS[0], True), ("button", BUTTONS[1], False)]
            if got != want:
                note("C1", f"{label}: the card's buttons {got}, want {want}")
            pane = win.pane_of(0)
            before = win.pane_text(pane)
            win.type("zz")
            time.sleep(0.8)
            if win.pane_text(pane) != before:
                note(
                    "C1",
                    f"{label}: typed letters reached the shell while the card showed",
                )
            time.sleep(IDLE_SECONDS)
            # AI features are on by default (Marc's reversal, 2026-11-29; until then: off).
            if not no_choice(w) or not ai_on(win) or not help_button(win):
                note(
                    "C1",
                    f"{label}: after {IDLE_SECONDS:g} s file {w.settings()}, Agents tab {ai_on(win)}, "
                    f"help button {help_button(win)}; want no choice and AI on",
                )
            if not card(win):
                note("C1", f"{label}: the card went away by itself")
        finally:
            w.close()
            w.remove()
    for label, config_file, args in (
        ("post_ai true", xml_file([*BASE, "  <post_ai>true</post_ai>"]), ()),
        ("post_ai false", xml_file([*BASE, "  <post_ai>false</post_ai>"]), ()),
        (
            "ai_features_asked alone",
            xml_file([*BASE, "  <ai_features_asked>true</ai_features_asked>"]),
            (),
        ),
        ("--post-ai", xml_file(BASE), ("--post-ai",)),
        ("a file that does not parse", raw_file(BROKEN), ()),
    ):
        w = Window(config_file, args)
        try:
            if wait(lambda w=w: card(w.win), SHOW_SECONDS):
                note("C1", f"{label}: the card showed")
        finally:
            w.close()
            w.remove()
    ran.add("C1")


def answer(win, how):
    if how in ("Escape", "Return"):
        win.key(how)
    else:
        target = button(win, how)
        if target is None:
            raise Fail(f"no button {how!r} on the card")
        win.click_box(target["box"])
        win.away()


def restart_shows_card(path):
    w = Window(keep_file(path))
    try:
        return bool(wait(lambda w=w: card(w.win), SHOW_SECONDS))
    finally:
        w.close()
        w.remove()


def c2_c4():
    # (how, the post_ai the file then holds (None: none, the default kept), AI on after). Marc's reversal: keeping
    # the default writes no post_ai; Enter and Escape keep it.
    for how, post_ai, on in (
        (KEEP_ON, None, True),
        ("Return", None, True),
        (TURN_OFF, "true", False),
        ("Escape", None, True),
    ):
        w = Window(xml_file(BASE))
        try:
            win = w.win
            if not wait(lambda win=win: card(win), SHOW_SECONDS):
                note("C2", f"{how}: no card to answer")
                continue
            answer(win, how)
            if not wait(lambda p=post_ai, w=w: answered(w, p), ANSWER_SECONDS):
                note(
                    "C2",
                    f"{how}: the file holds {w.settings()}, want post_ai {post_ai or 'absent'} and ai_features_asked "
                    "true",
                )
            if not wait(
                lambda o=on, win=win: ai_on(win) == o and not card(win), ANSWER_SECONDS
            ):
                note(
                    "C2",
                    f"{how}: Agents tab {ai_on(win)} (want {on}), card {bool(card(win))}",
                )
            if chosen("C4") and how in (KEEP_ON, TURN_OFF):
                settings_row(w, on)
            saved = (
                Path(tempfile.mkdtemp(prefix="boltty-ai-card-saved-")) / "config.xml"
            )
            shutil.copyfile(w.path, saved)
        finally:
            w.close()
            w.remove()
        if restart_shows_card(saved):
            note(
                "C2", f"{how}: a new window on the answered file showed the card again"
            )
        shutil.rmtree(saved.parent, ignore_errors=True)
    ran.add("C2")


def settings_row(w, on):
    win = w.win
    win.key("ctrl+comma")
    if not wait(lambda win=win: (win.screen("settings") or {}).get("controls"), 2):
        note("C4", "Ctrl+, did not open Settings")
        return
    controls = (win.screen("settings") or {}).get("controls", [])
    switch = next(
        (
            c
            for c in controls
            if c.get("kind") == "switch" and c.get("label") == "AI features"
        ),
        None,
    )
    reset = next(
        (
            c
            for c in controls
            if c.get("group") == "row:post_ai" and c.get("label") == "Reset to default"
        ),
        None,
    )
    answer_name = KEEP_ON if on else TURN_OFF
    if switch is None or switch.get("checked") is not on:
        note(
            "C4",
            f"after {answer_name} the switch is {switch and switch.get('checked')}, want {on}",
        )
    if on:
        # On is the default since Marc's reversal (2026-11-29): a row at its default has no reset.
        if reset is not None:
            note(
                "C4",
                f"after {KEEP_ON} the row has a Reset to default (on is the default)",
            )
        win.key("Escape")
        ran.add("C4")
        return
    if reset is None or reset.get("tooltip") != "Reset to default: on":
        note(
            "C4",
            f"the row's reset button is {reset}, want the tooltip 'Reset to default: on'",
        )
        win.key("Escape")
        return
    win.click_box(reset["box"])
    if not wait(
        lambda: (
            "post_ai" not in w.settings()
            and w.settings().get("ai_features_asked") == "true"
        ),
        2,
    ):
        note(
            "C4",
            f"after Reset to default the file holds {w.settings()}, want no post_ai and ai_features_asked true",
        )
    if not wait(lambda: ai_on(win), 2):
        note("C4", "after Reset to default the Agents tab does not show")
    controls = (win.screen("settings") or {}).get("controls", [])
    switch = next(
        (
            c
            for c in controls
            if c.get("kind") == "switch" and c.get("label") == "AI features"
        ),
        None,
    )
    if switch is None or switch.get("checked") is not True:
        note(
            "C4",
            f"after Reset to default the switch is {switch and switch.get('checked')}, want checked (on)",
        )
    win.key("Escape")
    saved = Path(tempfile.mkdtemp(prefix="boltty-ai-card-reset-")) / "config.xml"
    shutil.copyfile(w.path, saved)
    if restart_shows_card(saved):
        note("C4", "a new window after Reset to default showed the card again")
    shutil.rmtree(saved.parent, ignore_errors=True)
    ran.add("C4")


def c3():
    w = Window(xml_file(BASE))
    try:
        win = w.win
        if not wait(lambda win=win: card(win), SHOW_SECONDS):
            note("C3", "no card")
            return
        deadline = time.monotonic() + IDLE_SECONDS
        while time.monotonic() < deadline:
            # On by default (Marc's reversal): unanswered, AI stays on.
            if not ai_on(win):
                note("C3", "AI went off while the card was unanswered")
                break
            time.sleep(0.5)
        path = (
            Path(tempfile.mkdtemp(prefix="boltty-ai-card-unanswered-")) / "config.xml"
        )
        shutil.copyfile(w.path, path)
    finally:
        w.close()
        w.remove()
    w2 = Window(keep_file(path))
    try:
        if not wait(lambda: card(w2.win), SHOW_SECONDS):
            note("C3", "a new window on the unanswered file did not ask again")
        if not no_choice(w2):
            note("C3", f"the unanswered file holds {w2.settings()}")
    finally:
        w2.close()
        w2.remove()
        shutil.rmtree(path.parent, ignore_errors=True)
    ran.add("C3")


def rgba(text):
    text = text.lstrip("#")
    values = [int(text[i : i + 2], 16) for i in range(0, len(text), 2)]
    return values + [255] * (4 - len(values))


def over(base, colour):
    alpha = colour[3] / 255
    return [round(b + (c - b) * alpha) for b, c in zip(base, colour[:3])]


def off(a, b):
    return max(abs(int(x) - int(y)) for x, y in zip(a, b))


def c5():
    import json

    for theme in ("dark", "light"):
        lines = [line for line in BASE if "<theme>" not in line] + [
            f"  <theme>{theme}</theme>"
        ]
        w = Window(xml_file(lines))
        try:
            win = w.win
            if not wait(lambda win=win: card(win), SHOW_SECONDS):
                note("C5", f"{theme}: no card")
                continue
            time.sleep(0.6)
            colours = json.loads((THEMES / f"graphite-{theme}.json").read_text())[
                "colors"
            ]
            card_rgb = rgba(colours["card"])[:3]
            border = over(card_rgb, rgba(colours["border"]))
            box = card(win)["box"]
            image = win.shot("card")
            if box[2] != CARD_WIDTH:
                note("C5", f"{theme}: the card is {box[2]} wide, want {CARD_WIDTH}")
            if (
                abs(box[0] + box[2] / 2 - win.pw / 2) > 1
                or abs(box[1] + box[3] / 2 - win.ph / 2) > 1
            ):
                note(
                    "C5", f"{theme}: the card {box} is not centred in {win.pw}x{win.ph}"
                )
            fill = image[box[1] + 30, box[0] + 30]
            if off(fill, card_rgb) > COLOUR_TOLERANCE:
                note("C5", f"{theme}: the card is {list(fill)}, want {card_rgb}")
            edge = image[box[1] + box[3] // 2, box[0]]
            if off(edge, border) > COLOUR_TOLERANCE:
                note("C5", f"{theme}: its border is {list(edge)}, want {border}")
            outside = float(image[box[1], box[0]].mean())
            measured = corner_area_radius(
                image.astype(float),
                box,
                float(np.mean(card_rgb)),
                outside,
                RADIUS,
                edge=float(np.mean(border)),
            )
            want = RADIUS * RADIUS * (1 - math.pi / 4)
            area = measured * measured * (1 - math.pi / 4)
            if abs(area - want) > want * RADIUS_TOLERANCE:
                note(
                    "C5",
                    f"{theme}: the corner leaves {area:.1f} px uncovered, a {RADIUS} px radius leaves {want:.1f}",
                )
            point = (win.ph - 30, 30)
            behind_card = image[point]
            answer(win, KEEP_ON)
            wait(lambda win=win: not card(win), ANSWER_SECONDS)
            time.sleep(0.5)
            plain = win.shot("plain")[point]
            win.key("ctrl+comma")
            wait(lambda win=win: (win.screen("settings") or {}).get("controls"), 2)
            time.sleep(0.5)
            behind_settings = win.shot("settings")[point]
            win.key("Escape")
            if off(behind_card, behind_settings) > COLOUR_TOLERANCE:
                note(
                    "C5",
                    f"{theme}: behind the card {list(behind_card)}, behind Settings {list(behind_settings)}",
                )
            dimmed = [round(int(v) * (1 - SCRIM_OPACITY)) for v in plain]
            if off(behind_card, dimmed) > COLOUR_TOLERANCE:
                note(
                    "C5",
                    f"{theme}: behind the card {list(behind_card)}, want the window {list(plain)} under black at "
                    f"{SCRIM_OPACITY} = {dimmed} within {COLOUR_TOLERANCE}",
                )
        finally:
            w.close()
            w.remove()
    ran.add("C5")


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT is not None and FAULT not in FAULTS:
        print(f"unknown fault {FAULT!r}; known: {sorted(FAULTS)}")
        return 2
    for number, step in (("C1", c1), ("C2", c2_c4), ("C3", c3), ("C5", c5)):
        if chosen(number) or (number == "C2" and chosen("C4")):
            try:
                step()
            except (
                Fail,
                KeyError,
                IndexError,
                TypeError,
                ValueError,
                OSError,
            ) as error:
                note(number, f"stopped: {error!r}")
                ran.add(number)
    passed = True
    for number, name in NAMES.items():
        if not chosen(number):
            continue
        ok = number in ran and not problems[number]
        passed = passed and ok
        why = "; ".join(problems[number][:5]) or "did not run"
        print(
            f"PASS {number} {name}" if ok else f"FAIL {number} {name}: {why}",
            flush=True,
        )
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
