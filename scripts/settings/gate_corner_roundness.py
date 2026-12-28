#!/usr/bin/env python3
"""Gate for Settings > Appearance > Corner roundness: the row, the radius of every control and card at each step, the
pixels, what must not change, Default as it was, live change, reset, an unknown value, other scales and the focus ring.

Usage: gate_corner_roundness.py [--app PATH] [--old PATH] [--fault NAME] [--keep] [--only K1,K2,...]
                                [--scene NAME,...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb in the side tabs harness
(scripts/side-tabs/side_window.py), with the agent view's fake agent, the AI help gates' fake model server and the
editor gates' fake language server where a check needs their screens. --old is a boltty built without the
setting, for K4. --scene limits K2 and K9 to the named scenes, for finding a failure; a run with it never prints PASS.

The table (logical px; `base` is the radius the element has today):

  base  Square  Subtle  Default  Round
     5       0       3        5      8
     6       0       3        6      9
     8       0       4        8     12
    10       0       5       10     15
    12       0       6       12     18

At Default the radius is exactly `base` at every scale. At the other steps it is whole device pixels, half rounded up:
floor(base x factor x scale + 0.5) / scale, factors 0, 0.5 and 1.5. It is never more than half the box's shorter side.
Switches and sliders stay pills (half their height) at every step.

What the window must provide (the contract):

  control lines  every control of every screen line gains "radius": the radius it was painted with, logical px
  surface lines  every other rounded element writes, whenever it is drawn and has changed,
                 {"record": "surface", "name": N, "index": I, "radius": R, "box": [x, y, w, h]} (device px; I counts
                 the surfaces of one name from 0; one that is no longer drawn is written once with box [0, 0, 0, 0]).
                 Where only the top or the bottom corners are round, R is theirs. N and base:
                   5  tab-number, pane-icon
                   6  tooltip, swatch, block-badge, compose-find, fact-chip (the folder, branch and shell chips)
                   8  app-menu, font-menu, line-style-menu, model-menu, project-switcher, tab-switcher, history-panel
                      (for these seven: each row's wrapper, which draws the highlight; the card round them is
                      `popover`), open-file, switcher (the segmented controls' tray outside Settings), settings-pill
                      (the tray in Settings), block-card, block-actions, editor-find, editor-popup, help-card,
                      editor-goto, side-tree-head, session-icon, theme-preview (a theme card's miniature, one line per
                      card drawn)
                  10  popover, close-question, about, first-start, agent-card (the corner cards and their "+N more"),
                      agent-view-card (every card of the agent view: edit, tool, question, your prompt, queued),
                      agent-prompt, compose-box, compose-spell, side-card
                  12  settings-panel

Control kinds and base: button-small, button-bar, button, button-large, icon-button, tab, field, list-row,
palette-row, agent-row 8; chip, menu-item, icon-button-inline, editor-bar-item, segment, card-button 6; switch,
slider: pills.

Checks (each prints "PASS Kn name" or "FAIL Kn name: why"):

  K1  row          a fresh config: Appearance has the row corner_roundness after "theme", four segments Square,
                   Subtle, Default, Round from left to right, Default checked, the row unchanged, no key written.
  K2  table        at each of the four steps, set in the file, every control and surface of every scene has the table's
                   radius, and each scene draws the kinds and surfaces listed for it in SCENES.
  K3  pixels       at each step, measured from the pixels of a white theme with black borders (within 1 device px):
                   a Settings tray and its checked segment, the close question's card and its primary button, the app
                   menu's highlighted row, the frame of a block card, and on Appearance a theme card three ways: the
                   plate of the dark card the keyboard is on (base 8, its bottom-left corner, which the miniature and
                   the ring do not reach), the edge of another card's miniature (base 8)
                   and the chosen theme's ring, which stands 4 outside its miniature: the miniature's radius + 4, and
                   square at Square (0, 8, 12 and 16 at the four steps). (The Settings panel is not measured: its
                   columns paint over its corners.)
  K4  default      with no key, --app draws what --old draws, and so does the key "default": scales 1 and 1.5, the
                   main window (split, block card, side tabs, tab numbers), the palette, the app menu, the close
                   question, the compose box and Settings' General page; every pixel, the status line and block
                   durations left out.
  K5  stays        at Square and Round, pixel for pixel as at Default: the terminal panes and the divider between
                   them, the side tabs' tree lines, a tab's state dot, the editor's unsaved dot, the window's corners.
  K6  live         a click on Round: within 2 s the radii are Round's and the file holds "round"; the file edited to
                   "square": within 2 s the radii are Square's, in the record and in the pixels.
  K7  reset        a changed row has "Reset to default"; it, and "Reset page to defaults", each remove the key and
                   bring Default's radii back.
  K8  unknown      "huge" beside tab_style horizontal: Default's radii, top tabs, no error banner, the notice
                   NOTICE exactly, once on stderr.
  K9  device-px    Subtle and Round at scales 1.5 and 2: every radius times the scale is whole and the formula's.
  K10 ring         the focus ring round a button has the button's radius plus its width at each step, and is square
                   at Square (pixels of the ring's outer corner).
  K11 switches     at each step the switch and the slider record half their height, and the switch's track measures
                   as a pill.
  K12 side-live    side tabs in two tabs, one of them with two panes, first with the tree's lines, then as cards: the
                   file is edited to square, round and default while nothing else happens (no key, click, pointer move,
                   focus change or output). Each time, within 2 s and still 1.5 s later, the tab rows, side-tree-head,
                   session-icon, pane-icon and side-card have the step's radius, and the side tabs' picture has changed
                   and is, pixel for pixel, the one they show after the window has lost the focus and got it back, which
                   draws every row anew. The pointer stays outside the window.

Planted faults (a boltty built with the control-faults feature; the run ends with "fault run: failed checks
[...]"; the check named must be among them):

  corner-default-not-checked      K1    no segment is checked while the key is absent
  corner-literal                  K2    the compose box keeps 10 at every step
  corner-kind-missed              K2    chips (kind chip and the fact chips) keep 6
  corner-record-only              K3    the record gives the step's radius, the paint stays Default's
  theme-card-fixed-radius         K3    a theme card's body is painted at 8 at every step, its record right
  corner-default-rounds           K4    Default rounds to device pixels as the other steps do
  corner-default-off-by-one       K4    Default draws cards and buttons 1 px rounder
  corner-scales-dots              K5    state dots and the unsaved dot take the scaled radius
  corner-scales-tree-lines        K5    the tree lines' turn radius is scaled
  corner-not-live                 K6    a change applies only to a new window
  corner-reset-writes-default     K7    reset writes "default" instead of removing the key
  corner-bad-value-is-config-error K8   an unknown value is a config error
  corner-bad-silent               K8    an unknown value falls back with no notice
  corner-subtle-floor             K9    halves are rounded down
  corner-logical-rounding         K9    rounded to whole logical, not device, pixels
  corner-ring-round               K10   the ring keeps its own width as radius at Square
  corner-pill-scaled              K11   switches and sliders follow the step
  corner-step-unseen              K12   the side tabs are not told of a new step
"""

import contextlib
import json
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
for folder in ("side-tabs", "window-chrome", "agent-view", "ai-help", "editor"):
    sys.path.insert(0, str(SCRIPTS / folder))
sys.path.insert(0, str(SCRIPTS))

import chrome_harness
import gate_ai_help as ai_kit
import make_corpora
import tree_lines
from agent_kit import FAKE as FAKE_AGENT
from agent_kit import PYTHON
from boltty_gate_app import pin_binaries
from chrome_harness import Fail, until
from chrome_pixels import corner_area_radius, interior_mode
from pane_gate_kit import AGENT, BASE_CONFIG, PaneWindow, need, shown, wait
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP_ARGUMENT = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
OLD_ARGUMENT = arg("--old")
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = set(arg("--only", "").split(",")) - {""}
ONLY_SCENES = set(arg("--scene", "").split(",")) - {""}

