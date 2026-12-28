#!/usr/bin/env python3
"""Gate for choosing themes and colours in Settings: the theme cards (mockups/settings-theme-cards.html), Follow the
system, the keyboard preview, window colour tokens, theme files (save, export, import) and terminal colour schemes.

Usage: gate_themes.py [--app PATH] [--fault NAME] [--keep] [--only T1,T2,...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness (scripts/side-tabs/side_window.py), Classic input, one pane, with a config.xml and a themes folder the
gate writes. Nothing depends on where a control sits: every control is found in the control record by kind, group and
label, on whichever Settings page lists it (the gate shows each page in turn and scrolls it with the wheel until the
control is listed and visible), so the gate holds for today's tabs and cards and for the 2026-11-04 mockup's layout.

What the record must name (the contract for the window):

  theme cards      kind "theme-card", group "theme-dark" or "theme-light", label the theme's name from its JSON file,
                   "tooltip" the same name, "checked" true while the card wears the ring (the chosen theme, or the one
                   the arrows preview). The box is the card with the 4 px round it that the focus plate fills, so the
                   79 x 40 preview starts 4 px in from its left and top. "check" is the check icon's box beside the name
                   ([0,0,0,0] when the card has none), "saved" true while it is the faint check (see
                   gate_omarchy_theme.py).
  follow           kind "segment", group "row:theme", labels "On" and "Off"
  colour tokens    any kind, group "color:<token>" (e.g. "color:background"), label the token's display name
                   ("Background"); a click opens the colour picker with the keyboard in its hex field, where Enter
                   applies. A changed token adds kind "button", label "Reset", in the same group.
  theme files      kind "button", labels "Save as new theme", "Export" and "Import". Each opens a sheet whose fields
                   are kind "field" labelled "Name", "File name", "Source file" or "Destination file", and whose
                   kind "button" labelled "Apply" carries it out.
  schemes          kind "list-row", group "terminal-schemes", labels "Follow the window theme" then the schemes'
                   names.

How the window's colours are measured (worked out on today's window, 2026-11-25, with graphite-dark,
catppuccin-mocha and paper-light at start-up): a pixel of the pane's own background, 30 px in from the pane
landmark's bottom right corner, equals the active theme's `background` token (within PIXEL_TOLERANCE), or
terminal_colors' background where it is set; a cell printed with `printf '\\033[41m          \\033[0m'` (ANSI
background 1) equals the active ANSI colour 1. That sample is found in the pixels, as the lowest run of one colour
at least eight cells long in the pane, since block headers take rows of their own in Classic mode and a row number
does not say where the sample is drawn. Every expected colour below comes from assets/themes/*.json,
assets/terminal-schemes/schemes.json or the theme files the gate writes. While Settings is open its scrim, black at
45 %, lies over the pane, so a background read then is expected at 55 % of the colour (pane_shows). "Within 2 s" is LIVE_SECONDS.

The window starts with theme "dark", theme_dark graphite-dark, theme_light graphite-light and one theme of the user's,
themes/gate-dusk.json ("Gate Dusk", dark, graphite-dark's colours with background #203a30). A second file, gate-dawn.json
("Gate Dawn", light, paper-light's colours with background #f0e0d0), waits outside the themes folder for T11.

Theme lists (docs/themes.md: 18 built-ins; the old window's order, crates/boltty/src/calm/settings_layout.rs:8-9)
  T1  lists              theme-dark's cards are the 11 dark built-ins in PICKER_DARK order, then "Gate Dusk"; theme-light
                         lists the 7 light built-ins in PICKER_LIGHT order. Nothing else, nothing twice.
  T2  choose-dark        a click on "Catppuccin Mocha": theme_dark catppuccin-mocha, theme "dark", and the pane's
                         background is Mocha's within 2 s.
Keyboard preview (the mockup's Rules: the arrows preview the theme and move the ring with the focus; Enter keeps it,
Escape goes back)
  T3  preview-no-save    Right: within 2 s the pane shows Catppuccin Macchiato (the card after Mocha) and theme_dark
                         is still catppuccin-mocha.
  T4  enter-saves        Enter: theme_dark catppuccin-macchiato.
  T5  escape-restores    Right (Frappé previewed), then Escape: the pane shows Macchiato again within 2 s, theme_dark
                         is catppuccin-macchiato, and Settings is still open.
Follow the system
  T6  light-stays-light  a click on "Paper" in theme-light: theme "light", theme_light paper-light, the pane shows
                         Paper light. Then a click on Follow the system "Off": theme stays "light" and the pane stays
                         Paper light (today's window writes "dark").
  T7  user-theme         a click on "Gate Dusk": theme "dark", theme_dark "user:gate-dusk", the pane's background
                         #203a30.
Window colour tokens (docs/settings.md, Window colours and Colours and themes)
  T8  token-change       the Background token set to #405060 in its picker: config colors/background "#405060",
                         the pane's background #405060 within 2 s.
  T9  token-reset        its Reset: no colors/background in the file, the pane's background #203a30 again.
Theme files (docs/themes.md, Your own themes)
  T10 save-new           Background #405060 again, then Save as new theme, Name "Gate Saved", File name
                         "gate-saved", Apply: themes/gate-saved.json holds name "Gate Saved", appearance "dark" and
                         background "#405060"; theme_dark "user:gate-saved"; no colors element in the file; the pane
                         still #405060; theme-dark lists "Gate Saved".
  T11 import             Import, Source file gate-dawn.json, File name "gate-dawn", Apply: themes/gate-dawn.json has
                         the source's bytes exactly, theme_light "user:gate-dawn", theme-light lists "Gate Dawn".
  T12 export             Export, Destination file export/gate-saved-copy.json, Apply: that file has the same bytes as
                         the theme in use (themes/gate-saved.json, after T10; T11 selects only the light slot).
  T13 export-no-replace  Export to export/kept.json, which already holds "keep me": it still holds exactly that.
Terminal colour schemes (docs/terminal.md, Colour schemes)
  T14 scheme-list        terminal-schemes lists "Follow the window theme" and the 40 schemes of schemes.json, in
                         that order.
  T15 scheme-choose      a click on "Dracula": terminal_colors holds Dracula's background, foreground, cursor,
                         selection and 16 ANSI colours exactly; within 2 s the ANSI 1 cell is Dracula's ANSI 1 and the
                         pane's background Dracula's background.
  T16 scheme-follow      a click on "Follow the window theme": no terminal_colors in the file (or an empty one), and
                         within 2 s the ANSI 1 cell is the active window theme's ANSI 1.

Theme cards (the mockup's Rules). T17 to T23 run in a window of their own, once with theme dark (Graphite dark) and
once with theme light (Graphite light); sizes in px at scale 1.
  T17 card-size          every card is 87 wide and 69 high (a 79 x 40 preview, 6, a name of one line of 15, 4 round
                         it); a name too long for the line, "Catppuccin Macchiato" too, is cut, not wrapped.
  T18 grid               six across, 89 from one card to the next (10 between the 79 px previews); the 12 dark cards
                         are two rows of six, the 7 light ones six and one, each row under the one before by the
                         tallest card's height in it (8 between), none overlapping.
  T19 preview-colours    each of the window theme's own card, "Ink" and "Catppuccin Mocha" shows its theme: the
                         sidebar colour 3 px into the preview's strip, the background right of the 14 px strip and near
                         its bottom right.
  T20 chosen-ring        in each set only the chosen card ("Graphite" dark, "Graphite" light: the window's slots) is
                         checked, wears the ring (the window theme's ring colour 1 px inside the card's left edge,
                         beside the preview; the ground 3 px in) and has a check; no other card has ring or check.
  T21 hover              the pointer on another card changes that card's preview border and nothing else: the window's
                         pane and the settings file stay.
  T22 tab-stops          each set is one Tab stop: with the keyboard on the dark set's chosen card, one Tab lands on
                         the light set's chosen card, Shift+Tab back.
  T23 plate              the focused card has the plate (the window theme's accent beside its name, 1 px inside its
                         edge), and no other card has; the ring still marks the chosen one.
  T24 arrows             from "Graphite" (dark): Right "Neutral", Down "Catppuccin Macchiato" (six on), Up "Neutral",
                         Home "Graphite", Up "Graphite", End "Gate Dusk", Down "Gate Dusk", Left "Unicorn Vomit". Each
                         step the ring and focus are on that card and nothing is saved.
  T25 narrow             a 640 x 480 window: four across, every preview at least 79 wide, nothing past the panel.
  T26 preview-still      from "Graphite" (dark), Right then Down preview "Neutral" and "Catppuccin Macchiato": after each
                         step the rows showing "Reset to default" are exactly those that showed it before the first
                         step (a preview changes nothing saved; the gate's own config already sets command_input and
                         theme away from their defaults, so those rows show it throughout), and the first dark card's
                         box top (y) is exactly what it was before the first step (nothing appears above the grid to
                         push it down).
  T27 imported-scheme-list  after `boltty-cli import-colors` imports "Gate Mint", terminal-schemes lists "Follow the
                         window theme", "Gate Mint", then the 40 built-in schemes in order; clicking "Follow the window
                         theme" clears terminal_colors and clicking "Gate Mint" writes its 20 colours back.

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults,
one per area (a boltty built with the control-faults feature; the run ends with "fault run: failed checks"):
  --fault theme-choice-not-applied   a chosen theme is written but the window keeps its colours: T2 fails
  --fault preview-saves              Down and Up write the highlighted theme to the file: T3 fails
  --fault follow-off-forces-dark     Follow the system Off writes theme "dark": T6 fails
  --fault color-reset-dead           Reset draws but changes nothing: T9 fails
  --fault export-overwrites          Export replaces an existing file: T13 fails
  --fault scheme-not-applied         a chosen scheme is written but the pane keeps its colours: T15 fails
  --fault theme-cards-wide           the cards are wider than a sixth of the content: T17 fails
  --fault theme-grid-five            five cards across: T18 fails
  --fault theme-preview-current      every preview is drawn in the window theme's colours: T19 fails
  --fault theme-ring-missing         the chosen card has its check but no ring: T20 fails
  --fault theme-hover-previews       the pointer previews the theme under it: T21 fails
  --fault theme-every-card-stops     Tab stops on every card: T22 fails
  --fault theme-focus-ring           the focused card wears a second ring instead of the plate: T23 fails
  --fault theme-down-one             Down moves one card instead of a row: T24 fails
  --fault theme-narrow-six           a narrow window keeps six across: T25 fails
  --fault reset-counts-preview       a previewed theme counts as a change, so its row shows "Reset to default": T26 fails
  --fault imported-schemes-ignored   terminal-schemes lists only built-in schemes and ignores imported ones: T27 fails
"""

