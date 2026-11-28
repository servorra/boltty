#!/usr/bin/env python3
"""Gate for choosing themes and colours in Settings: the theme lists, Follow the system, the keyboard preview, window
colour tokens, theme files (save, export, import) and terminal colour schemes.

Usage: gate_themes.py [--app PATH] [--fault NAME] [--keep] [--only T1,T2,...]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb at scale 1 in the side
tabs harness (scripts/side-tabs/side_window.py), Classic input, one pane, with a config.xml and a themes folder the
gate writes. Nothing depends on where a control sits: every control is found in the control record by kind, group and
label, on whichever Settings page lists it (the gate shows each page in turn and scrolls it with the wheel until the
control is listed and visible), so the gate holds for today's tabs and cards and for the 2026-11-04 mockup's layout.

What the record must name (the contract for the window):

  theme lists      kind "list-row", group "theme-dark" or "theme-light", label the theme's name from its JSON file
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
  T1  lists              theme-dark lists the 11 dark built-ins in PICKER_DARK order, then "Gate Dusk"; theme-light
                         lists the 7 light built-ins in PICKER_LIGHT order. Nothing else, nothing twice.
  T2  choose-dark        a click on "Catppuccin Mocha": theme_dark catppuccin-mocha, theme "dark", and the pane's
                         background is Mocha's within 2 s.
Keyboard preview (docs/settings.md, Appearance: "Down and Up move a highlight ... preview it in the window behind
Settings without saving; Enter saves the highlighted row; Escape puts the saved theme back")
  T3  preview-no-save    Down: within 2 s the pane shows Catppuccin Macchiato (the row after Mocha) and theme_dark
                         is still catppuccin-mocha.
  T4  enter-saves        Enter: theme_dark catppuccin-macchiato.
  T5  escape-restores    Down (Frappé previewed), then Escape: the pane shows Macchiato again within 2 s, theme_dark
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

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults,
one per area (a boltty-gpui built with the control-faults feature; the run ends with "fault run: failed checks"):
  --fault theme-choice-not-applied   a chosen theme is written but the window keeps its colours: T2 fails
  --fault preview-saves              Down and Up write the highlighted theme to the file: T3 fails
  --fault follow-off-forces-dark     Follow the system Off writes theme "dark": T6 fails
  --fault color-reset-dead           Reset draws but changes nothing: T9 fails
  --fault export-overwrites          Export replaces an existing file: T13 fails
  --fault scheme-not-applied         a chosen scheme is written but the pane keeps its colours: T15 fails
"""

import json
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
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))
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
    """Every label of the list rows of `group`, in record order: the page that holds the group, read from its top
    to its end."""
    try:
        locate(win, lambda c: c.get("group") == group, f"list {group}")
    except Fail:
        return []
    seen = []
    scan(win, lambda c: c.get("group") == group and c.get("kind") == "list-row", collect=seen)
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
    win.key("Down")
    shows = wait_for(lambda: pane_shows(win, macchiato), LIVE_SECONDS)
    kept = config_text(path, "theme_dark") == "catppuccin-mocha"
    check("T3", shows and kept, f"after Down the pane background {pane_background(win)} (want Macchiato {macchiato}); "
          f"theme_dark {config_text(path, 'theme_dark')!r} (want 'catppuccin-mocha', unsaved)")
    if wanted("T4"):
        win.key("Return")
        saved = wait_for(lambda: config_text(path, "theme_dark") == "catppuccin-macchiato", LIVE_SECONDS)
        check("T4", saved, f"after Enter theme_dark {config_text(path, 'theme_dark')!r} (want 'catppuccin-macchiato')")
    if wanted("T5"):
        open_settings(win)
        win.key("Down")
        previewed = wait_for(lambda: pane_shows(win, frappe), LIVE_SECONDS)
        win.key("Escape")
        back = wait_for(lambda: pane_shows(win, macchiato), LIVE_SECONDS)
        check("T5", previewed and back and config_text(path, "theme_dark") == "catppuccin-macchiato"
              and settings_open(win),
              f"Down previewed Frappé: {previewed}; after Escape pane background {pane_background(win)} (want "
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


# ---------------------------------------------------------------- running it


def theme_file(base, name, appearance, background):
    data = theme_json(base)
    data["name"] = name
    data["appearance"] = appearance
    data["colors"]["background"] = background
    return json.dumps(data, indent=2) + "\n"


def config_writer(work_box):
    text = (
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n  <restore_layout>false</restore_layout>\n"
        "  <animations>false</animations>\n  <startup_animation>false</startup_animation>\n"
        "  <cursor_blink>off</cursor_blink>\n  <command_input>classic</command_input>\n"
        "  <theme>dark</theme>\n  <theme_dark>graphite-dark</theme_dark>\n"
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
    work = Path(tempfile.mkdtemp(prefix="boltty-themes-"))
    box = {}
    try:
        try:
            win = SideWindow(work, APP, {}, fault=FAULT, keep=KEEP, config_file=config_writer(box))
        except Fail as error:
            for number in NAMES:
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
            for number in NAMES:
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
