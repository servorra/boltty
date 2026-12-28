#!/usr/bin/env python3
"""Gate for settings applied live: a change made in Settings shows in the open window within 2 s, without a restart.

Usage: gate_live_apply.py [--app PATH] [--fault NAME] [--keep] [--only L1,L5,...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness, with a config.xml the gate writes, and drives Settings the way a person does: Ctrl+, opens it, a click on
a page's segment shows the page, a click on a row's segment, switch or slider changes it, and a field takes a click,
Ctrl+A, the new text and Return. Escape closes Settings before anything is measured, so the panel covers nothing.

docs/config.md promises that every setting except columns, rows and new_window_panes "applies at once in the open
window". Every check below passes only when both hold within LIVE_SECONDS of the change: config.xml holds the new
value, and the window shows its effect. The effect is measured from something the window cannot simply claim: the
control record's landmarks and controls, the session server's own size of the pane's grid (owner API `screen`), the
pixels on the display, or what a program in the pane receives. Where no test window can show the effect, the check
reads the value the window says it applied from its main-window screen line, and the check's line says so.

Window 1 (command input Editor, one pane, cursor blink off, animations off, block_style the default quiet, one agent
tool "Pi" running `pi`, a link to cat on the window's PATH, agent_pane_access read+run):

  L1  status-line        Appearance, Status line "Hide": the "status-line" landmark box becomes [0, 0, 0, 0]. The
                         line is then put back with "Show" (not judged), because L9's notice is drawn in it.
  L2  blocks-cards       Appearance, Blocks "Cards" (group "row:block_style", back with card blocks): the file holds
                         block_style "cards", and 50 or more pixels change in the "pane" landmark, whose finished
                         `echo one` block is now framed (the card's look itself is gate_cards.py K5's).
  L3  opacity            Appearance, Opacity slider clicked at 60 % of its width: the file holds 0.8 and the
                         main-window line's "opacity" is 0.8. Xvfb at depth 24 has no compositor, so the pixel at the
                         pane's centre is printed as a note and not judged.
  L4  interface-font     Appearance, Interface font "Liberation Serif": 50 or more pixels change in the "title-bar"
                         landmark.
  L5  terminal-font      Appearance, Terminal font: its row's button (group "row:font_family") opens the popover
                         screen "font-menu", and a click on its menu item "Liberation Mono" chooses it. With the
                         output of `echo one` in the pane: 50 or more pixels change in the "pane" landmark 0.
  L6  font-size          Appearance, Font size: its stepper's "+" (group "row:font_size") clicked until the file holds
                         20, one whole step a click, at most 12 clicks (the window's default is the rulebook's 16): the
                         pane's grid has fewer rows and fewer columns.
  L7  line-height        Appearance, Line height 1.5: fewer rows, the same columns.
  L8  cell-width         Appearance, Cell width 1.5: fewer columns, the same rows.
  L9  notify-after       In a tab that is not in front (the focused terminal gives no notice, docs/getting-started.md).
                         General, Notify after 2 (from 10): `sleep 1` gives no notice within 3 s of its end, then
                         `sleep 3` gives one within 2 s of its end. The notice is the main window's "notice" landmark
                         (a nonzero box). Before the change, `sleep 3` gives none.
  L10 agent-access       Agents, New agent panes "Off": Ctrl+Shift+G, then Return in the picker, opens a new pane whose
                         list_tabs entry has allow_agent false. Before the change the same steps give a pane with
                         allow_agent true, so the steps are shown to work. (The pane's Agent segment opened the
                         picker until Marc's Y42 B; it now puts the input in Agent mode, and the picker keeps its key.
                         L10 follows that change of the spec and checks no less.)
  L11 command-input      Appearance, Command input "Classic": no main-window control of group "command-mode" is
                         left, and the pane's grid has more rows.

Window 2 (command input Classic, one pane, cursor blink off, Clipboard writes on, Clipboard reads off):

  L12 cursor-blink       Terminal, Cursor blink "On": 8 or more shots of the "pane" landmark over 2.4 s hold at least
                         two different images. Before the change the same shots are all the same image.
  L13 blink-timing       Terminal, Blink cycle 600 and Stop blinking after 5: the main-window line's
                         "cursor_blink_time_ms" is 600 and "cursor_blink_timeout_s" is 5. A shot every 150 ms cannot
                         time a blink cycle reliably, so this one reads the applied values.
  L14 clipboard-read     Terminal, Clipboard reads on: a program that asks for the clipboard with OSC 52 (in raw mode)
                         gets back the base64 of the text a program put there with OSC 52 before. Before the change it
                         gets nothing back.
  L15 clipboard-write    Terminal, Clipboard writes off: text a program writes with OSC 52 after the change does not
                         reach the clipboard (Ctrl+Shift+V does not paste it). Before the change, a first text did.

Prints one "PASS Ln name" or "FAIL Ln name: why" line per check, then PASS (exit 0) or FAIL (exit 1). With
--fault status-line-not-live (a boltty built with the control-faults feature) a status line change is written to
the file but not applied to the open window: L1 must fail and every other check must give the result it gives without
the fault. The run then ends with a line "fault run: failed checks [...]".
"""