KEY = "corner_roundness"
STEPS = ("square", "subtle", "default", "round")
FACTOR = {"square": 0.0, "subtle": 0.5, "default": 1.0, "round": 1.5}
LABELS = ["Square", "Subtle", "Default", "Round"]
NOTICE = 'corner_roundness: unknown value "huge", using Default (square, subtle, default or round)'
LIVE = 2.0
PIXEL_RADIUS_TOLERANCE = 1.0

KIND_BASE = {
    **dict.fromkeys(
        ("button-small", "button-bar", "button", "button-large", "icon-button", "tab", "field", "list-row",
         "palette-row", "agent-row", "theme-card"),
        8,
    ),
    **dict.fromkeys(("chip", "menu-item", "icon-button-inline", "editor-bar-item", "segment", "card-button"), 6),
}
PILLS = ("switch", "slider")
SURFACE_BASE = {
    **dict.fromkeys(("tab-number", "pane-icon"), 5),
    **dict.fromkeys(("tooltip", "swatch", "block-badge", "compose-find", "fact-chip"), 6),
    **dict.fromkeys(
        ("app-menu", "font-menu", "line-style-menu", "model-menu", "project-switcher", "tab-switcher",
         "history-panel", "open-file", "switcher", "settings-pill", "block-card", "block-actions", "editor-find",
         "editor-goto", "editor-popup", "help-card", "side-tree-head", "session-icon", "theme-preview"),
        8,
    ),
    **dict.fromkeys(
        ("popover", "close-question", "about", "first-start", "agent-card", "agent-view-card", "agent-prompt",
         "compose-box", "compose-spell", "side-card"),
        10,
    ),
    "settings-panel": 12,
}

# A theme in which fills stand far from what is behind them, so a corner can be measured from its pixels.
WHITE = {
    "sidebar": "#ffffff", "background": "#ffffff", "card": "#ffffff", "muted": "#808080", "foreground": "#000000",
    "muted_foreground": "#404040", "accent": "#000000", "pressed": "#000000", "border": "#ffffff",
    "input": "#ffffff", "ring": "#000000", "primary": "#000000", "primary_foreground": "#ffffff",
    "sidebar_accent": "#ffffff", "ok": "#006000", "err": "#900000", "agent": "#000090",
    "primary_pressed": "#000000",
}
# The same with black borders: outlines can be measured, and a control's own border is part of its filled shape.
OUTLINED = {**WHITE, "border": "#000000", "input": "#000000"}

AFF = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwzqx\n"
WORDS = ("the", "fix", "word", "in", "find", "bar")
DICTIONARY = {"dict/en_US.dic": f"{len(WORDS)}\n" + "".join(f"{w}\n" for w in WORDS), "dict/en_US.aff": AFF}


def table(base, step, scale=1.0):
    """The table's radius in logical px for an element whose radius today is `base`."""
    if step == "default":
        return float(base)
    return math.floor(base * FACTOR[step] * scale + 0.5) / scale


def clamped(radius, box, scale):
    return min(radius, min(box[2], box[3]) / scale / 2)


def want_radius(kind_or_name, base_table, step, box, scale):
    if base_table is KIND_BASE and kind_or_name in PILLS:
        return min(box[2], box[3]) / scale / 2
    return clamped(table(base_table[kind_or_name], step, scale), box, scale)


# ---------------------------------------------------------------- the record


def read_record(path):
    out = []
    try:
        data = Path(path).read_bytes()
    except OSError:
        return out
    for raw in data.split(b"\n"):
        try:
            out.append(json.loads(raw))
        except ValueError:
            continue
    return out


def drawn_elements(lines):
    """(what, name, table, box, radius) of every control and surface the record lines give a box to."""
    for line in lines:
        if line.get("record") == "screen":
            for control in line.get("controls", []):
                box = control.get("box") or [0, 0, 0, 0]
                # A box that starts at the window's edge is one scrolled partly out of it: its size is not the control's.
                if box[2] > 0 and box[3] > 0 and box[0] > 0 and box[1] > 0:
                    yield "control", control.get("kind"), KIND_BASE, box, control.get("radius")
        elif line.get("record") == "surface":
            box = line.get("box") or [0, 0, 0, 0]
            if box[2] > 0 and box[3] > 0:
                yield "surface", line.get("name"), SURFACE_BASE, box, line.get("radius")


def radius_problems(lines, step, scale=1.0, whole=False):
    """What differs from the table in these record lines, one sentence per kind of difference."""
    found = {}
    for what, name, base_table, box, radius in drawn_elements(lines):
        if name not in base_table and not (what == "control" and name in PILLS):
            found.setdefault((what, name), f"{what} {name!r} is not in the table")
            continue
        want = want_radius(name, base_table, step, box, scale)
        # Where half the box limits the radius, the measured box is only as exact as its device pixels.
        limited = name not in PILLS and table(base_table[name], step, scale) > min(box[2], box[3]) / scale / 2 + 0.01
        slack = 0.5 / scale + 0.01 if limited else 0.01
        if not isinstance(radius, (int, float)):
            found.setdefault((what, "none"), f"{what} {name} has no radius")
        elif abs(radius - want) > slack:
            found.setdefault((what, name), f"{what} {name} radius {radius:g}, want {want:g} (box {box[2]}x{box[3]})")
        elif whole and step != "default" and name not in PILLS and not limited and abs(radius * scale - round(radius * scale)) > 0.01:
            found.setdefault((what, name), f"{what} {name} radius {radius:g} is not whole device px at {scale:g}")
    return list(found.values())


def seen_names(lines):
    kinds, surfaces = set(), set()
    for what, name, *_ in drawn_elements(lines):
        (kinds if what == "control" else surfaces).add(name)
    return kinds, surfaces


def screens(win):
    latest = {}
    for line in win.records():
        if line.get("record") == "screen":
            latest[line.get("screen")] = line
    return latest


def find_control(win, test):
    """The first control of any screen's latest line that passes `test`."""
    for line in screens(win).values():
        for control in line.get("controls", []):
            box = control.get("box") or [0, 0, 0, 0]
            if box[2] > 0 and test(control):
                return control
    return None


def landmarks(win, name):
    latest = {}
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == name:
            latest[line.get("index", 0)] = line
    return [latest[index] for index in sorted(latest) if shown(latest[index])]


def landmark(win, name):
    lines = landmarks(win, name)
    return lines[0] if lines else None


def labelled(label=None, group=None, kind=None):
    return lambda c: (
        (label is None or c.get("label") == label)
        and (group is None or c.get("group") == group)
        and (kind is None or c.get("kind") == kind)
    )


# ---------------------------------------------------------------- windows


class Run:
    """The gate's scratch folder and pinned programs."""

    def __init__(self):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-corner-"))
        (self.app,) = pin_binaries([APP_ARGUMENT], self.work / "pin")
        self.old = None
        if OLD_ARGUMENT:
            (self.old,) = pin_binaries([Path(OLD_ARGUMENT).resolve()], self.work / "old-pin")
        self.count = 0

    def folder(self):
        self.count += 1
        path = self.work / str(self.count)
        path.mkdir()
        return path


@contextlib.contextmanager
def logical_size(width, height):
    before = chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H
    chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = width, height
    try:
        yield
    finally:
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = before


def scale_env(scale):
    return {} if scale == 1 else {"GPUI_X11_SCALE_FACTOR": f"{scale:g}"}


def step_config(step, **config):
    """`config` with the step's key; no key for None."""
    return {**config, **({} if step is None else {KEY: step})}


