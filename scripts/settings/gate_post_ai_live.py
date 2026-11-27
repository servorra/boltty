#!/usr/bin/env python3
"""Gate for Post-AI mode switched live from Settings: the agent controls leave and come back at once.

Usage: gate_post_ai_live.py [--app PATH] [--fault NAME] [--keep]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb at scale 1 in the side
tabs harness, with a config.xml the gate writes (tools_panel on, post_ai false, or true for A4), and reads the control
record of the main window and the file. The agent controls are three, matched in the main-window screen line:

  access   kind switch,  label "Agent access"                    (each pane's command bar)
  agent    kind segment, label "Agent",  group "command-mode"    (each pane's Shell | Agent switcher)
  agents   kind segment, label "Agents", group "tools"           (the tools panel's Agents tab)

The tools panel's "Files" segment (kind segment, group "tools") must be on screen in every check, so an absent
Agents tab means the tab was left out, not that the whole panel went away.

Expected results, fixed before the run:

  A1 off-at-start     with post_ai false, the main-window line lists all three agent controls and the Files segment.
  A2 switch-on        Ctrl+, opens Settings on General; a click on its switch "Post-AI mode": within 2 s the
                      main-window line lists none of the three (Files still there) and config.xml holds post_ai true.
  A3 switch-off       with none of the three listed just before it, a second click on that switch: within 2 s all
                      three are back (Files still there) and config.xml holds post_ai false.
  A4 on-at-start      a new window started with post_ai true in config.xml: once drawn (1 s after its first
                      main-window line), its main-window line lists none of the three and does list Files.

docs/settings.md promises that Post-AI "applies server policy and hides agent UI immediately".

Prints one "PASS An name" or "FAIL An name: why" line per check, then PASS (exit 0) or FAIL (exit 1). With
--fault post-ai-ignored (a boltty-gpui built with the control-faults feature) a Post-AI change is written to the file
but not applied to the open window, and A2 must fail.
"""

import os
import shutil
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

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
)
FAULT = arg("--fault")
KEEP = "--keep" in ARGS

LIVE_SECONDS = 2.0  # how long Settings may take to open and a Post-AI change to show
SETTLE_SECONDS = 1.0  # how long a new window is given after its first main-window line
POST_AI_LABEL = "Post-AI mode"
# The agent controls: name -> (kind, label, group); group None matches any.
AGENT_CONTROLS = {
    "access": ("switch", "Agent access", None),
    "agent": ("segment", "Agent", "command-mode"),
    "agents": ("segment", "Agents", "tools"),
}
FILES_SEGMENT = ("segment", "Files", "tools")

NAMES = {
    "A1": "off-at-start",
    "A2": "switch-on",
    "A3": "switch-off",
    "A4": "on-at-start",
}

results = []


def check(number, passed, why=""):
    results.append(passed)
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


# ---------------------------------------------------------------- reading the record and the file


def main_controls(win):
    line = win.screen("main-window")
    return line.get("controls", []) if line else []


def matches(control, kind, label, group):
    return (
        control.get("kind") == kind
        and control.get("label") == label
        and (group is None or control.get("group") == group)
    )


def present(win):
    """The names of the agent controls the main-window line lists now, and whether it lists the Files segment."""
    controls = main_controls(win)
    found = {
        name
        for name, spec in AGENT_CONTROLS.items()
        if any(matches(c, *spec) for c in controls)
    }
    files = any(matches(c, *FILES_SEGMENT) for c in controls)
    return found, files


def all_shown(win):
    found, files = present(win)
    return files and found == set(AGENT_CONTROLS)


def none_shown(win):
    found, files = present(win)
    return files and not found


def observed(win):
    found, files = present(win)
    return f"agent controls listed {sorted(found)}, Files segment {'listed' if files else 'absent'}"


def config_value(path, key):
    try:
        found = ET.parse(path).getroot().find(key)
    except (ET.ParseError, OSError):
        return None
    return (found.text or "").strip() if found is not None else None