import base64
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
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = set(arg("--only", "").split(",")) - {""}

LIVE_SECONDS = 2.0  # how long a change may take to show in the open window
SETTLE_SECONDS = 1.0  # how long a new window is given after its first main-window line
CHANGED_PIXELS = 50  # pixels that must change for a font change to count as shown
PIXEL_TOLERANCE = 8  # a channel difference up to this is not a change
ABSENT = [0, 0, 0, 0]  # the box the record writes for a landmark not drawn
NOTIFY_WAIT = 2.0  # how long after a long command ends its notice may take
BLINK_SHOTS = 8
BLINK_SPAN = 2.4

NAMES = {
    "L1": "status-line",
    "L2": "blocks-cards",
    "L3": "opacity",
    "L4": "interface-font",
    "L5": "terminal-font",
    "L6": "font-size",
    "L7": "line-height",
    "L8": "cell-width",
    "L9": "notify-after",
    "L10": "agent-access",
    "L11": "command-input",
    "L12": "cursor-blink",
    "L13": "blink-timing",
    "L14": "clipboard-read",
    "L15": "clipboard-write",
}

results = {}


def wanted(number):
    return not ONLY or number in ONLY


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def wait_for(test, seconds):
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


# ---------------------------------------------------------------- the file


def config_text(path, key):
    try:
        found = ET.parse(path).getroot().find(key)
    except (ET.ParseError, OSError):
        return None
    return (found.text or "").strip() if found is not None else None


def file_holds(path, key, value):
    """Whether config.xml holds `value` for `key`: numbers compared as numbers, text exactly."""
    text = config_text(path, key)
    if text is None:
        return False
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        try:
            return abs(float(text) - value) < 1e-6
        except ValueError:
            return False
    return text == value


# ---------------------------------------------------------------- the record, the server and the display


def main_line(win):
    return win.screen("main-window") or {}


def main_controls(win):
    return main_line(win).get("controls", [])


def landmark(win, name, index=0):
    return win.landmark_box(name, index)


def first_pane(win):
    return win.panes()[0]


def grid(win, pane=None):
    """(rows, columns) of the pane's grid, as the session server holds it."""
    screen = win.owner.call(
        4, "screen", tab_id=pane or first_pane(win), history_offset=0, history_limit=1
    )
    return screen["rows"], screen["cols"]


def crop(image, box):
    x, y, w, h = box
    return image[y : y + h, x : x + w]


def changed_pixels(before, after):
    if before.shape != after.shape:
        return before.size
    return int((np.abs(before - after) > PIXEL_TOLERANCE).any(axis=2).sum())


def region(win, name, index=0):
    box = landmark(win, name, index)
    if not box or box == ABSENT:
        raise Fail(f"no {name} landmark to measure")
    return crop(win.shot("measure"), box)


def tab_access(win):
    return {
        tab.get("tab_id"): tab.get("allow_agent")
        for tab in win.owner.call(1, "list_tabs")["tabs"]
    }


# ---------------------------------------------------------------- driving Settings


def settings_line(win):
    return win.screen("settings") or {}


def settings_open(win):
    box = landmark(win, "settings-panel")
    return bool(box and box != ABSENT and settings_line(win).get("controls"))