import itertools
import json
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
import chrome_harness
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
ONLY = set(arg("--only", "").split(",")) - {""}

THEMES = REPO / "assets/themes"
SCHEMES = json.loads((REPO / "assets/terminal-schemes/schemes.json").read_text(encoding="utf-8"))
PICKER_DARK = [
    "graphite-dark", "neutral-dark", "zinc-dark", "ink", "stone-dark", "paper-dark", "catppuccin-mocha",
    "catppuccin-macchiato", "catppuccin-frappe", "ai-bedazzled", "unicorn-vomit",
]
PICKER_LIGHT = [
    "graphite-light", "neutral-light", "zinc-light", "stone-light", "paper-light", "catppuccin-latte",
    "unicorn-tears",
]
LIVE_SECONDS = 2.0
SETTLE = 1.5
PIXEL_TOLERANCE = 3
ABSENT = [0, 0, 0, 0]
DUSK_BACKGROUND = "#203a30"
DAWN_BACKGROUND = "#f0e0d0"
# Settings' scrim: black at 45 % over the window behind it (Y31; the strength is the maintainer's call of 2026-11-26).
SCRIM_DIM = 0.45
TOKEN_COLOUR = "#405060"
CARD_KIND = "theme-card"
CARD_WIDTH, PREVIEW, COLUMN_PITCH = 87, (79, 40), 89

NAMES = {
    "T1": "lists",
    "T2": "choose-dark",
    "T3": "preview-no-save",
    "T4": "enter-saves",
    "T5": "escape-restores",
    "T6": "light-stays-light",
    "T7": "user-theme",
    "T8": "token-change",
    "T9": "token-reset",
    "T10": "save-new",
    "T11": "import",
    "T12": "export",
    "T13": "export-no-replace",
    "T14": "scheme-list",
    "T15": "scheme-choose",
    "T16": "scheme-follow",
    "T17": "card-size",
    "T18": "grid",
    "T19": "preview-colours",
    "T20": "chosen-ring",
    "T21": "hover",
    "T22": "tab-stops",
    "T23": "plate",
    "T24": "arrows",
    "T25": "narrow",
    "T26": "preview-still",
    "T27": "imported-scheme-list",
}

results = {}


def wanted(number):
    return not ONLY or number in ONLY


def check(number, passed, why=""):
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def wait_for(test, seconds):
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


def theme_json(theme_id):
    return json.loads((THEMES / f"{theme_id}.json").read_text(encoding="utf-8"))


def rgb(hex_colour):
    return [int(hex_colour[i : i + 2], 16) for i in (1, 3, 5)]