def settings_line(win):
    return win.screen("settings")


def settings_open(win):
    line = settings_line(win)
    return bool(line and line.get("controls"))


def post_ai_switch(win):
    line = settings_line(win)
    for control in line.get("controls", []) if line else []:
        if control.get("kind") == "switch" and control.get("label") == POST_AI_LABEL:
            return control
    return None


# ---------------------------------------------------------------- the checks


def off_at_start(win):
    shown = wait_for(lambda: all_shown(win), LIVE_SECONDS)
    check(
        "A1",
        shown,
        f"with post_ai false all three agent controls and Files should be listed ({observed(win)})",
    )


def open_settings(win):
    """Opens Settings with Ctrl+, and returns the Post-AI switch, or the reason it could not."""
    if not settings_open(win):
        win.key("ctrl+comma")
        if not wait_for(lambda: settings_open(win), LIVE_SECONDS):
            return None, f"Ctrl+, did not open Settings within {LIVE_SECONDS:g} s"
    control = post_ai_switch(win)
    if control is None:
        page = (settings_line(win) or {}).get("page")
        return None, f"no switch {POST_AI_LABEL!r} on the {page} page"
    if not control.get("visible", True):
        return None, f"the switch {POST_AI_LABEL!r} is out of view"
    return control, None


def flip(win, number, want_on):
    """Clicks the Post-AI switch and checks the window and the file within LIVE_SECONDS."""
    control, problem = open_settings(win)
    if problem:
        check(number, False, problem)
        return
    if not want_on and not none_shown(win):
        # "Back" needs them gone first: a window that never hid them would pass this check without doing anything.
        check(
            number,
            False,
            f"before the second click the agent controls should be gone, so their return can be seen ({observed(win)})",
        )
        win.click_box(control["box"])
        win.away()
        return
    path = win.config_path
    win.click_box(control["box"])
    win.away()
    wanted = "true" if want_on else "false"
    shown_test = none_shown if want_on else all_shown
    done = wait_for(
        lambda: shown_test(win) and config_value(path, "post_ai") == wanted,
        LIVE_SECONDS,
    )
    expected = "none of the three" if want_on else "all three"
    check(
        number,
        done,
        f"within {LIVE_SECONDS:g} s of the click the main window should list {expected} agent controls with "
        f"Files, and config.xml post_ai {wanted} ({observed(win)}; config.xml post_ai "
        f"{config_value(path, 'post_ai')!r}; switch checked {(post_ai_switch(win) or {}).get('checked')})",
    )


def on_at_start(win):
    time.sleep(SETTLE_SECONDS)
    check(
        "A4",
        none_shown(win),
        f"a window started with post_ai true should list none of the three agent controls and list Files "
        f"({observed(win)})",
    )


# ---------------------------------------------------------------- running it


def config_writer(post_ai):
    text = (
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        f"  <post_ai>{'true' if post_ai else 'false'}</post_ai>\n"
        "  <tools_panel>on</tools_panel>\n"
        "</boltty>\n"
    )

    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(text, encoding="utf-8")
        return path

    return write


def run_window(post_ai, numbers, steps):
    """Starts one window with post_ai set as given and runs `steps` (number, function of the window) in order."""
    work = Path(tempfile.mkdtemp(prefix="boltty-post-ai-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                keep=KEEP,
                config_file=config_writer(post_ai),
            )
        except Fail as error:
            for number in numbers:
                check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            for number, step in steps:
                try:
                    step(win)
                except (Fail, KeyError, IndexError, TypeError) as error:
                    check(number, False, f"stopped: {error!r}")
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    run_window(
        False,
        ("A1", "A2", "A3"),
        (
            ("A1", off_at_start),
            ("A2", lambda win: flip(win, "A2", True)),
            ("A3", lambda win: flip(win, "A3", False)),
        ),
    )
    run_window(True, ("A4",), (("A4", on_at_start),))
    passed = all(results) and len(results) == len(NAMES)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