@contextlib.contextmanager
def window(run, config, *, scale=1, app=None, files=None, prompt=True, fault=True, dictionary=False, folder=None):
    """A PaneWindow (stand-in programs, JSON settings file) of 1200 x 800 logical px at `scale`."""
    if folder is None:
        folder = run.folder()
    else:
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir()
    if dictionary:
        config = {**config, "compose_dictionary_dir": str(folder / "scale-1/home/dict")}
        files = {**DICTIONARY, **(files or {})}
    with logical_size(round(1200 * scale), round(800 * scale)):
        win = PaneWindow(folder, app or run.app, config, fault=FAULT if fault else None, keep=KEEP, files=files,
                         extra_env=scale_env(scale))
    try:
        if prompt:
            need(wait(win.at_prompt, 20), "the command input takes the keys")
        time.sleep(1.0)
        yield win
    finally:
        try:
            win.close()
        finally:
            if not KEEP:
                shutil.rmtree(folder, ignore_errors=True)


class Seen:
    """What one scene drew: its record lines and the steps that did not show what they were to show."""

    def __init__(self):
        self.lines, self.missing = [], []

    def step(self, what, test, seconds=5.0, settle=0.8):
        if not wait(test, seconds):
            self.missing.append(what)
            return False
        time.sleep(settle)
        return True

    def take(self, win):
        self.lines += read_record(win.record_path)


def escape(win, times=1):
    for _ in range(times):
        win.key("Escape")
        time.sleep(0.5)


def run_command(win, command, seen):
    before = len(landmarks(win, "block-card"))
    win.type(command)
    win.key("Return")
    seen.step(f"a block card for {command!r}", lambda: len(landmarks(win, "block-card")) > before)


def open_app_menu(win, seen):
    button = find_control(win, labelled("Boltty menu"))
    if button is None:
        seen.missing.append("the Boltty menu button")
        return False
    win.click_box(button["box"])
    return seen.step("the app menu", lambda: find_control(win, labelled(group="app-menu", kind="menu-item")))


def split_pane(win, seen):
    win.key("ctrl+shift+d")
    seen.step("two panes", lambda: len(landmarks(win, "pane")) >= 2, 10)


# ---------------------------------------------------------------- the scenes of K2 and K9