def open_page(win, page):
    if not settings_open(win):
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+comma")
        if not wait_for(lambda: settings_open(win), LIVE_SECONDS):
            raise Fail(f"Ctrl+, did not open Settings within {LIVE_SECONDS:g} s")
    if settings_line(win).get("page") != page:
        tab = find_setting(
            win, lambda c: c.get("group") == "settings-pages" and c.get("label") == page
        )
        win.click_box(tab["box"])
        if not wait_for(lambda: settings_line(win).get("page") == page, LIVE_SECONDS):
            raise Fail(f"the {page} page did not open")


def close_settings(win):
    if settings_open(win):
        win.key("Escape")
        if not wait_for(lambda: not settings_open(win), LIVE_SECONDS):
            raise Fail("Escape did not close Settings")
    win.away()


def scroll_top(win):
    return (settings_line(win).get("scroll") or {}).get("top")


def wheel_page(win, notches, down):
    """Turns the wheel over Settings; returns whether the page moved (its scroll position changed)."""
    before = scroll_top(win)
    x, y, w, h = landmark(win, "settings-panel")
    win.wheel(x + w // 2, y + h // 2, notches, down=down)
    time.sleep(0.15)
    return scroll_top(win) != before


def find_setting(win, test, scroll=True):
    """The Settings control that passes `test`, scrolled into view: the page is wheeled to its top, then down until
    the control is listed and visible or the page goes no further, so its place on a page of any length is found."""

    def look():
        return next(
            (
                c
                for c in settings_line(win).get("controls", [])
                if test(c) and c.get("visible", True) is not False
            ),
            None,
        )

    found = look()
    if found is not None or not scroll:
        if found is None:
            raise Fail("no such control on the page")
        return found
    for _ in range(200):
        if not scroll_top(win) or not wheel_page(win, 5, down=False):
            break
    for _ in range(400):
        found = look()
        if found is not None:
            return found
        if not wheel_page(win, 2, down=True):
            break
    found = look()
    if found is None:
        raise Fail("no such control on the page")
    return found


def segment(win, page, key, label):
    open_page(win, page)
    control = find_setting(
        win, lambda c: c.get("group") == f"row:{key}" and c.get("label") == label
    )
    win.click_box(control["box"])


def switch(win, page, label):
    open_page(win, page)
    control = find_setting(
        win, lambda c: c.get("kind") == "switch" and c.get("label") == label
    )
    win.click_box(control["box"])


def field(win, page, label, text):
    open_page(win, page)
    control = find_setting(
        win, lambda c: c.get("kind") == "field" and c.get("label") == label
    )
    win.click_box(control["box"])
    win.key("ctrl+a")
    win.type(text)
    win.key("Return")


def slider(win, page, label, share):
    open_page(win, page)
    control = find_setting(
        win, lambda c: c.get("kind") == "slider" and c.get("label") == label
    )
    x, y, w, h = control["box"]
    win.move(x + share * w, y + h / 2)
    time.sleep(0.15)
    win.x("click", "1")
    time.sleep(0.3)


def change(win, act, path, key, value, effect, seconds=LIVE_SECONDS):
    """Does `act` in Settings, closes it, and waits until the file holds the value and `effect()` is true.
    Returns (passed, why)."""
    act()
    start = time.monotonic()
    close_settings(win)
    left = max(0.2, seconds - (time.monotonic() - start))
    done = wait_for(lambda: file_holds(path, key, value) and effect(), left)
    if done:
        return True, ""
    return False, (
        f"within {seconds:g} s: config.xml {key} {config_text(path, key)!r} (want {value!r}), "
        f"window effect {'seen' if effect() else 'not seen'}"
    )


# ---------------------------------------------------------------- window 1


def l1_status_line(win, path):
    before = landmark(win, "status-line")
    if not before or before == ABSENT:
        check("L1", False, "the status line is not drawn before the change")
        return
    passed, why = change(
        win,
        lambda: segment(win, "Appearance", "status_line", "Hide"),
        path,
        "status_line",
        "hide",
        lambda: landmark(win, "status-line") == ABSENT,
    )
    check("L1", passed, f"{why}; status-line box {landmark(win, 'status-line')}")
    # L9 reads the notice drawn in the status line: show it again before going on.
    segment(win, "Appearance", "status_line", "Show")
    close_settings(win)
    wait_for(lambda: landmark(win, "status-line") not in (None, ABSENT), LIVE_SECONDS)


def l2_blocks_row(win, path):
    before = region(win, "pane")
    passed, why = change(
        win,
        lambda: segment(win, "Appearance", "block_style", "Cards"),
        path,
        "block_style",
        "cards",
        lambda: changed_pixels(before, region(win, "pane")) >= CHANGED_PIXELS,
    )
    count = changed_pixels(before, region(win, "pane"))
    check(
        "L2",
        passed,
        f"{why}; {count} pixels changed in the pane (want {CHANGED_PIXELS} or more)",
    )


def l3_opacity(win, path):
    pane = landmark(win, "pane")
    centre = (pane[1] + pane[3] // 2, pane[0] + pane[2] // 2)
    pixel_before = win.shot("opacity-before")[centre].tolist()
    passed, why = change(
        win,
        lambda: slider(win, "Appearance", "Opacity", 0.6),
        path,
        "opacity",
        0.8,
        lambda: abs(float(main_line(win).get("opacity", -1)) - 0.8) < 1e-3,
    )
    pixel_after = win.shot("opacity-after")[centre].tolist()
    print(
        f"note L3: the pane's centre pixel {pixel_before} before, {pixel_after} after (not judged)",
        flush=True,
    )
    check("L3", passed, f"{why}; main-window opacity {main_line(win).get('opacity')!r}")


def font_menu(win, page, family):
    """Chooses `family` from the terminal font's menu: the row's button opens the popover screen "font-menu", whose
    menu items are the families; an item out of the menu's view is wheeled into it first."""
    open_page(win, page)
    opener = find_setting(
        win, lambda c: c.get("group") == "row:font_family" and c.get("kind") == "button"
    )
    win.click_box(opener["box"])

    def items():
        return [
            c
            for c in (win.screen("font-menu") or {}).get("controls", [])
            if c.get("kind") == "menu-item"
        ]

    if not wait_for(items, LIVE_SECONDS):
        raise Fail("the terminal font's button did not open the font menu")
    for _ in range(100):
        item = next((c for c in items() if c.get("label") == family), None)
        if item is None:
            raise Fail(f"the font menu lists no {family!r}")
        if item.get("visible", True) is not False:
            win.click_box(item["box"])
            return
        shown = next(c for c in items() if c.get("visible", True) is not False)
        x, y, w, h = shown["box"]
        win.wheel(x + w // 2, y + h // 2, 2, down=item["box"][1] > y)
        time.sleep(0.15)
    raise Fail(f"{family!r} never came into the font menu's view")


def step_to(win, path, page, key, value, most):
    """Clicks the "+" of the stepper in group "row:KEY" until the file holds `value`, at most `most` times."""
    open_page(win, page)
    plus = find_setting(win, lambda c: c.get("group") == f"row:{key}" and c.get("label") == "+")
    for _ in range(most):
        if file_holds(path, key, value):
            return
        win.click_box(plus["box"])
        time.sleep(0.3)


def font_change(win, path, number, act, key, value, landmark_name):
    before = region(win, landmark_name)
    passed, why = change(
        win,
        act,
        path,
        key,
        value,
        lambda: changed_pixels(before, region(win, landmark_name)) >= CHANGED_PIXELS,
    )
    count = changed_pixels(before, region(win, landmark_name))
    check(
        number,
        passed,
        f"{why}; {count} pixels changed in {landmark_name} (want {CHANGED_PIXELS} or more)",
    )


def grid_change(win, path, number, act, key, value, relation, words):
    before = grid(win)
    passed, why = change(win, act, path, key, value, lambda: relation(before, grid(win)))
    check(number, passed, f"{why}; grid {before} before, {grid(win)} after (want {words})")


def l9_notify(win, path):
    """L9 in a second tab of its own, closed again: the later checks look at the first."""
    # A command in the focused terminal gives no notice (docs/getting-started.md), so a second tab takes the focus.
    win.new_tab()
    time.sleep(1.5)
    try:
        notify_after(win, path)
    finally:
        close_settings(win)
        win.owner.call(1, "close_tab", tab_id=win.pane_of(1))
        until(lambda: len(win.workspace()["groups"]) == 1, "the second tab closed", 5)
        time.sleep(1.0)


def notify_after(win, path):
    def notice_shown():
        box = landmark(win, "notice")
        return bool(box) and box != ABSENT

    def run(seconds):
        win.send(0, f"sleep {seconds}\n")
        time.sleep(seconds)

    run(3)
    if wait_for(notice_shown, NOTIFY_WAIT + 1):
        check("L9", False, "with notify_after 10, `sleep 3` already gave a notice")
        return
    passed, why = change(
        win,
        lambda: field(win, "General", "Notify after", "2"),
        path,
        "notify_after_seconds",
        2,
        lambda: True,
    )
    if not passed:
        check("L9", False, why)
        return
    run(1)
    if wait_for(notice_shown, 3.0):
        check("L9", False, "with notify_after 2, `sleep 1` gave a notice")
        return
    run(3)
    shown = wait_for(notice_shown, NOTIFY_WAIT)
    check(
        "L9",
        shown,
        f"with notify_after changed live to 2, `sleep 3` gave no notice within {NOTIFY_WAIT:g} s of its end "
        f"(notice box {landmark(win, 'notice')})",
    )


def start_agent(win):
    """Opens the agent picker with Ctrl+Shift+G and takes its first tool; returns the new pane's allow_agent, or raises
    Fail."""
    before = set(tab_access(win))
    close_settings(win)
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+g")
    if not wait_for(lambda: (win.screen("agent-picker") or {}).get("controls"), LIVE_SECONDS):
        raise Fail("Ctrl+Shift+G opened no agent picker")
    win.key("Return")
    try:
        new = until(
            lambda: set(tab_access(win)) - before, "a new pane for the agent", 5
        )
    except Fail:
        win.key("Escape")
        raise
    return tab_access(win)[next(iter(new))]


def l10_agent_access(win, path):
    try:
        first = start_agent(win)
    except Fail as error:
        check("L10", False, f"before the change the agent steps did not open a pane: {error}")
        return
    if first is not True:
        check(
            "L10",
            False,
            f"before the change (read+run) the agent's pane had allow_agent {first!r}; the steps do not show access",
        )
        return
    passed, why = change(
        win,
        lambda: segment(win, "Agents", "agent_pane_access", "Off"),
        path,
        "agent_pane_access",
        "off",
        lambda: True,
    )
    if not passed:
        check("L10", False, why)
        return
    try:
        second = start_agent(win)
    except Fail as error:
        check("L10", False, f"after the change the agent steps did not open a pane: {error}")
        return
    check(
        "L10",
        second is False,
        f"after New agent panes Off the agent's new pane has allow_agent {second!r} (want false)",
    )


def l11_command_input(win, path):
    before = grid(win)
    if not any(c.get("group") == "command-mode" for c in main_controls(win)):
        check("L11", False, "no command-mode control before the change")
        return
    passed, why = change(
        win,
        lambda: segment(win, "Appearance", "command_input", "Classic"),
        path,
        "command_input",
        "classic",
        lambda: not any(c.get("group") == "command-mode" for c in main_controls(win))
        and grid(win)[0] > before[0],
    )
    left = sum(c.get("group") == "command-mode" for c in main_controls(win))
    check(
        "L11",
        passed,
        f"{why}; {left} command-mode control(s) left (want 0); grid {before} before, {grid(win)} after "
        f"(want more rows)",
    )


def window_one(win, path):
    # The output terminal font changes must show: one finished command in the pane.
    win.send(0, "echo one\n")
    time.sleep(1.0)
    steps = [
        ("L1", lambda: l1_status_line(win, path)),
        ("L2", lambda: l2_blocks_row(win, path)),
        ("L3", lambda: l3_opacity(win, path)),
        (
            "L4",
            lambda: font_change(
                win,
                path,
                "L4",
                lambda: field(win, "Appearance", "Interface font", "Liberation Serif"),
                "ui_font_family",
                "Liberation Serif",
                "title-bar",
            ),
        ),
        (
            "L5",
            lambda: font_change(
                win,
                path,
                "L5",
                lambda: font_menu(win, "Appearance", "Liberation Mono"),
                "font_family",
                "Liberation Mono",
                "pane",
            ),
        ),
        (
            "L6",
            lambda: grid_change(
                win,
                path,
                "L6",
                lambda: step_to(win, path, "Appearance", "font_size", 20, 12),
                "font_size",
                20,
                lambda b, a: a[0] < b[0] and a[1] < b[1],
                "fewer rows and fewer columns",
            ),
        ),
        (
            "L7",
            lambda: grid_change(
                win,
                path,
                "L7",
                lambda: field(win, "Appearance", "Line height", "1.5"),
                "cell_height_scale",
                1.5,
                lambda b, a: a[0] < b[0] and a[1] == b[1],
                "fewer rows, the same columns",
            ),
        ),
        (
            "L8",
            lambda: grid_change(
                win,
                path,
                "L8",
                lambda: field(win, "Appearance", "Cell width", "1.5"),
                "cell_width_scale",
                1.5,
                lambda b, a: a[1] < b[1] and a[0] == b[0],
                "fewer columns, the same rows",
            ),
        ),
        ("L9", lambda: l9_notify(win, path)),
        ("L10", lambda: l10_agent_access(win, path)),
        ("L11", lambda: l11_command_input(win, path)),
    ]
    run_steps(win, steps)


# ---------------------------------------------------------------- window 2


def l12_cursor_blink(win, path):
    def images():
        shots = []
        for _ in range(BLINK_SHOTS):
            shots.append(region(win, "pane"))
            time.sleep(BLINK_SPAN / BLINK_SHOTS)
        return shots

    def distinct(shots):
        kinds = []
        for shot in shots:
            if not any(changed_pixels(shot, seen) == 0 for seen in kinds):
                kinds.append(shot)
        return len(kinds)

    still = distinct(images())
    if still != 1:
        check("L12", False, f"with cursor_blink off the pane showed {still} different images (want 1)")
        return
    segment(win, "Terminal", "cursor_blink", "On")
    close_settings(win)
    saved = file_holds(path, "cursor_blink", "on")
    seen = distinct(images())
    check(
        "L12",
        saved and seen >= 2,
        f"config.xml cursor_blink {config_text(path, 'cursor_blink')!r} (want 'on'); the pane showed {seen} "
        f"different image(s) in {BLINK_SPAN:g} s (want 2 or more)",
    )


def l13_blink_timing(win, path):
    field(win, "Terminal", "Blink cycle", "600")
    field(win, "Terminal", "Stop blinking after", "5")
    close_settings(win)

    def applied():
        line = main_line(win)
        return line.get("cursor_blink_time_ms") == 600 and line.get("cursor_blink_timeout_s") == 5

    done = wait_for(
        lambda: file_holds(path, "cursor_blink_time_ms", 600)
        and file_holds(path, "cursor_blink_timeout_s", 5)
        and applied(),
        LIVE_SECONDS,
    )
    line = main_line(win)
    check(
        "L13",
        done,
        f"config.xml cursor_blink_time_ms {config_text(path, 'cursor_blink_time_ms')!r}, cursor_blink_timeout_s "
        f"{config_text(path, 'cursor_blink_timeout_s')!r}; main-window line cursor_blink_time_ms "
        f"{line.get('cursor_blink_time_ms')!r}, cursor_blink_timeout_s {line.get('cursor_blink_timeout_s')!r} "
        f"(want 600 and 5; read from the window's own line, see the docstring)",
    )


def osc52_write(win, text):
    data = base64.b64encode(text.encode()).decode()
    win.send(0, f"printf '\\033]52;c;%s\\007' {data}\n")
    time.sleep(0.5)


def osc52_query(win, marker):
    """Asks for the clipboard with OSC 52 in raw mode; the pane then holds `<marker>[<base64 or nothing>]`."""
    win.send(
        0,
        "stty -icanon -echo; printf '\\033]52;c;?\\007'; IFS= read -r -t 2 -d $'\\007' r; stty sane; "
        f"echo \"{marker}[${{r##*;}}]\"\n",
    )
    time.sleep(3.0)


def pane_holds(win, text):
    return text in win.pane_text(first_pane(win))


def paste(win):
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+v")
    time.sleep(0.5)


def clear_line(win):
    win.send(0, "\x15")
    time.sleep(0.2)


def l14_clipboard_read(win, path):
    token = "gate-read-token"
    expected = base64.b64encode(token.encode()).decode()
    osc52_write(win, token)
    osc52_query(win, "RA")
    if not pane_holds(win, "RA[]"):
        check("L14", False, "with clipboard reads off, the OSC 52 question was answered (or never ran)")
        return
    passed, why = change(
        win,
        lambda: switch(win, "Terminal", "Clipboard reads"),
        path,
        "osc52_read",
        "true",
        lambda: True,
    )
    if not passed:
        check("L14", False, why)
        return
    osc52_query(win, "RB")
    check(
        "L14",
        pane_holds(win, f"RB[{expected}]"),
        f"after Clipboard reads on, the OSC 52 question got no answer RB[{expected}] (the clipboard held "
        f"{token!r} from an OSC 52 write)",
    )


def l15_clipboard_write(win, path):
    first, second = "gate-write-first", "gate-write-second"
    osc52_write(win, first)
    paste(win)
    shown = wait_for(lambda: pane_holds(win, first), LIVE_SECONDS)
    clear_line(win)
    if not shown:
        check("L15", False, "with clipboard writes on, an OSC 52 write did not reach the clipboard")
        return
    passed, why = change(
        win,
        lambda: switch(win, "Terminal", "Clipboard writes"),
        path,
        "osc52_write",
        "false",
        lambda: True,
    )
    if not passed:
        check("L15", False, why)
        return
    osc52_write(win, second)
    paste(win)
    leaked = wait_for(lambda: pane_holds(win, second), LIVE_SECONDS)
    clear_line(win)
    check("L15", not leaked, "after Clipboard writes off, an OSC 52 write still reached the clipboard")


def window_two(win, path):
    steps = [
        ("L12", lambda: l12_cursor_blink(win, path)),
        ("L13", lambda: l13_blink_timing(win, path)),
        ("L14", lambda: l14_clipboard_read(win, path)),
        ("L15", lambda: l15_clipboard_write(win, path)),
    ]
    run_steps(win, steps)


# ---------------------------------------------------------------- running it


def run_steps(win, steps):
    for number, step in steps:
        if not wanted(number):
            continue
        try:
            step()
        except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
            if number not in results:
                check(number, False, f"stopped: {error}")
            try:
                close_settings(win)
            except Fail:
                pass


def config_writer(elements):
    body = "".join(f"  {element}\n" for element in elements)
    text = f'<?xml version="1.0"?>\n<boltty version="1">\n{body}</boltty>\n'

    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(text, encoding="utf-8")
        return path

    return write


COMMON = [
    "<new_window_panes>1</new_window_panes>",
    "<restore_layout>false</restore_layout>",
    "<animations>false</animations>",
    "<cursor_blink>off</cursor_blink>",
]
WINDOW_ONE = COMMON + [
    "<agent_pane_access>read+run</agent_pane_access>",
    "<agents><agent><name>Pi</name><command>pi</command></agent></agents>",
]
WINDOW_TWO = COMMON + [
    "<command_input>classic</command_input>",
    "<osc52_write>true</osc52_write>",
    "<osc52_read>false</osc52_read>",
]


def run_window(elements, numbers, body):
    numbers = [n for n in numbers if wanted(n)]
    if not numbers:
        return
    work = Path(tempfile.mkdtemp(prefix="boltty-live-apply-"))
    try:
        # The window's own PATH reaches the fake agent `pi` (side_window.py's ~/bin/pi).
        home_bin = work / "scale-1" / "home" / "bin"
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                keep=KEEP,
                config_file=config_writer(elements),
                extra_env={"PATH": f"{home_bin}:{os.environ.get('PATH', '/usr/bin:/bin')}"},
            )
        except Fail as error:
            for number in numbers:
                check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            body(win, win.config_path)
        finally:
            for number in numbers:
                if number not in results:
                    check(number, False, "not reached")
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    run_window(WINDOW_ONE, [f"L{n}" for n in range(1, 12)], window_one)
    run_window(WINDOW_TWO, [f"L{n}" for n in range(12, 16)], window_two)
    expected = [n for n in NAMES if wanted(n)]
    passed = all(results.get(n) for n in expected)
    if FAULT:
        failed = [n for n in expected if not results.get(n)]
        print(f"fault run: failed checks {failed}", flush=True)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