def near(pixel, hex_colour):
    return max(abs(a - b) for a, b in zip(pixel, rgb(hex_colour))) <= PIXEL_TOLERANCE


# ---------------------------------------------------------------- the file


def config_root(path):
    try:
        return ET.parse(path).getroot()
    except (ET.ParseError, OSError):
        return None


def config_text(path, key):
    root = config_root(path)
    found = root.find(key) if root is not None else None
    return (found.text or "").strip() if found is not None else None


def config_colour(path, token):
    root = config_root(path)
    found = root.find(f"colors/{token}") if root is not None else None
    return (found.text or "").strip().lower() if found is not None else None


def terminal_colors(path):
    """config.xml's terminal_colors as a dict (ansi as a list), or {} when it is missing or empty."""
    root = config_root(path)
    found = root.find("terminal_colors") if root is not None else None
    if found is None:
        return {}
    out = {}
    for child in found:
        if child.tag == "ansi":
            out["ansi"] = [(c.text or "").strip().lower() for c in child]
        else:
            out[child.tag] = (child.text or "").strip().lower()
    return out


# ---------------------------------------------------------------- the window


class RecordReader:
    """The control record read as it grows: each look reads only what the window wrote since the last one and keeps
    the latest screen line per screen and landmark line per name and index. The record of a long run grows to tens
    of megabytes, and parsing all of it for every look (chrome_harness.RealWindow.records) made one run take hours."""

    def __init__(self, path):
        self.path, self.offset, self.rest = path, 0, b""
        self.screens, self.landmarks = {}, {}

    def update(self):
        try:
            with open(self.path, "rb") as stream:
                stream.seek(self.offset)
                data = stream.read()
        except OSError:
            return
        self.offset += len(data)
        lines = (self.rest + data).split(b"\n")
        self.rest = lines.pop()  # a line the window is still writing
        for raw in lines:
            try:
                line = json.loads(raw)
            except ValueError:
                continue
            if line.get("record") == "screen":
                self.screens[line.get("screen")] = line
            elif line.get("record") == "landmark":
                self.landmarks[(line.get("name"), line.get("index", 0))] = line

    def screen(self, name):
        self.update()
        return self.screens.get(name)

    def landmark_box(self, name, index=0):
        self.update()
        line = self.landmarks.get((name, index))
        return line.get("box") if line else None


def read_incrementally(win):
    """Points the window's record lookups at a RecordReader."""
    reader = RecordReader(win.record_path)
    win.screen = reader.screen
    win.landmark_box = reader.landmark_box




def landmark(win, name, index=0):
    return win.landmark_box(name, index)


def shown(box):
    return bool(box) and box != ABSENT


def pane_shows(win, hex_colour):
    """Whether the pane's background shows `hex_colour`. While Settings is open its scrim (black at SCRIM_DIM over
    the whole window) lies over the pane, so the colour expected there is the theme's darkened by that much; the
    expected value is scaled, not the reading, so the tolerance stays PIXEL_TOLERANCE."""
    want = rgb(hex_colour)
    if shown(landmark(win, "settings-scrim")):
        want = [round(channel * (1 - SCRIM_DIM)) for channel in want]
    pixel = pane_background(win)
    return max(abs(a - b) for a, b in zip(pixel, want)) <= PIXEL_TOLERANCE


def pane_background(win):
    x, y, w, h = landmark(win, "pane")
    return win.shot("bg")[y + h - 30, x + w - 30].tolist()


def ansi1_cell(win):
    """The colour of the newest ANSI-background-1 sample the gate printed (ten cells of `\\033[41m`): the lowest
    horizontal run in the pane, at least eight cells long, of one colour that is not the pane's background. Found in
    the pixels rather than from a row number, because block headers in Classic mode take rows of their own."""
    pane = win.panes()[0]
    columns = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)["cols"]
    least = int(8 * landmark(win, "pane-text")[2] / columns)
    x, y, w, h = landmark(win, "pane")
    region = win.shot("ansi1")[y : y + h, x : x + w].astype(int)
    background = region[h - 30, w - 30]
    for row in range(h - 1, -1, -1):
        line = region[row]
        coloured = np.abs(line - background).max(axis=1) > 40
        if coloured.sum() < least:
            continue
        # Runs of one colour: a new run starts wherever a pixel differs from the one before it.
        starts = np.concatenate(([0], np.flatnonzero(np.abs(np.diff(line, axis=0)).max(axis=1) > 2) + 1, [w]))
        for start, end in zip(starts[:-1], starts[1:]):
            if end - start >= least and coloured[start]:
                return line[start].tolist()
    raise Fail("no ANSI 1 sample found in the pane")

def settings_line(win):
    return win.screen("settings") or {}


def settings_open(win):
    return shown(landmark(win, "settings-panel")) and bool(settings_line(win).get("controls"))


def open_settings(win):
    if not settings_open(win):
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+comma")
        if not wait_for(lambda: settings_open(win), LIVE_SECONDS):
            raise Fail("Ctrl+, did not open Settings")


def close_settings(win):
    for _ in range(3):
        if not settings_open(win):
            break
        win.key("Escape")
        wait_for(lambda: not settings_open(win), 1.0)
    win.away()


def controls(win):
    return settings_line(win).get("controls", [])


def find_here(win, test):
    return next((c for c in controls(win) if test(c) and c.get("visible", True) is not False), None)


def scroll_top(win):
    return (settings_line(win).get("scroll") or {}).get("top")