def scene_main(run, step, scale, seen):
    config = step_config(step, tab_style="vertical", block_style="cards")
    with window(run, config, scale=scale) as win:
        run_command(win, "echo one", seen)
        card = landmark(win, "block-card")
        if card:
            x, y, w, h = card["box"]
            win.move(x + w // 3, y + h // 2)
            seen.step("the block's actions", lambda: landmark(win, "block-actions"))
        button = find_control(win, labelled("Line style"))
        if button:
            x, y, w, h = button["box"]
            win.move(x + w // 2, y + h // 2)
            time.sleep(2.0)
        else:
            seen.missing.append("the Line style button, for its tooltip")
        win.away()
        split_pane(win, seen)
        win.open_tab()
        win.x("keydown", "ctrl")
        try:
            seen.step("tab numbers while Ctrl is held", lambda: landmarks(win, "tab-number"))
        finally:
            win.x("keyup", "ctrl")
        time.sleep(0.5)
        seen.take(win)


def scene_cards(run, step, scale, seen):
    config = step_config(step, tab_style="vertical", side_tab_lines="cards")
    with window(run, config, scale=scale) as win:
        win.open_tab()
        seen.take(win)


def scene_menus(run, step, scale, seen):
    config = step_config(step, tab_style="vertical", tools_panel="on")
    with window(run, config, scale=scale) as win:
        win.type("echo history-one")
        win.key("Return")
        time.sleep(1.5)
        if open_app_menu(win, seen):
            win.key("Down")
            time.sleep(0.5)
            escape(win)
        if open_app_menu(win, seen):
            about = find_control(win, labelled("About Boltty", "app-menu"))
            if about:
                win.click_box(about["box"])
            seen.step("About", lambda: landmark(win, "about"))
            escape(win)
        win.key("ctrl+shift+p")
        seen.step("the palette", lambda: find_control(win, labelled(kind="palette-row")))
        escape(win)
        win.key("ctrl+alt+p")
        seen.step("the project switcher", lambda: landmarks(win, "project-switcher-row"))
        escape(win)
        button = find_control(win, labelled("Files line style"))
        if button:
            win.click_box(button["box"])
            seen.step("the line style menu", lambda: find_control(win, labelled("Quiet", kind="menu-item")))
            escape(win)
        else:
            seen.missing.append("the Files line style button")
        win.open_tab()
        win.x("keydown", "ctrl")
        try:
            win.key("Tab")
            seen.step("the tab switcher", lambda: landmarks(win, "tab-switcher-row"))
        finally:
            win.x("keyup", "ctrl")
        time.sleep(0.8)
        win.key("ctrl+r")
        seen.step("the history panel", lambda: landmark(win, "history-panel"))
        escape(win)
        win.key("ctrl+shift+o")
        seen.step("Open file", lambda: landmark(win, "open-file"))
        escape(win)
        x, y, w, h = win.pane_box()
        win.right_click(x + w // 2, y + h // 3)
        seen.step("the pane's context menu", lambda: (screens(win).get("context-menu") or {}).get("controls"))
        escape(win)
        seen.take(win)


def settings_button(win, key):
    found = win.settings_row(key)
    if not found:
        return None
    return next((c for c in found[1] if c.get("kind") == "button"), None)


def scene_settings(run, step, scale, seen):
    config = step_config(step, tab_style="vertical", block_style="cards")
    with window(run, config, scale=scale) as win:
        win.open_settings("General")
        button = settings_button(win, "tools_panel_side")
        if button:
            win.click_box(button["box"])
            seen.step("the tools panel side menu", lambda: (screens(win).get("model-menu") or {}).get("controls"))
            escape(win)
        else:
            seen.missing.append("the tools_panel_side button")
        win.open_settings("Appearance")
        button = settings_button(win, "font_family")
        if button:
            win.click_box(button["box"])
            seen.step("the font menu", lambda: (screens(win).get("font-menu") or {}).get("controls"))
            escape(win)
        else:
            seen.missing.append("the font_family button")
        for key in ("theme", "opacity"):
            if not win.settings_row(key):
                seen.missing.append(f"the {key} row")
        reset = find_control(win, labelled("Reset page to defaults"))
        if reset:
            win.click_box(reset["box"])
            seen.step("the reset question", lambda: find_control(win, labelled("Reset page")))
            escape(win)
        else:
            seen.missing.append("'Reset page to defaults'")
        win.open_settings("Terminal")
        seen.take(win)


def ask_to_close(win, seen):
    win.start("rawprog")
    win.key("ctrl+shift+w")
    return seen.step("the close question", lambda: landmark(win, "close-question"))


def scene_close(run, step, scale, seen):
    with window(run, step_config(step), scale=scale) as win:
        ask_to_close(win, seen)
        seen.take(win)


def scene_compose(run, step, scale, seen):
    with window(run, step_config(step), scale=scale, dictionary=True) as win:
        win.start(AGENT)
        win.key("ctrl+shift+Return")
        seen.step("the compose box", lambda: landmark(win, "compose-box"))
        win.type("fix the zzqz")
        if seen.step("the misspelled word's mark", lambda: landmarks(win, "compose-mark")):
            x, y, w, h = landmarks(win, "compose-mark")[0]["box"]
            win.right_click(x + w // 2, y + h // 2)
            seen.step("the spelling menu", lambda: find_control(win, labelled(group="compose-suggestions")))
            escape(win)
        win.key("ctrl+f")
        seen.step("the compose box's find", lambda: (landmark(win, "compose-box") or {}).get("find") is not None)
        seen.take(win)


EDITOR_CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
    "tab_groups": "none",
}


def scene_editor(run, step, scale, seen):
    """A Rust file of the editor gates' project with the fake language server: completion, then find."""
    folder = run.folder()
    fake = SCRIPTS / "editor/fake_lsp_server.py"
    server = {"command": [str(fake), "--scenario", "basic", "--log", str(folder / "fake.log")],
              "root_markers": ["Cargo.toml"]}
    config = step_config(step, **EDITOR_CONFIG, language_servers={"rust": server})
    # The editor gates' window: 2000 x 1000, so that the pane, the editor and the tools panel all fit.
    with logical_size(2000, 1000):
        win = chrome_harness.RealWindow(scale, folder, run.app, config, FAULT, KEEP)
    try:
        shutil.copytree(make_corpora.corpora() / "proj", win.work / "home/HIH/proj", symlinks=True)
        time.sleep(1.0)
        win.type("cd proj/src")
        win.key("Return")
        if seen.step("main.rs in the Files tree", lambda: find_control(win, labelled("main.rs", kind="list-row")), 10):
            row = find_control(win, labelled("main.rs", kind="list-row"))
            x, y, w, h = row["box"]
            win.move(x + w // 2, y + h // 2)
            win.x("click", "1")
            if seen.step("main.rs in the editor", lambda: landmark(win, "editor-text"), 8, 2.0):
                win.key("ctrl+End")
                time.sleep(0.5)
                win.type("al")
                seen.step("the completion list", lambda: landmark(win, "editor-completion"))
                escape(win)
                win.key("ctrl+f")
                seen.step("the editor's find", lambda: landmark(win, "editor-find"))
                escape(win)
                win.key("ctrl+g")
                seen.step("the editor's go to line", lambda: landmark(win, "editor-goto"))
        seen.take(win)
    finally:
        win.close()
        if not KEEP:
            shutil.rmtree(folder, ignore_errors=True)


def start_agent(win, pane, scenario, log):
    win.owner.call(3, "agent_tool_set", tab_id=pane, name="claude")
    argv = [PYTHON, str(FAKE_AGENT), "--scenario", scenario, "--log", str(log)]
    win.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(win.work / "home/HIH"))
    time.sleep(1.5)
    win.owner.call(4, "agent_prompt", tab_id=pane, text="go")


def scene_agent(run, step, scale, seen):
    """A question from an agent out of sight raises a corner card; its pane then shows the agent view's cards."""
    with window(run, step_config(step, tab_style="vertical"), scale=scale) as win:
        win.new_tab()
        start_agent(win, win.pane_of(0), "ask-edit", win.work / "agent-1.log")
        seen.step("a corner card for the tab out of sight", lambda: landmarks(win, "event-card"), 10)
        win.show_tab(0)
        seen.step("the agent view's cards", lambda: landmarks(win, "agent-card"), 10)
        seen.step("the agent's prompt box", lambda: landmark(win, "agent-prompt"))
        win.show_tab(1)
        start_agent(win, win.pane_of(1), "tool-output", win.work / "agent-2.log")
        seen.step("a tool row", lambda: find_control(win, labelled(kind="agent-row")), 10)
        seen.take(win)


def scene_help(run, step, scale, seen):
    extra = "" if step is None else f"  <{KEY}>{step}</{KEY}>\n"
    with logical_size(round(1200 * scale), round(800 * scale)):
        context = ai_kit.AiWindow(run.app, scenario="explain", fault=FAULT, keep=KEEP, extra_config=extra,
                                  extra_env=scale_env(scale))
        win = context.__enter__()
    try:
        try:
            ai_kit.focus_composer(win)
            win.type("why did the build fail")
            win.key("Return")
            seen.step("the answer's command cards", lambda: landmarks(win, "help-card"), 15)
        except Fail as error:
            seen.missing.append(str(error))
        seen.take(win)
    finally:
        context.__exit__(None, None, None)


def scene_first_start(run, step, scale, seen):
    folder = run.folder()
    config = step_config(step, **{k: v for k, v in BASE_CONFIG.items() if k != "agents"})
    with logical_size(round(1200 * scale), round(800 * scale)):
        win = SideWindow(folder, run.app, config, fault=FAULT, extra_env=scale_env(scale), keep=KEEP, ask_ai=True)
    try:
        seen.step("the first-start card", lambda: landmark(win, "ai-first-start"), 15)
        seen.take(win)
    finally:
        win.close()
        if not KEEP:
            shutil.rmtree(folder, ignore_errors=True)


# name: (scene, control kinds it must draw, surfaces it must draw)
SCENES = {
    "main": (scene_main, {"icon-button", "list-row", "segment"},
             {"block-card", "block-badge", "block-actions", "tooltip", "tab-number", "pane-icon", "side-tree-head",
              "session-icon", "fact-chip", "switcher"}),
    "cards": (scene_cards, {"list-row"}, {"side-card"}),
    "menus": (scene_menus, {"menu-item", "palette-row", "field", "button"},
              {"popover", "app-menu", "about", "project-switcher", "line-style-menu", "tab-switcher",
               "history-panel", "open-file"}),
    "settings": (scene_settings,
                 {"switch", "slider", "segment", "field", "list-row", "button", "button-small", "theme-card"},
                 {"settings-panel", "settings-pill", "swatch", "model-menu", "font-menu", "popover", "theme-preview"}),
    "close": (scene_close, {"button"}, {"close-question"}),
    "compose": (scene_compose, {"field", "icon-button"}, {"compose-box", "compose-find", "compose-spell"}),
    "editor": (scene_editor, {"tab", "editor-bar-item", "field"}, {"editor-popup", "editor-find", "editor-goto"}),
    "agent": (scene_agent, {"agent-row", "button"}, {"agent-view-card", "agent-prompt", "agent-card"}),
    "help": (scene_help, {"button-small"}, {"help-card"}),
    "first-start": (scene_first_start, {"button"}, {"first-start"}),
}


def play(run, name, step, scale=1, whole=False):
    """What scene `name` shows wrong at this step and scale."""
    scene, kinds, surfaces = SCENES[name]
    seen = Seen()
    try:
        scene(run, step, scale, seen)
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, AssertionError) as error:
        seen.missing.append(f"stopped: {error}")
    wrong = [f"not shown: {what}" for what in seen.missing]
    drawn_kinds, drawn_surfaces = seen_names(seen.lines)
    if kinds - drawn_kinds:
        wrong.append(f"no control of kind {sorted(kinds - drawn_kinds)}")
    if surfaces - drawn_surfaces:
        wrong.append(f"no surface line for {sorted(surfaces - drawn_surfaces)}")
    wrong += radius_problems(seen.lines, step or "default", scale, whole)
    return [f"{name} {step} x{scale:g}: " + "; ".join(wrong[:8])] if wrong else []


def scene_names():
    return [name for name in SCENES if not ONLY_SCENES or name in ONLY_SCENES]


def k2(run):
    wrong = []
    for step in STEPS:
        for name in scene_names():
            wrong += play(run, name, step)
    return wrong


def k9(run):
    wrong = []
    names = [name for name in scene_names() if name in ("main", "settings", "cards")]
    for scale in (1.5, 2):
        for step in ("subtle", "round"):
            for name in names:
                wrong += play(run, name, step, scale, whole=True)
    return wrong


# ---------------------------------------------------------------- K1, K6, K7, K8: the setting itself


def corner_row(win, wrong, what):
    win.open_settings("Appearance")
    found = win.settings_row(KEY)
    if not found:
        wrong.append(f"{what}no row for {KEY} on Appearance")
        return None, []
    line, controls = found
    segments = sorted((c for c in controls if c.get("kind") == "segment"), key=lambda c: c["box"][0])
    return line, segments


def checked(segments):
    return [c.get("label") for c in segments if c.get("checked")]


def k1(run):
    wrong = []
    with window(run, {}) as win:
        line, segments = corner_row(win, wrong, "")
        if line:
            if [c.get("label") for c in segments] != LABELS:
                wrong.append(f"segments {[c.get('label') for c in segments]}, want {LABELS}")
            if checked(segments) != ["Default"]:
                wrong.append(f"checked {checked(segments)}, want ['Default']")
            if line.get("changed"):
                wrong.append("the row is marked changed")
            rows = {r.get("key"): r.get("index", 0) for r in landmarks(win, "settings-row")}
            theme = next((r for r in win.records() if r.get("record") == "landmark"
                          and r.get("name") == "settings-row" and r.get("key") == "theme"), None)
            if theme is None or rows.get(KEY, -1) <= theme.get("index", 0):
                wrong.append("the row does not follow the theme rows")
        if KEY in win.config_values():
            wrong.append(f"opening Settings wrote {KEY} {win.config_values()[KEY]!r}")
    return wrong


def settings_radii(win, step):
    """What differs from the table in the latest Settings screen line and the latest panel surface."""
    lines = win.records()
    screen = next((r for r in reversed(lines) if r.get("record") == "screen" and r.get("screen") == "settings"), None)
    panel = next((r for r in reversed(lines) if r.get("record") == "surface" and r.get("name") == "settings-panel"
                  and any(r.get("box") or [])), None)
    if screen is None or panel is None:
        return ["no Settings screen line" if screen is None else "no settings-panel surface line"]
    return radius_problems([screen, panel], step)


def edit_config(win, change):
    values = win.config_values()
    change(values)
    Path(win.config_path).write_text(json.dumps(values), encoding="utf-8")


def k6(run):
    wrong = []
    with window(run, {"theme": "light", "colors": WHITE}) as win:
        line, segments = corner_row(win, wrong, "")
        if not line:
            return wrong
        rounder = next((c for c in segments if c.get("label") == "Round"), None)
        if rounder is None:
            return [*wrong, "no Round segment"]
        win.click_box(rounder["box"])
        if not wait(lambda: not settings_radii(win, "round"), LIVE):
            wrong.append(f"2 s after Round: {settings_radii(win, 'round')[:3]}")
        if not wait(lambda: win.config_values().get(KEY) == "round", LIVE):
            wrong.append(f"the file holds {win.config_values().get(KEY)!r}, want 'round'")
        win.away()
        edit_config(win, lambda values: values.update({KEY: "square"}))
        if not wait(lambda: not settings_radii(win, "square"), LIVE):
            wrong.append(f"2 s after the file said square: {settings_radii(win, 'square')[:3]}")
        time.sleep(0.5)
        found = tray_and_segment(win)
        if not found:
            return [*wrong, "no Blocks row to measure"]
        win.away()
        time.sleep(0.5)
        got = measure_tray(win.shot("k6"), found[0], found[2])
        if got is None or got > PIXEL_RADIUS_TOLERANCE:
            wrong.append(f"the Settings tray's corner measures {got} after the edit, want 0")
    return wrong


def k7(run):
    wrong = []
    with window(run, {KEY: "round"}) as win:
        for what, group, label in (("Reset to default", f"row:{KEY}", "Reset to default"),
                                   ("Reset page to defaults", "settings-page", "Reset page to defaults")):
            line, segments = corner_row(win, wrong, f"{what}: ")
            if not line:
                return wrong
            if not line.get("changed") or checked(segments) != ["Round"]:
                wrong.append(f"{what}: changed {line.get('changed')}, checked {checked(segments)}, want Round")
            button = find_control(win, labelled(label, group))
            if button is None:
                return [*wrong, f"no {label!r} button"]
            win.click_box(button["box"])
            if label == "Reset page to defaults":
                if not wait(lambda: find_control(win, labelled("Reset page")), 3):
                    return [*wrong, "Reset page to defaults asks nothing"]
                win.click_box(find_control(win, labelled("Reset page"))["box"])
            if not wait(lambda: KEY not in win.config_values(), LIVE):
                wrong.append(f"{what}: the file still holds {KEY} {win.config_values().get(KEY)!r}")
            time.sleep(0.8)
            if settings_radii(win, "default"):
                wrong.append(f"{what}: {settings_radii(win, 'default')[:3]}")
            edit_config(win, lambda values: values.update({KEY: "round"}))
            time.sleep(1.5)
    return wrong


def k8(run):
    wrong = []
    with window(run, {KEY: "huge", "tab_style": "horizontal"}) as win:
        text = (wait(lambda: landmark(win, "notice"), 5) or {}).get("text")
        if text != NOTICE:
            wrong.append(f"notice {text!r}, want {NOTICE!r}")
        said = win.errors().count(NOTICE)
        if said != 1:
            wrong.append(f"stderr holds the notice {said} times ({win.errors()[-300:]!r})")
        if (landmark(win, "error-banner") or {}).get("text"):
            wrong.append(f"error banner {landmark(win, 'error-banner').get('text')!r}")
        if landmarks(win, "side-tabs"):
            wrong.append("side tabs are drawn: the file's tab_style horizontal was dropped")
        win.open_settings("Appearance")
        wrong += radius_problems(read_record(win.record_path), "default")[:5]
    return wrong


# ---------------------------------------------------------------- pixels: K3, K10, K11


def grey(image, x, y):
    return round(float(image[int(y), int(x)].mean()))


def measure_filled(image, box, base, fill_at=None, ground_at=None, right=False):
    """The radius of a filled rounded rectangle's top-left corner (`right`: top-right) at `box`, or None when it does
    not stand out. The fill is sampled at `fill_at` (else just under the top edge's middle) and what is behind at
    `ground_at` (else just above it)."""
    x, y, w, _ = box
    fill = grey(image, *(fill_at or (x + w // 2, y + 3)))
    ground = grey(image, *(ground_at or (x + w // 2, y - 3)))
    if abs(fill - ground) < 15:
        return None
    if right:
        image, box = image[:, ::-1], [image.shape[1] - x - w, y, w, box[3]]
    return round(corner_area_radius(image, box, fill, ground, base), 2)


def measure_outline(image, box, base):
    """The top-left radius of a 1 px dark outline on a light ground, from the area outside it: per row, the ground's
    share of each pixel left of the line."""
    x, y = box[0], box[1]
    n = int(base * 1.5) + 4
    square = image[y : y + n, x : x + n].mean(axis=2)
    ground, ink = float(image[y - 2, x + n].mean()), float(square.min())
    if abs(ground - ink) < 40:
        return None
    cover = np.clip((ground - square) / (ground - ink), 0, 1)
    outside = 0.0
    for row in cover:
        for value in row:
            if value >= 0.5:
                break
            outside += 1 - value
    return round(math.sqrt(outside / (1 - math.pi / 4)), 2)


def judge(wrong, step, what, got, base, box):
    judge_radius(wrong, step, what, got, clamped(table(base, step), box, 1))


def judge_radius(wrong, step, what, got, want):
    if got is None:
        wrong.append(f"{step}: {what} cannot be measured (no contrast)")
    elif abs(got - want) > PIXEL_RADIUS_TOLERANCE:
        wrong.append(f"{step}: {what} measures {got}, want {want:g}")


def union(boxes, grow=0):
    left = min(b[0] for b in boxes) - grow
    top = min(b[1] for b in boxes) - grow
    right = max(b[0] + b[2] for b in boxes) + grow
    bottom = max(b[1] + b[3] for b in boxes) + grow
    return [left, top, right - left, bottom - top]


def tray_and_segment(win):
    """(tray box, checked segment box, whether the unchecked end of the tray is its right one) of the Blocks row."""
    row = win.settings_row("block_style")
    if not row:
        return None
    segments = sorted((c for c in row[1] if c.get("kind") == "segment"), key=lambda c: c["box"][0])
    on = next((c for c in segments if c.get("checked")), None)
    if len(segments) < 2 or on is None:
        return None
    return union([c["box"] for c in segments], 2), on["box"], on is segments[0]


def measure_tray(image, tray, right):
    x, y, w, _ = tray
    return measure_filled(image, tray, 8, fill_at=(x + w // 2, y + 1), right=right)


def measured_settings(win, step, wrong):
    win.open_settings("Appearance")
    found = tray_and_segment(win)
    if not found:
        wrong.append(f"{step}: no Blocks row with its segments")
        return
    tray, on, right = found
    win.away()
    time.sleep(0.8)
    image = win.shot("settings")
    judge(wrong, step, "the tray", measure_tray(image, tray, right), 8, tray)
    # In a light theme the chosen segment has an edge in the border's colour, black here.
    judge(wrong, step, "the checked segment", measure_outline(image, on, 6), 6, on)


# A theme card (settings-theme-cards.html), logical px: the card, its miniature, and the room round the miniature,
# which the focus plate fills and the chosen theme's ring reaches across.
THEME_CARD = (87, 69)
THEME_PREVIEW = (79, 40)
THEME_PADDING = 4


def theme_cards(win):
    return [c for c in win.buttons(screen="settings")
            if c.get("kind") == "theme-card" and (c.get("box") or [0, 0, 0, 0])[2] > 0]


def card_in_view(win, test):
    """The first theme card that passes `test`, scrolled wholly into the open Settings page, or None."""
    panel = win.landmark_box("settings-panel") or [0, 0, 800, 600]
    x, y = panel[0] + panel[2] * 2 // 3, panel[1] + panel[3] // 2
    for _ in range(30):
        win.wheel(x, y, 2, down=False)
    for _ in range(60):
        time.sleep(0.2)
        header = win.landmark_box("settings-header") or panel
        footer = win.landmark_box("settings-footer")
        low = footer[1] if footer and any(footer) else panel[1] + panel[3]
        card = next((c for c in theme_cards(win) if test(c)), None)
        if card:
            _, top, _, height = card["box"]
            # Two px are kept above the card, where the ground beside its top edge is read.
            if height >= THEME_CARD[1] and top >= header[1] + header[3] + 2 and top + height <= low:
                return card
        win.wheel(x, y, 1, down=True)
    return None


def focus_dark_card(win):
    """The keyboard on a card of the dark set, reached by Tab so that no theme is chosen on the way, as the window
    draws it: with its plate. A turn of the wheel or a click ends that, so the card is not scrolled afterwards."""
    for _ in range(80):
        win.key("Tab")
        time.sleep(0.1)
        line = win.screen("settings") or {}
        card = next((c for c in line.get("controls", []) if c.get("id") == line.get("focus")), None)
        if card and card.get("group") == "theme-dark":
            time.sleep(0.8)
            return next((c for c in theme_cards(win) if c["id"] == card["id"] and c.get("state") == "focus"), None)
    return None


def plate_alone(image, box):
    """`image` with what stands on the focused card at `box` painted in the plate's colour, so that the corner's area is
    read from the plate alone. Everything on the card starts 4 inside it, where no step's corner cuts any more."""
    x, y, w, _ = box
    out = image.copy()
    top, left = y + THEME_PADDING, x + THEME_PADDING
    out[top : top + THEME_PREVIEW[1], left : left + THEME_PREVIEW[0]] = image[y + 2, x + w // 2]
    return out


def measured_cards(win, step, wrong):
    win.open_settings("Appearance")
    win.away()
    card = focus_dark_card(win)
    if not card:
        wrong.append(f"{step}: no dark theme card with the keyboard's plate")
        return
    rest = next((c for c in theme_cards(win)
                 if c.get("group") == "theme-dark" and c["id"] != card["id"] and not c.get("checked")), None)
    image = win.shot("theme-cards")
    # Upside down, so that the card's bottom-left corner is measured: the chosen ring stands round the miniature only.
    turned = image[::-1]
    x, y, w, h = card["box"]
    box = [x, image.shape[0] - y - h, w, h]
    got = measure_filled(plate_alone(turned, box), box, 8, ground_at=(x - 2, box[1] + h // 2))
    judge(wrong, step, "the focused theme card's plate", got, 8, box)
    if rest is None:
        wrong.append(f"{step}: no second dark theme card")
    else:
        miniature = [rest["box"][0] + THEME_PADDING, rest["box"][1] + THEME_PADDING, *THEME_PREVIEW]
        judge(wrong, step, "a theme card's miniature", measure_outline(image, miniature, 8), 8, miniature)

    chosen = card_in_view(win, lambda c: c.get("checked") and c.get("group") in ("theme-dark", "theme-light")
                          and c["id"] != card["id"])
    if chosen is None:
        wrong.append(f"{step}: no chosen theme card in view")
        return
    win.away()
    time.sleep(0.8)
    # The ring's box starts where the card's does and ends 4 outside the miniature.
    ring = [chosen["box"][0], chosen["box"][1], THEME_CARD[0], THEME_PREVIEW[1] + 2 * THEME_PADDING]
    miniature_radius = table(8, step)
    want = miniature_radius + THEME_PADDING if miniature_radius > 0 else 0.0
    judge_radius(wrong, step, "the chosen theme's ring", measure_outline(win.shot("theme-ring"), ring, 12), want)


def close_buttons(win):
    return [c for c in win.buttons(group="close-question") if c.get("box")]


def measured_close(win, step, wrong, seen):
    # Closing the app menu gave the keyboard back to its button; a click gives it to the pane.
    win.click_box(win.landmark_box("command-input"))
    time.sleep(0.3)
    if not ask_to_close(win, seen):
        wrong.append(f"{step}: no close question")
        return
    # The keyboard's ring starts on Keep it; Tab takes it to the other button, so Keep it's corner stands free.
    win.key("Tab")
    win.away()
    time.sleep(0.8)
    image = win.shot("close")
    # The landmark is inside the card's 1 px border.
    x, y, w, h = landmark(win, "close-question")["box"]
    card = [x - 1, y - 1, w + 2, h + 2]
    judge(wrong, step, "the close question's card", measure_outline(image, card, 10), 10, card)
    keep = next((c["box"] for c in close_buttons(win) if c.get("label") == "Keep it"), None)
    if keep is None:
        wrong.append(f"{step}: no Keep it button")
        return
    judge(wrong, step, "the primary button", measure_filled(image, keep, 8), 8, keep)


def measured_menu(win, step, wrong, seen):
    if not open_app_menu(win, seen):
        wrong.append(f"{step}: no app menu")
        return
    win.key("Down")
    win.away()
    time.sleep(0.8)
    image = win.shot("menu")
    items = [c["box"] for line in screens(win).values() for c in line.get("controls", [])
             if c.get("group") == "app-menu" and c.get("kind") == "menu-item"]
    row = next((box for box in items if interior_mode(image, box, 5) < 100), None)
    if row is None:
        wrong.append(f"{step}: no highlighted row in the app menu")
    else:
        judge(wrong, step, "the highlighted menu row", measure_filled(image, row, 6), 6, row)  # rulebook:77, as in K2
    escape(win)


def k3(run):
    wrong = []
    for step in STEPS:
        seen = Seen()
        config = {"theme": "light", "colors": OUTLINED, KEY: step, "tab_style": "horizontal", "block_style": "cards"}
        with window(run, config) as win:
            run_command(win, "true", seen)
            win.away()
            time.sleep(0.8)
            card = landmark(win, "block-card")
            if card is None:
                wrong.append(f"{step}: no block card")
            else:
                judge(wrong, step, "the block card's frame", measure_outline(win.shot("card"), card["box"], 8), 8,
                      card["box"])
            measured_menu(win, step, wrong, seen)
            measured_cards(win, step, wrong)
            escape(win)
            measured_settings(win, step, wrong)
            escape(win)
            measured_close(win, step, wrong, seen)
        wrong += [f"{step}: not shown: {what}" for what in seen.missing]
    return wrong


def k10(run):
    wrong = []
    for step in STEPS:
        seen = Seen()
        with window(run, {"theme": "light", "colors": WHITE, KEY: step}) as win:
            if not ask_to_close(win, seen):
                wrong.append(f"{step}: no close question")
                continue
            # The ring shows once the keyboard has moved the focus (away and back), the pointer already gone.
            win.away()
            win.key("Tab")
            win.key("shift+Tab")
            time.sleep(0.8)
            keep = next((c["box"] for c in close_buttons(win) if c.get("label") == "Keep it"), None)
            if keep is None:
                wrong.append(f"{step}: no Keep it button")
                continue
            image = win.shot("ring")
            x, y, w, _ = keep
            ring = grey(image, x + w // 2, y - 2)
            ground = grey(image, x + w // 2, y - 6)
            corner = grey(image, x - 2, y - 2)
            if abs(ring - ground) < 25:
                wrong.append(f"{step}: no focus ring above Keep it (ring {ring}, ground {ground})")
            elif step == "square" and abs(corner - ring) > 10:
                wrong.append(f"square: the ring's corner pixel is {corner}, want the ring's {ring}")
            elif step != "square" and abs(corner - ground) > 10:
                wrong.append(f"{step}: the ring's corner pixel is {corner}, want the ground's {ground}")
    return wrong


def k11(run):
    wrong = []
    for step in STEPS:
        with window(run, {"theme": "light", "colors": OUTLINED, KEY: step}) as win:
            win.open_settings("General")
            row = win.settings_row("post_ai")
            switch = next((c for c in (row[1] if row else []) if c.get("kind") == "switch"), None)
            if switch is None:
                wrong.append(f"{step}: no AI features switch")
                continue
            win.away()
            time.sleep(0.8)
            # On: the knob is at the right end, so the left corner is the track's own.
            x, y, _, h = switch["box"]
            got = measure_filled(win.shot("switch"), switch["box"], 12, fill_at=(x + 6, y + h // 2))
            half = min(switch["box"][2:]) / 2
            if got is None or abs(got - half) > PIXEL_RADIUS_TOLERANCE:
                wrong.append(f"{step}: the switch's track measures {got}, want a pill ({half:g})")
            if switch.get("radius") != half:
                wrong.append(f"{step}: the switch records radius {switch.get('radius')}, want {half:g}")
            win.open_settings("Appearance")
            win.settings_row("opacity")
            slider = find_control(win, labelled("Opacity", kind="slider"))
            if slider is None:
                wrong.append(f"{step}: no Opacity slider")
            elif slider.get("radius") != min(slider["box"][2:]) / 2:
                wrong.append(f"{step}: the slider records radius {slider.get('radius')}, want a pill")
    return wrong


# ---------------------------------------------------------------- K4: Default is what it was


# The surfaces the side tabs must draw, by the style of their lines.
SIDE_SURFACES = {"graph": ("side-tree-head", "session-icon", "pane-icon"), "cards": ("side-card",)}
QUIET = 1.5


def side_problems(win, step, names):
    """What of the side tabs, as last written to the record, does not have the step's radius or is not drawn."""
    latest, rows = {}, []
    for line in win.records():
        if line.get("record") == "surface" and line.get("name") in names:
            latest[line["name"], line.get("index", 0)] = line
        elif line.get("record") == "screen" and line.get("screen") == "main-window":
            rows = [c for c in line.get("controls", []) if c.get("group") == "side-tabs" and c.get("kind") == "list-row"]
    drawn = [line for line in latest.values() if (line.get("box") or [0, 0, 0, 0])[2] > 0]
    missing = [name for name in names if not any(line["name"] == name for line in drawn)]
    wrong = [f"no {name} drawn" for name in missing] + ([] if len(rows) >= 2 else [f"{len(rows)} tab rows"])
    return wrong + radius_problems([*drawn, {"record": "screen", "controls": rows}], step)


def side_picture(win, name):
    box = need(landmark(win, "side-tabs-list"), "no landmark side-tabs-list")["box"]
    return np.asarray(crop(win.shot(name), box)).copy()


def pointer_outside(win):
    """The pointer on the screen beside the window: entering or leaving it would draw the side tabs anew."""
    win.x("mousemove", "--sync", str(win.pw + 50), str(win.ph + 50))
    time.sleep(QUIET)


def focus_again(win):
    """The window loses the focus and gets it back: every row of the side tabs is drawn anew."""
    win.unfocus()
    time.sleep(0.5)
    win.focus_window()
    time.sleep(QUIET)


def k12(run):
    wrong = []
    for style, names in SIDE_SURFACES.items():
        config = {"tab_style": "vertical", "tab_groups": "project", "side_tab_lines": style, "change_counts": False}
        with window(run, config) as win:
            win.key("ctrl+shift+d")
            need(wait(lambda: len(landmarks(win, "pane")) >= 2, 10), "no split")
            time.sleep(1.0)
            win.open_tab()
            pointer_outside(win)
            wrong += [f"{style}, at the start: {what}" for what in side_problems(win, "default", names)[:3]]
            before = side_picture(win, "side-start")
            for step in ("square", "round", "default"):
                edit_config(win, lambda values, step=step: values.update({KEY: step}))
                wait(lambda step=step, names=names: not side_problems(win, step, names), LIVE)
                for when in ("2 s after the edit", "1.5 s later"):
                    found = side_problems(win, step, names)
                    wrong += [f"{style}, {step}, {when}: {what}" for what in found[:4]]
                    time.sleep(QUIET)
                alone = side_picture(win, f"side-{step}")
                focus_again(win)
                anew = side_picture(win, f"side-{step}-anew")
                if alone.shape != anew.shape or not np.array_equal(alone, anew):
                    wrong.append(f"{style}, {step}: the picture changes once the window has got the focus back")
                if anew.shape == before.shape and np.array_equal(anew, before):
                    wrong.append(f"{style}, {step}: the side tabs look as at the step before, so nothing was measured")
                before = anew
    return wrong


def masked(win, image):
    image = image.copy()
    for name in ("status-line", "block-card-duration"):
        for line in landmarks(win, name):
            x, y, w, h = line["box"]
            image[y : y + h, x : x + w] = 0
    return image


def pictures(run, app, step, scale):
    """The screens K4 compares, in one window of `app` with the step's key (None: no key)."""
    seen, out = Seen(), {}
    config = step_config(step, tab_style="vertical", block_style="cards")

    def take(win, name):
        win.away()
        time.sleep(1.2)
        out[name] = masked(win, win.shot("k4"))

    with window(run, config, scale=scale, app=app, fault=app == run.app, dictionary=True,
                folder=run.work / "k4") as win:
        split_pane(win, seen)
        # The block goes in the pane with the keyboard: only its duration is in the record, to be masked.
        run_command(win, "echo one", seen)
        win.open_tab()
        win.show_tab(0)
        take(win, "main")
        win.x("keydown", "ctrl")
        try:
            time.sleep(1.2)
            out["tab-numbers"] = masked(win, win.shot("k4"))
        finally:
            win.x("keyup", "ctrl")
        win.key("ctrl+shift+p")
        seen.step("the palette", lambda: find_control(win, labelled(kind="palette-row")))
        take(win, "palette")
        escape(win)
        if open_app_menu(win, seen):
            take(win, "app-menu")
            escape(win)
        win.open_settings("General")
        take(win, "settings")
        escape(win)
        win.show_tab(1)
        win.start(AGENT)
        win.key("ctrl+shift+Return")
        seen.step("the compose box", lambda: landmark(win, "compose-box"))
        take(win, "compose")
        escape(win)
        win.key("ctrl+shift+w")
        seen.step("the close question", lambda: landmark(win, "close-question"))
        take(win, "close-question")
    return out, seen.missing


def differs(a, b):
    """None for equal pictures, else where they differ."""
    if a.shape != b.shape:
        return f"sizes {a.shape[:2]} and {b.shape[:2]}"
    rows, cols = np.nonzero((a != b).any(axis=2))
    if not len(rows):
        return None
    return f"{len(rows)} pixels in [{cols.min()}, {rows.min()}] to [{cols.max()}, {rows.max()}]"


def k4(run):
    if run.old is None:
        return ["needs --old, a boltty built without the setting"]
    wrong = []
    for scale in (1, 1.5):
        before, missing = pictures(run, run.old, None, scale)
        wrong += [f"x{scale:g} --old: not shown: {what}" for what in missing]
        for step in (None, "default"):
            after, missing = pictures(run, run.app, step, scale)
            what = "no key" if step is None else "the key default"
            wrong += [f"x{scale:g} {what}: not shown: {item}" for item in missing]
            for name, image in before.items():
                difference = differs(image, after[name]) if name in after else "not taken"
                if difference:
                    wrong.append(f"x{scale:g} {what}: {name}: {difference}")
    return wrong


# ---------------------------------------------------------------- K5: what does not scale


def crop(image, box):
    x, y, w, h = box
    return image[max(0, y) : y + h, max(0, x) : x + w]


def tree_line_boxes(win):
    nodes = tree_lines.nodes_from(win.landmark_lines("side-tree-node"))
    guides, legs = tree_lines.model(nodes, "graph", 1)
    boxes = {}
    surfaces = {(line.get("name"), line.get("index", 0)): line.get("box") or [0, 0, 0, 0]
                for line in win.records() if line.get("record") == "surface"}
    for number, guide in enumerate(guides):
        top = math.floor(guide.y0)
        # The line's solid column only: its soft edges blend with the row fill behind, whose corners do scale.
        boxes[f"guide {number}"] = [math.floor(guide.x), top, 1, math.ceil(guide.y1) - top]
    for number, leg in enumerate(legs):
        left, mid = math.floor(leg.x) - 1, math.floor(leg.mid)
        # Up to the icon or card the line leads to: that has corners, which do scale.
        beside = [x for x, y, w, h in surfaces.values() if w and leg.x < x < left + 11 and y < mid + 2 and y + h > mid - 9]
        boxes[f"turn {number}"] = [left, mid - 9, math.floor(min(beside, default=left + 11)) - left, 11]
        boxes[f"leg {number}"] = [left, mid - 2, math.ceil(leg.end) - left, 4]
    return boxes


def stays(run, step):
    """{name: pixels} of everything that must look the same at every step."""
    seen, out = Seen(), {}
    side = {KEY: step, "tab_style": "vertical", "side_tab_lines": "graph", "command_input": "classic"}
    with window(run, side, prompt=False) as win:
        win.new_tab()
        win.show_tab(0)
        win.away()
        time.sleep(1.5)
        # Before the split: two panes side by side fold the side tabs to icons, which have no tree.
        image = win.shot("tree")
        lines = tree_line_boxes(win)
        if lines:
            out.update({name: crop(image, box) for name, box in lines.items()})
        else:
            seen.missing.append("the side tabs' tree lines")
        split_pane(win, seen)
        win.send(0, "echo one")  # not run: a block header would show the time of day
        win.away()
        time.sleep(1.5)
        image = win.shot("side")
        panes = [line["box"] for line in landmarks(win, "pane")]
        if panes:
            out["panes and divider"] = crop(image, union(panes))
        height, width = image.shape[:2]
        for name, box in {"top left": [0, 0, 6, 6], "top right": [width - 6, 0, 6, 6],
                          "bottom left": [0, height - 6, 6, 6], "bottom right": [width - 6, height - 6, 6, 6]}.items():
            out[f"window corner {name}"] = crop(image, box)
    top = {KEY: step, "tab_style": "horizontal", "command_input": "classic"}
    with window(run, top, prompt=False) as win:
        win.send(0, "sleep 3; printf '\\a'\r")
        win.new_tab()
        win.away()
        if seen.step("a state dot on the first tab", lambda: landmarks(win, "tab-dot"), 10, 1.5):
            out["tab dot"] = crop(win.shot("dot"), landmarks(win, "tab-dot")[0]["box"])
    with window(run, {KEY: step, "tools_panel": "on", "tab_groups": "none"},
                files={"HIH/stays.txt": "alpha\nbeta\n"}) as win:
        if seen.step("stays.txt in the Files tree", lambda: find_control(win, labelled("stays.txt")), 10):
            win.click_box(find_control(win, labelled("stays.txt"))["box"])
            if seen.step("the file in the editor", lambda: landmark(win, "editor-text"), 8, 1.5):
                win.type("x")
                win.away()
                if seen.step("the unsaved dot", lambda: landmark(win, "editor-unsaved"), 5, 1.5):
                    out["unsaved dot"] = crop(win.shot("editor"), landmark(win, "editor-unsaved")["box"])
    return out, seen.missing


def k5(run):
    before, missing = stays(run, "default")
    wrong = [f"default: not shown: {what}" for what in missing]
    for step in ("square", "round"):
        after, missing = stays(run, step)
        wrong += [f"{step}: not shown: {what}" for what in missing]
        for name, image in before.items():
            difference = differs(image, after[name]) if name in after else "not taken"
            if difference:
                wrong.append(f"{step}: {name} changed: {difference}")
    return wrong[:12]


# ---------------------------------------------------------------- the run

CHECKS = {
    "K1": ("row", k1), "K2": ("table", k2), "K3": ("pixels", k3), "K4": ("default", k4), "K5": ("stays", k5),
    "K6": ("live", k6), "K7": ("reset", k7), "K8": ("unknown", k8), "K9": ("device-px", k9),
    "K10": ("ring", k10), "K11": ("switches", k11), "K12": ("side-live", k12),
}


def main():
    unknown = ONLY - set(CHECKS) | ONLY_SCENES - set(SCENES)
    if unknown:
        print(f"unknown check or scene: {sorted(unknown)}")
        return 2
    run = Run()
    failed = []
    try:
        for number, (name, check) in CHECKS.items():
            if ONLY and number not in ONLY:
                continue
            try:
                wrong = check(run)
            except (Fail, KeyError, IndexError, TypeError, ValueError, StopIteration, OSError, AssertionError,
                    subprocess.SubprocessError, make_corpora.CorporaError) as error:
                wrong = [f"stopped: {type(error).__name__}: {error}"]
            if wrong:
                failed.append(number)
                print(f"FAIL {number} {name}: " + " | ".join(wrong)[:3000], flush=True)
            else:
                print(f"PASS {number} {name}", flush=True)
    finally:
        if not KEEP:
            shutil.rmtree(run.work, ignore_errors=True)
    if FAULT:
        print(f"fault run: failed checks {failed}", flush=True)
    partial = bool(ONLY_SCENES)
    print("FAIL" if failed else "PARTIAL" if partial else "PASS")
    return 1 if failed or partial else 0


__all__ = ["main", "until"]

if __name__ == "__main__":
    sys.exit(main())