def wheel_page(win, notches, down):
    """Turns the wheel over Settings; returns whether the page moved (its scroll position changed)."""
    before = scroll_top(win)
    x, y, w, h = landmark(win, "settings-panel")
    win.wheel(x + w // 2, y + h // 2, notches, down=down)
    time.sleep(0.15)
    return scroll_top(win) != before


def to_top(win):
    for _ in range(200):
        if not scroll_top(win) or not wheel_page(win, 5, down=False):
            return


def scan(win, test, collect=None):
    """From the top of the page shown, down to its end: the first control that passes `test` and is in view, or
    None. With `collect`, every list row that passes `test` is added to it on the way, and the scan goes to the
    end."""
    to_top(win)
    for _ in range(400):
        if collect is not None:
            for c in controls(win):
                if test(c) and c.get("label") not in collect:
                    collect.append(c.get("label"))
        else:
            found = find_here(win, test)
            if found is not None:
                return found
        if not wheel_page(win, 2, down=True):
            break
    if collect is None:
        return find_here(win, test)
    return None


def show_page(win, page):
    if settings_line(win).get("page") == page:
        return True
    tab = next((c for c in controls(win) if c.get("group") == "settings-pages" and c.get("label") == page), None)
    if tab is None:
        return False
    win.click_box(tab["box"])
    return wait_for(lambda: settings_line(win).get("page") == page, LIVE_SECONDS)


def locate(win, test, what):
    """The Settings control that passes `test`, wherever it is: the page shown first, then every page in turn, each
    searched from its top to its end, so neither the layout nor where a page was left scrolled matters."""
    open_settings(win)
    shown_page = settings_line(win).get("page")
    pages = [c["label"] for c in controls(win) if c.get("group") == "settings-pages"]
    for page in [shown_page] + [p for p in pages if p != shown_page]:
        if page is not None and not show_page(win, page):
            continue
        found = scan(win, test)
        if found is not None:
            return found
    raise Fail(f"no {what} in Settings")


def click(win, test, what):
    control = locate(win, test, what)
    win.click_box(control["box"])
    return control


def labels(win, group):
    """Every label of the cards or list rows of `group`, in record order: the page that holds the group, read from
    its top to its end."""
    try:
        locate(win, lambda c: c.get("group") == group, f"list {group}")
    except Fail:
        return []
    seen = []
    kind = CARD_KIND if group.startswith("theme-") else "list-row"
    scan(win, lambda c: c.get("group") == group and c.get("kind") == kind, collect=seen)
    return seen


def row(group, label):
    return lambda c: c.get("group") == group and c.get("label") == label


def fill(win, label, text):
    field = locate(win, lambda c: c.get("kind") == "field" and c.get("label") == label, f"field {label!r}")
    win.click_box(field["box"])
    win.key("ctrl+a")
    win.type(text)


def apply_sheet(win):
    click(win, lambda c: c.get("kind") == "button" and c.get("label") == "Apply", "button 'Apply'")


def set_token(win, token, colour):
    click(win, lambda c: c.get("group") == f"color:{token}" and c.get("label") != "Reset", f"the {token} colour")
    time.sleep(0.4)
    win.key("ctrl+a")
    win.type(colour)
    win.key("Return")


# ---------------------------------------------------------------- the checks


def t1(win, path):
    names = lambda ids: [theme_json(i)["name"] for i in ids]
    dark, light = labels(win, "theme-dark"), labels(win, "theme-light")
    want_dark, want_light = names(PICKER_DARK) + ["Gate Dusk"], names(PICKER_LIGHT)
    check("T1", dark == want_dark and light == want_light,
          f"theme-dark {dark} (want {want_dark}); theme-light {light} (want {want_light})")


def chosen(win, path, number, group, label, keys, background, extra=""):
    click(win, row(group, label), f"theme row {label!r}")
    done = wait_for(lambda: all(config_text(path, k) == v for k, v in keys.items())
                    and pane_shows(win, background), LIVE_SECONDS)
    check(number, done, f"after {label!r}: " + ", ".join(f"{k} {config_text(path, k)!r} (want {v!r})" for k, v in keys.items())
          + f"; pane background {pane_background(win)} (want {background}){extra}")


def t2(win, path):
    chosen(win, path, "T2", "theme-dark", "Catppuccin Mocha", {"theme_dark": "catppuccin-mocha", "theme": "dark"},
           theme_json("catppuccin-mocha")["colors"]["background"])


def t3_to_t5(win, path):
    macchiato = theme_json("catppuccin-macchiato")["colors"]["background"]
    frappe = theme_json("catppuccin-frappe")["colors"]["background"]
    open_settings(win)
    win.key("Right")
    shows = wait_for(lambda: pane_shows(win, macchiato), LIVE_SECONDS)
    kept = config_text(path, "theme_dark") == "catppuccin-mocha"
    check("T3", shows and kept, f"after Right the pane background {pane_background(win)} (want Macchiato {macchiato}); "
          f"theme_dark {config_text(path, 'theme_dark')!r} (want 'catppuccin-mocha', unsaved)")
    if wanted("T4"):
        win.key("Return")
        saved = wait_for(lambda: config_text(path, "theme_dark") == "catppuccin-macchiato", LIVE_SECONDS)
        check("T4", saved, f"after Enter theme_dark {config_text(path, 'theme_dark')!r} (want 'catppuccin-macchiato')")
    if wanted("T5"):
        open_settings(win)
        win.key("Right")
        previewed = wait_for(lambda: pane_shows(win, frappe), LIVE_SECONDS)
        win.key("Escape")
        back = wait_for(lambda: pane_shows(win, macchiato), LIVE_SECONDS)
        check("T5", previewed and back and config_text(path, "theme_dark") == "catppuccin-macchiato"
              and settings_open(win),
              f"Right previewed Frappé: {previewed}; after Escape pane background {pane_background(win)} (want "
              f"Macchiato {macchiato}), theme_dark {config_text(path, 'theme_dark')!r}, Settings open "
              f"{settings_open(win)}")


def t6(win, path):
    paper = theme_json("paper-light")["colors"]["background"]
    click(win, row("theme-light", "Paper"), "theme row 'Paper' (light)")
    first = wait_for(lambda: config_text(path, "theme") == "light" and config_text(path, "theme_light") == "paper-light"
                     and pane_shows(win, paper), LIVE_SECONDS)
    if not first:
        check("T6", False, f"after 'Paper': theme {config_text(path, 'theme')!r} (want 'light'), theme_light "
              f"{config_text(path, 'theme_light')!r} (want 'paper-light'), pane background {pane_background(win)} "
              f"(want {paper})")
        return
    click(win, lambda c: c.get("group") == "row:theme" and c.get("label") == "Off", "Follow the system 'Off'")
    time.sleep(LIVE_SECONDS)
    check("T6", config_text(path, "theme") == "light" and pane_shows(win, paper),
          f"after Follow the system Off with Paper light chosen: theme {config_text(path, 'theme')!r} (want 'light'), "
          f"pane background {pane_background(win)} (want {paper})")


def t7(win, path):
    chosen(win, path, "T7", "theme-dark", "Gate Dusk", {"theme_dark": "user:gate-dusk", "theme": "dark"},
           DUSK_BACKGROUND)


def t8(win, path):
    set_token(win, "background", TOKEN_COLOUR)
    done = wait_for(lambda: config_colour(path, "background") == TOKEN_COLOUR
                    and pane_shows(win, TOKEN_COLOUR), LIVE_SECONDS)
    check("T8", done, f"colors/background {config_colour(path, 'background')!r} (want {TOKEN_COLOUR!r}); pane "
          f"background {pane_background(win)} (want {TOKEN_COLOUR})")


def t9(win, path):
    click(win, lambda c: c.get("group") == "color:background" and c.get("kind") == "button"
          and c.get("label") == "Reset", "the background colour's Reset")
    done = wait_for(lambda: config_colour(path, "background") is None
                    and pane_shows(win, DUSK_BACKGROUND), LIVE_SECONDS)
    check("T9", done, f"colors/background {config_colour(path, 'background')!r} (want none); pane background "
          f"{pane_background(win)} (want {DUSK_BACKGROUND})")


def t10(win, path, themes_dir):
    set_token(win, "background", TOKEN_COLOUR)
    wait_for(lambda: config_colour(path, "background") == TOKEN_COLOUR, LIVE_SECONDS)
    click(win, lambda c: c.get("kind") == "button" and c.get("label") == "Save as new theme", "'Save as new theme'")
    fill(win, "Name", "Gate Saved")
    fill(win, "File name", "gate-saved")
    apply_sheet(win)
    saved = themes_dir / "gate-saved.json"

    def done():
        try:
            data = json.loads(saved.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return False
        return (data.get("name") == "Gate Saved" and data.get("appearance") == "dark"
                and str(data.get("colors", {}).get("background", "")).lower() == TOKEN_COLOUR
                and config_text(path, "theme_dark") == "user:gate-saved"
                and config_root(path) is not None and config_root(path).find("colors/background") is None
                and pane_shows(win, TOKEN_COLOUR))

    ok = wait_for(done, LIVE_SECONDS)
    listed = "Gate Saved" in labels(win, "theme-dark") if ok else False
    check("T10", ok and listed, f"themes/gate-saved.json {'exists' if saved.exists() else 'missing'}; theme_dark "
          f"{config_text(path, 'theme_dark')!r} (want 'user:gate-saved'); colors/background "
          f"{config_colour(path, 'background')!r} (want none); pane background {pane_background(win)}; listed {listed}")


def t11(win, path, themes_dir, source):
    click(win, lambda c: c.get("kind") == "button" and c.get("label") == "Import", "'Import'")
    fill(win, "Source file", str(source))
    fill(win, "File name", "gate-dawn")
    apply_sheet(win)
    copy = themes_dir / "gate-dawn.json"
    ok = wait_for(lambda: copy.exists() and copy.read_bytes() == source.read_bytes()
                  and config_text(path, "theme_light") == "user:gate-dawn", LIVE_SECONDS)
    listed = "Gate Dawn" in labels(win, "theme-light") if ok else False
    check("T11", ok and listed, f"themes/gate-dawn.json {'has the source bytes' if copy.exists() and copy.read_bytes() == source.read_bytes() else 'missing or different'}; "
          f"theme_light {config_text(path, 'theme_light')!r} (want 'user:gate-dawn'); listed {listed}")


def export_to(win, target):
    click(win, lambda c: c.get("kind") == "button" and c.get("label") == "Export", "'Export'")
    fill(win, "Destination file", str(target))
    apply_sheet(win)


def t12(win, path, themes_dir, out_dir):
    target = out_dir / "gate-saved-copy.json"
    export_to(win, target)
    source = themes_dir / "gate-saved.json"
    ok = wait_for(lambda: target.exists() and source.exists() and target.read_bytes() == source.read_bytes(),
                  LIVE_SECONDS)
    check("T12", ok, f"export/gate-saved-copy.json {'exists' if target.exists() else 'missing'}, "
          f"{'same bytes as' if ok else 'not the bytes of'} themes/gate-saved.json")


def t13(win, path, out_dir):
    target = out_dir / "kept.json"
    target.write_text("keep me", encoding="utf-8")
    export_to(win, target)
    time.sleep(LIVE_SECONDS)
    close_settings(win)
    check("T13", target.read_text(encoding="utf-8") == "keep me",
          f"export/kept.json now holds {target.read_text(encoding='utf-8')[:60]!r} (want 'keep me')")


def t14(win, path):
    got = labels(win, "terminal-schemes")
    want = ["Follow the window theme"] + [s["name"] for s in SCHEMES]
    check("T14", got == want, f"terminal-schemes lists {len(got)} rows {got[:4]}... (want {len(want)}: {want[:4]}...)")


def scheme_sample(win):
    close_settings(win)
    win.send(0, "printf '\\033[41m          \\033[0m\\n'\n")
    time.sleep(1.0)


def t15(win, path):
    dracula = next(s for s in SCHEMES if s["id"] == "dracula")
    scheme_sample(win)
    click(win, row("terminal-schemes", "Dracula"), "scheme 'Dracula'")
    want = {k: dracula[k].lower() for k in ("background", "foreground", "cursor", "selection")}
    want["ansi"] = [c.lower() for c in dracula["ansi"]]
    written = wait_for(lambda: terminal_colors(path) == want, LIVE_SECONDS)
    close_settings(win)
    shows = wait_for(lambda: near(ansi1_cell(win), dracula["ansi"][1])
                     and pane_shows(win, dracula["background"]), LIVE_SECONDS)
    check("T15", written and shows, f"terminal_colors {'is' if written else 'is not'} Dracula's 20 colours "
          f"({terminal_colors(path) or 'none'}); ANSI 1 cell {ansi1_cell(win)} (want {dracula['ansi'][1]}); pane "
          f"background {pane_background(win)} (want {dracula['background']})")


def active_ansi1(path, themes_dir):
    mode = config_text(path, "theme") or "system"
    slot = config_text(path, "theme_light" if mode == "light" else "theme_dark") or "graphite-dark"
    if slot.startswith("user:"):
        data = json.loads((themes_dir / f"{slot[5:]}.json").read_text(encoding="utf-8"))
    else:
        data = theme_json(slot)
    return data["ansi"][1]


def t16(win, path, themes_dir):
    scheme_sample(win)
    click(win, row("terminal-schemes", "Follow the window theme"), "'Follow the window theme'")
    cleared = wait_for(lambda: terminal_colors(path) == {}, LIVE_SECONDS)
    close_settings(win)
    want = active_ansi1(path, themes_dir)
    shows = wait_for(lambda: near(ansi1_cell(win), want), LIVE_SECONDS)
    check("T16", cleared and shows, f"terminal_colors {terminal_colors(path) or 'none'} (want none); ANSI 1 cell "
          f"{ansi1_cell(win)} (want the window theme's {want})")


IMPORTED_SCHEME = {
    "name": "Gate Mint",
    "background": "#102018",
    "foreground": "#d8f0e0",
    "cursorColor": "#88ffcc",
    "selectionBackground": "#204030",
    "black": "#102018",
    "red": "#d04050",
    "green": "#40c070",
    "yellow": "#d0b040",
    "blue": "#4080d0",
    "purple": "#a060c0",
    "cyan": "#40b0b0",
    "white": "#c0d8c8",
    "brightBlack": "#405848",
    "brightRed": "#f06070",
    "brightGreen": "#60e090",
    "brightYellow": "#f0d060",
    "brightBlue": "#60a0f0",
    "brightPurple": "#c080e0",
    "brightCyan": "#60d0d0",
    "brightWhite": "#e8fff0",
}


def t27(win, path, work):
    cli = APP.parent / "boltty-cli"
    if not cli.is_file():
        found = shutil.which("boltty-cli")
        cli = Path(found) if found else cli
    source = work / "Gate Mint.json"
    source.write_text(json.dumps(IMPORTED_SCHEME, indent=2) + "\n", encoding="utf-8")
    run = subprocess.run(
        [str(cli), "import-colors", "--config", str(path), str(source)],
        capture_output=True,
        text=True,
        check=False,
    )
    if run.returncode != 0:
        check("T27", False, f"boltty-cli import-colors exited {run.returncode}: {run.stderr.strip()}")
        return
    saved = path.parent / "terminal-schemes" / "Gate Mint.json"
    if not saved.is_file():
        check("T27", False, f"import-colors did not save {saved}")
        return
    want_list = ["Follow the window theme", "Gate Mint"] + [s["name"] for s in SCHEMES]
    listed = wait_for(lambda: labels(win, "terminal-schemes") == want_list, LIVE_SECONDS)
    if not listed:
        got = labels(win, "terminal-schemes")
        check("T27", False, f"terminal-schemes lists {got[:4]}... (want {want_list[:4]}...)")
        return
    click(win, row("terminal-schemes", "Follow the window theme"), "'Follow the window theme'")
    wait_for(lambda: terminal_colors(path) == {}, LIVE_SECONDS)
    click(win, row("terminal-schemes", "Gate Mint"), "scheme 'Gate Mint'")
    want_colors = {
        "background": IMPORTED_SCHEME["background"],
        "foreground": IMPORTED_SCHEME["foreground"],
        "cursor": IMPORTED_SCHEME["cursorColor"],
        "selection": IMPORTED_SCHEME["selectionBackground"],
        "ansi": [
            IMPORTED_SCHEME[k]
            for k in (
                "black", "red", "green", "yellow", "blue", "purple", "cyan", "white",
                "brightBlack", "brightRed", "brightGreen", "brightYellow",
                "brightBlue", "brightPurple", "brightCyan", "brightWhite",
            )
        ],
    }
    applied = wait_for(lambda: terminal_colors(path) == want_colors, LIVE_SECONDS)
    close_settings(win)
    check(
        "T27",
        applied,
        f"clicking imported scheme 'Gate Mint' wrote {terminal_colors(path) or 'none'} (want {want_colors})",
    )


# ---------------------------------------------------------------- the cards


def cards(win, group):
    """The cards of `group` on Appearance, scrolled so that all of them are in view, in record order."""
    open_settings(win)
    if not show_page(win, "Appearance"):
        raise Fail("Settings has no Appearance page")
    found = []
    for direction in (None, True, False):
        if direction is None:
            to_top(win)
        for _ in range(60):
            found = [c for c in controls(win) if c.get("group") == group and c.get("kind") == CARD_KIND]
            if found and all(c.get("visible", True) is not False for c in found):
                win.away()
                time.sleep(0.4)
                return [c for c in controls(win) if c.get("group") == group and c.get("kind") == CARD_KIND]
            if direction is None or not wheel_page(win, 1, down=direction):
                break
    raise Fail(f"{len(found)} {CARD_KIND} controls in {group}, not all in view together")


def named(found, label):
    card = next((c for c in found if c.get("label") == label), None)
    if card is None:
        raise Fail(f"no card {label!r} among {[c.get('label') for c in found]}")
    return card


def pixel(image, x, y):
    return image[y, x, :3].astype(int).tolist()


def differ(a, b):
    return max(abs(p - q) for p, q in zip(a, b))


# Every card's height: a 79 x 40 preview, 6, a one-line name of 15, 4 round it.
CARD_HEIGHT = 69


def card_size(win, wrong, theme):
    for group in ("theme-dark", "theme-light"):
        for card in cards(win, group):
            _, _, w, h = card["box"]
            name = card.get("label")
            if abs(w - CARD_WIDTH) > 1 or abs(h - CARD_HEIGHT) > 1:
                wrong.append(f"{theme} {name}: card {w}x{h}")
            if card.get("tooltip") != name:
                wrong.append(f"{theme} {name}: tooltip {card.get('tooltip')!r}")


def grid_of(found, columns, wrong, what):
    boxes = [c["box"] for c in found]
    rows = [boxes[i : i + columns] for i in range(0, len(boxes), columns)]
    first = rows[0]
    if len(first) < min(columns, len(boxes)) or any(abs(b[1] - first[0][1]) > 1 for b in first):
        wrong.append(f"{what}: first row tops {[b[1] for b in first]}")
    steps = {b[0] - a[0] for a, b in itertools.pairwise(first)}
    if any(abs(step - COLUMN_PITCH) > 1 for step in steps):
        wrong.append(f"{what}: columns {sorted(steps)} apart, want {COLUMN_PITCH}")
    for above, below in itertools.pairwise(rows):
        if abs(below[0][0] - first[0][0]) > 1:
            wrong.append(f"{what}: a row starts at x {below[0][0]}, the first at {first[0][0]}")
        pitch = below[0][1] - above[0][1]
        tallest = max(b[3] for b in above)
        if abs(pitch - tallest) > 1:
            wrong.append(f"{what}: next row {pitch} down, want {tallest} (the tallest card, 8 between previews)")


def grid(win, wrong, theme):
    for group, count in (("theme-dark", 12), ("theme-light", 7)):
        found = cards(win, group)
        if len(found) != count:
            wrong.append(f"{theme} {group}: {len(found)} cards, want {count}")
            continue
        grid_of(found, 6, wrong, f"{theme} {group}")


def preview_colours(win, wrong, theme):
    own = {"dark": "graphite-dark", "light": "graphite-light"}[theme]
    wanted_ids = {"theme-dark": ["ink", "catppuccin-mocha"], "theme-light": []}
    wanted_ids[f"theme-{theme}"].insert(0, own)
    for group, ids in wanted_ids.items():
        if not ids:
            continue
        found = cards(win, group)
        image = np.asarray(win.shot("previews"))
        for theme_id in ids:
            data = theme_json(theme_id)
            x, y = (v + 4 for v in named(found, data["name"])["box"][:2])
            for what, point, token in (("strip", (x + 3, y + 20), "sidebar"),
                                       ("beside the strip", (x + 17, y + 3), "background"),
                                       ("bottom right", (x + PREVIEW[0] - 6, y + PREVIEW[1] - 5), "background")):
                got = pixel(image, *point)
                if not near(got, data["colors"][token]):
                    wrong.append(f"{theme} {data['name']} {what}: {got}, want {data['colors'][token]}")


def ground_of(image, found):
    """The panel's own colour, beside the name of a card that is neither chosen nor focused (the last one)."""
    x, y, _, _ = found[-1]["box"]
    return pixel(image, x + 1, y + 60)


def ring_state(image, card):
    x, y, _, _ = card["box"]
    return pixel(image, x + 1, y + 24), pixel(image, x + 3, y + 24), pixel(image, x + 1, y + 60)


def chosen_ring(win, wrong, theme):
    ring = theme_json(f"graphite-{theme}")["colors"]["ring"]
    for group in ("theme-dark", "theme-light"):
        found = cards(win, group)
        chosen_name = theme_json("graphite-dark" if group == "theme-dark" else "graphite-light")["name"]
        checked = [c.get("label") for c in found if c.get("checked")]
        if checked != [chosen_name]:
            wrong.append(f"{theme} {group}: checked {checked}, want [{chosen_name!r}]")
        marks = [c.get("label") for c in found if shown(c.get("check"))]
        if marks != [chosen_name]:
            wrong.append(f"{theme} {group}: checks on {marks}, want [{chosen_name!r}]")
        image = np.asarray(win.shot("ring"))
        ground = ground_of(image, found)
        for card in found:
            edge, gap, _ = ring_state(image, card)
            if card.get("label") == chosen_name:
                if not near(edge, ring) or differ(gap, ground) > PIXEL_TOLERANCE:
                    wrong.append(f"{theme} {chosen_name}: ring {edge} (want {ring}), gap {gap} (ground {ground})")
            elif differ(edge, ground) > PIXEL_TOLERANCE:
                wrong.append(f"{theme} {card.get('label')}: {edge} where a ring would be, ground {ground}")


def hover(win, path, wrong, theme):
    found = cards(win, "theme-dark")
    card = named(found, "Zinc")
    before = np.asarray(win.shot("rest")).astype(int)
    pane = pane_background(win)
    keys = (config_text(path, "theme"), config_text(path, "theme_dark"))
    x, y, w, _ = card["box"]
    win.move(x + w // 2, y + 24)
    time.sleep(1.0)
    after = np.asarray(win.shot("hover")).astype(int)
    if differ(pixel(before, x + 4, y + 24), pixel(after, x + 4, y + 24)) <= PIXEL_TOLERANCE:
        wrong.append(f"{theme}: the hovered card's preview border does not change")
    if differ(pane_background(win), pane) > PIXEL_TOLERANCE:
        wrong.append(f"{theme}: hover changed the window ({pane} to {pane_background(win)})")
    if (config_text(path, "theme"), config_text(path, "theme_dark")) != keys:
        wrong.append(f"{theme}: hover saved a theme")
    win.away()


def focused(win):
    line = settings_line(win)
    return next((c for c in line.get("controls", []) if c.get("id") == line.get("focus")), None) or {}


def focus_dark_set(win):
    """The keyboard on the dark set, reached by Tab so that no card is chosen on the way."""
    cards(win, "theme-dark")
    for _ in range(80):
        win.key("Tab")
        time.sleep(0.1)
        if focused(win).get("group") == "theme-dark":
            return focused(win)
    raise Fail("Tab does not reach the dark theme cards")


def tab_stops(win, wrong, theme):
    first = focus_dark_set(win)
    dark = theme_json("graphite-dark")["name"]
    if first.get("label") != dark:
        wrong.append(f"{theme}: Tab lands on {first.get('label')!r}, want the chosen {dark!r}")
    win.key("Tab")
    time.sleep(0.4)
    then = focused(win)
    light = theme_json("graphite-light")["name"]
    if (then.get("group"), then.get("label")) != ("theme-light", light):
        wrong.append(f"{theme}: one Tab on from there: {then.get('group')} {then.get('label')!r}, "
                     f"want theme-light {light!r}")
    win.key("shift+Tab")
    time.sleep(0.4)
    back = focused(win)
    if (back.get("group"), back.get("label")) != ("theme-dark", dark):
        wrong.append(f"{theme}: Shift+Tab: {back.get('group')} {back.get('label')!r}")


def plate(win, wrong, theme):
    focus_dark_set(win)
    time.sleep(0.6)
    colors = theme_json(f"graphite-{theme}")["colors"]
    found = [c for c in controls(win) if c.get("group") == "theme-dark" and c.get("kind") == CARD_KIND]
    image = np.asarray(win.shot("plate"))
    ground = ground_of(image, found)
    held = focused(win).get("label")
    for card in found:
        if card.get("visible", True) is False:
            continue
        edge, _, beside = ring_state(image, card)
        if card.get("label") == held:
            if not near(beside, colors["accent"]):
                wrong.append(f"{theme} {held}: {beside} beside the name, want the plate {colors['accent']}")
            if not near(edge, colors["ring"]):
                wrong.append(f"{theme} {held}: no ring on the chosen, focused card ({edge})")
        elif differ(beside, ground) > PIXEL_TOLERANCE:
            wrong.append(f"{theme} {card.get('label')}: {beside} beside the name, ground {ground}")


ARROWS = (("Right", "Neutral"), ("Down", "Catppuccin Macchiato"), ("Up", "Neutral"), ("Home", "Graphite"),
          ("Up", "Graphite"), ("End", "Gate Dusk"), ("Down", "Gate Dusk"), ("Left", "Unicorn Vomit"))


def arrows(win, path, wrong):
    focus_dark_set(win)
    keys = (config_text(path, "theme"), config_text(path, "theme_dark"))
    for key, label in ARROWS:
        win.key(key)
        time.sleep(0.5)
        held = focused(win)
        checked = [c.get("label") for c in controls(win) if c.get("group") == "theme-dark" and c.get("checked")]
        if held.get("label") != label or checked != [label]:
            wrong.append(f"{key}: focus {held.get('label')!r}, ring {checked}, want {label!r}")
            break
    if (config_text(path, "theme"), config_text(path, "theme_dark")) != keys:
        wrong.append("the arrows saved a theme")
    win.key("Escape")


PREVIEW_STEPS = (("Right", "Neutral"), ("Down", "Catppuccin Macchiato"))


def preview_still(win, path, wrong):
    """T26: previewing with the arrows shows no "Reset to default" and does not move the grid."""
    focus_dark_set(win)

    def first_top():
        dark = [c for c in controls(win) if c.get("group") == "theme-dark" and c.get("kind") == CARD_KIND]
        return dark[0]["box"][1] if dark else None

    def resets():
        return sorted(str(c.get("group")) for c in controls(win) if c.get("label") == "Reset to default")

    before = first_top()
    resets_before = resets()
    for key, label in PREVIEW_STEPS:
        win.key(key)
        time.sleep(0.5)
        held = focused(win).get("label")
        if held != label:
            wrong.append(f"{key}: the keyboard is on {held!r}, want {label!r}")
            break
        now = resets()
        if now != resets_before:
            wrong.append(f"{key} (previewing {label!r}): \"Reset to default\" shows in {now}, before {resets_before}")
        top = first_top()
        if top != before:
            wrong.append(f"{key} (previewing {label!r}): the first dark card's top is {top}, was {before}")
    win.key("Escape")


def card_window(theme, steps):
    """Runs `steps(win, path, theme)` in a window of its own with `theme` chosen."""
    work = Path(tempfile.mkdtemp(prefix="boltty-theme-cards-"))
    box = {}
    try:
        win = SideWindow(work, APP, {}, fault=FAULT, keep=KEEP, config_file=config_writer(box, theme))
        try:
            read_incrementally(win)
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE)
            steps(win, win.config_path, theme)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def guarded(number, wrong, step, *args):
    if not wanted(number):
        return
    try:
        step(*args)
    except (Fail, KeyError, IndexError, TypeError, ValueError, StopIteration, OSError) as error:
        wrong[number].append(f"stopped: {error}")


def card_checks():
    numbers = [f"T{n}" for n in range(17, 27)]
    if not any(wanted(n) for n in numbers):
        return
    wrong = {n: [] for n in numbers}

    def look(win, path, theme):
        for number, step, args in (("T17", card_size, ()), ("T18", grid, ()), ("T19", preview_colours, ()),
                                   ("T20", chosen_ring, ())):
            guarded(number, wrong, step, win, wrong[number], theme, *args)
        guarded("T21", wrong, hover, win, path, wrong["T21"], theme)
        guarded("T22", wrong, tab_stops, win, wrong["T22"], theme)
        guarded("T23", wrong, plate, win, wrong["T23"], theme)
        if theme == "dark":
            guarded("T24", wrong, arrows, win, path, wrong["T24"])
            guarded("T26", wrong, preview_still, win, path, wrong["T26"])

    for theme in ("dark", "light"):
        try:
            card_window(theme, look)
        except Fail as error:
            for number in numbers:
                if number != "T25":
                    wrong[number].append(f"{theme}: {error}")
    if wanted("T25"):

        def narrow(win, _path, _theme):
            found = cards(win, "theme-light")
            grid_of(found, 4, wrong["T25"], "640 x 480")
            panel = landmark(win, "settings-panel")
            small = [c["box"][2] for c in found if c["box"][2] < CARD_WIDTH - 1]
            if small:
                wrong["T25"].append(f"cards {small} wide, a preview under 79")
            past = [c["label"] for c in found if c["box"][0] + c["box"][2] > panel[0] + panel[2]]
            if past:
                wrong["T25"].append(f"past the panel: {past}")

        before = chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 640, 480
        try:
            card_window("dark", narrow)
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            wrong["T25"].append(f"stopped: {error}")
        finally:
            chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = before
    for number in numbers:
        if wanted(number):
            check(number, not wrong[number], "; ".join(wrong[number][:8]))


# ---------------------------------------------------------------- running it


def theme_file(base, name, appearance, background):
    data = theme_json(base)
    data["name"] = name
    data["appearance"] = appearance
    data["colors"]["background"] = background
    return json.dumps(data, indent=2) + "\n"


def config_writer(work_box, theme="dark"):
    text = (
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n  <restore_layout>false</restore_layout>\n"
        "  <animations>false</animations>\n"
        "  <cursor_blink>off</cursor_blink>\n  <command_input>classic</command_input>\n"
        f"  <theme>{theme}</theme>\n  <theme_dark>graphite-dark</theme_dark>\n"
        "  <theme_light>graphite-light</theme_light>\n</boltty>\n"
    )

    def write(folder):
        config = folder / "config" / "boltty"
        themes = config / "themes"
        themes.mkdir(parents=True, exist_ok=True)
        (themes / "gate-dusk.json").write_text(
            theme_file("graphite-dark", "Gate Dusk", "dark", DUSK_BACKGROUND), encoding="utf-8")
        (folder / "gate-dawn.json").write_text(
            theme_file("paper-light", "Gate Dawn", "light", DAWN_BACKGROUND), encoding="utf-8")
        (folder / "export").mkdir(exist_ok=True)
        path = folder / "config.xml"
        path.write_text(text, encoding="utf-8")
        work_box.update(themes=themes, dawn=folder / "gate-dawn.json", export=folder / "export")
        return path

    return write


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    card_checks()
    main_checks = [n for n in NAMES if int(n[1:]) <= 16 or n == "T27"]
    if not any(wanted(n) for n in main_checks):
        return finish()
    work = Path(tempfile.mkdtemp(prefix="boltty-themes-"))
    box = {}
    try:
        try:
            win = SideWindow(work, APP, {}, fault=FAULT, keep=KEEP, config_file=config_writer(box))
        except Fail as error:
            for number in main_checks:
                if wanted(number):
                    check(number, False, f"the window did not start: {error}")
            return finish()
        try:
            read_incrementally(win)
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE)
            path = win.config_path
            steps = [
                ("T1", lambda: t1(win, path)),
                ("T2", lambda: t2(win, path)),
                ("T3", lambda: t3_to_t5(win, path)),
                ("T6", lambda: t6(win, path)),
                ("T7", lambda: t7(win, path)),
                ("T8", lambda: t8(win, path)),
                ("T9", lambda: t9(win, path)),
                ("T10", lambda: t10(win, path, box["themes"])),
                ("T11", lambda: t11(win, path, box["themes"], box["dawn"])),
                ("T12", lambda: t12(win, path, box["themes"], box["export"])),
                ("T13", lambda: t13(win, path, box["export"])),
                ("T14", lambda: t14(win, path)),
                ("T15", lambda: t15(win, path)),
                ("T16", lambda: t16(win, path, box["themes"])),
                ("T27", lambda: t27(win, path, work)),
            ]
            for number, step in steps:
                group = ("T3", "T4", "T5") if number == "T3" else (number,)
                if not any(wanted(n) for n in group):
                    continue
                try:
                    step()
                except (Fail, KeyError, IndexError, TypeError, ValueError, StopIteration, OSError) as error:
                    for n in group:
                        if n not in results and wanted(n):
                            check(n, False, f"stopped: {error}")
                    try:
                        close_settings(win)
                    except Fail:
                        pass
        finally:
            for number in main_checks:
                if wanted(number) and number not in results:
                    check(number, False, "not reached")
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    return finish()


def finish():
    expected = [n for n in NAMES if wanted(n)]
    passed = all(results.get(n) for n in expected)
    if FAULT:
        print(f"fault run: failed checks {[n for n in expected if not results.get(n)]}", flush=True)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
