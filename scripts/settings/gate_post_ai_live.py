#!/usr/bin/env python3
"""Gate for the "AI features" switch in Settings: the agent controls leave and come back at once, and the words
"Post-AI" reach no user.

Marc renamed the Post-AI switch on 2026-11-29: Settings > General shows "AI features", and turning it off is what
Post-AI mode was. The switch shows the opposite of the config key post_ai (checked = post_ai false), so every
expected switch state below is inverted from the earlier gate; the key, the --post-ai flag and the socket op keep the
name post_ai. "Post-AI" (or "Post AI") may not appear in anything a user reads: the window, the docs, the packaging
and the messages the programs send. AI features are on by default, with a first-start card that says so (Marc,
2026-11-29, reversing his Y93 C of the same day; scripts/settings/gate_ai_first_start.py); every window here writes
post_ai itself (false for A1-A3 and A6, true for A4), so none of them shows the card, and the default (no key: on,
no reset; "Reset to default: on" after turning off) is that gate's C4.

Usage: gate_post_ai_live.py [--app PATH] [--fault NAME] [--keep]

Runs boltty-gui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gui) under Xvfb at scale 1 in the side
tabs harness, with a config.xml the gate writes (tools_panel on, post_ai false, or true for A4), and reads the control
record of the main window and the file. The agent controls are three, matched in the main-window screen line:

  access   kind switch,  label "Agent access"                    (each pane's command bar)
  agent    kind segment, label "Agent",  group "command-mode"    (each pane's Shell | Agent switcher)
  agents   kind segment, label "Agents", group "tools"           (the tools panel's Agents tab)

The tools panel's "Files" segment (kind segment, group "tools") must be on screen in every check, so an absent
Agents tab means the tab was left out, not that the whole panel went away.

The switch is the control of kind switch labelled "AI features" on the settings screen. Its description is the text
of the settings-row-description landmark of its row (the settings-row landmark whose box holds the switch's centre
has the same index); the window writes that landmark with its text.

Expected results, fixed before the run:

  A1 ai-on-at-start   with post_ai false, the main-window line lists all three agent controls and the Files segment.
  A2 switch-off       Ctrl+, opens Settings on General; a click on its switch "AI features": within 2 s the
                      main-window line lists none of the three (Files still there), config.xml holds post_ai true, the
                      switch is not checked, and the window has sent the server a post_ai request itself (one more
                      "post_ai" line in its BOLTTY_REQUEST_LOG than before the click). The request is the live change:
                      without it the controls still go within 2 s, because the session server reloads the file on its
                      own and the window follows a server that turned AI off (agent_tabs.rs), so the controls alone
                      cannot tell a window that applies the change from one that waits for the server (found
                      2026-11-29 when post-ai-ignored passed A2 and failed only A3 and A10).
  A3 switch-on        with none of the three listed just before it, a second click on that switch: within 2 s all
                      three are back (Files still there), config.xml holds post_ai false, the switch is checked, and
                      the window has sent one more post_ai request.
  A4 off-at-start     a new window started with post_ai true in config.xml: once drawn (1 s after its first
                      main-window line), its main-window line lists none of the three and does list Files, and its
                      Settings switch "AI features" is not checked.
  A5 row-text         in the first window, before A2: the switch "AI features" is enabled and checked, and its
                      description is exactly DESCRIPTION.
  A6 locked           a window started with --post-ai (config.xml post_ai false): its main-window line lists none of
                      the three agent controls, and its switch "AI features" is not checked, not enabled, and its
                      description is exactly LOCKED_DESCRIPTION.
  A7 record-words     after the windows also showed the palette with "post" and with "ai" typed, Settings' Keys
                      page and the app menu ("Boltty menu", when the window has it), no control record of the three
                      windows matches the case-sensitive regular expression Post[- ]AI.
  A8 docs-words       README.md, every docs/*.md and every file under packaging/ have no line matching Post[- ]AI.
                      CHANGELOG.md is history and is not read, and neither is other release history: an RPM spec's
                      %changelog section (packaging/fedora/boltty.spec keeps its 1.0.0 entries as written; the maintainer,
                      2026-11-29) and a debian/changelog.
  A9 program-words    no Rust string literal (text between double quotes on one line) in the src folders of
                      boltty-core, boltty-gui, boltty-state and boltty-api matches Post[- ]AI; files named *tests.rs
                      and tests/ folders are left out. These hold every message the programs send: the window's
                      notices and start errors, and the session server's refusals ("agents are off ...", "ai help is
                      off ..."), which `boltty mcp` prints and docs/agent-api.md quotes. The legacy window
                      (crates/boltty) is left as it is (the maintainer, 2026-11-29, R2 A).
  A10 stale-look      a window with post_ai false started with BOLTTY_AGENT_LOOK_DELAY_MS=500 (control-faults builds
                      only: each agent_look reply is held 500 ms on its background thread after the server answered,
                      before the window reads it). Once all three agent controls are listed: Settings, a click on
                      "AI features" (off), then 0.2 s later a second click (on), both inside the 500 ms a look in
                      flight is held. Within 2 s of the second click all three agent controls are listed, and they stay
                      listed in every main-window line written over the next 3 s (sampled every 0.1 s), and config.xml
                      holds post_ai false at the end. A reply sent before the switch-on must not turn the window back
                      to AI off (a race found in agent_tabs.rs, 2026-11-29).

Prints one "PASS An name" or "FAIL An name: why" line per check, then PASS (exit 0) or FAIL (exit 1).

Planted faults; each must make the gate FAIL:
  post-ai-ignored       (window, control-faults) a change is written to the file but not applied to the open window
                        (no post_ai request): A2 fails (no request), and A3 and A10 (nothing brings the controls back).
  ai-features-old-label (window, control-faults) the switch is labelled "Post-AI mode" again: A2, A5 and A7 fail.
  ai-features-inverted  (window, control-faults) the switch shows post_ai itself instead of its opposite: A2 and A5
                        fail.
  stale-look-followed   (window, control-faults) an agent_look reply sent before a change is followed anyway (the
                        old behaviour): A10 fails.
  docs-post-ai          (the gate's input) A8 reads docs/settings.md with the line "Post-AI mode" added.
  source-post-ai        (the gate's input) A9 reads boltty-gui's general.rs with the line `"Post-AI mode",` added.
"""

import os
import re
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
    arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gui"))
)
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
WINDOW_FAULTS = {
    "post-ai-ignored",
    "ai-features-old-label",
    "ai-features-inverted",
    "stale-look-followed",
}
LOOK_DELAY_MS = 500  # BOLTTY_AGENT_LOOK_DELAY_MS for A10
FLIP_GAP_SECONDS = 0.2  # A10: off, then on, inside the held look
STAY_SECONDS = 3.0  # A10: the controls stay this long
GATE_FAULTS = {"docs-post-ai", "source-post-ai"}

LIVE_SECONDS = (
    2.0  # how long Settings may take to open and a change of the switch to show
)
SETTLE_SECONDS = 1.0  # how long a new window is given after its first main-window line
SWITCH_LABEL = "AI features"
DESCRIPTION = (
    "Agents, Ask and the help panel. Off gives a plain terminal with tabs and splits."
)
LOCKED_DESCRIPTION = (
    "Restart the server without --post-ai to turn AI features on: run boltty-gui server restart."
)
OLD_WORDS = re.compile(r"Post[- ]AI")
# The agent controls: name -> (kind, label, group); group None matches any.
AGENT_CONTROLS = {
    "access": ("switch", "Agent access", None),
    "agent": ("segment", "Agent", "command-mode"),
    "agents": ("segment", "Agents", "tools"),
}
FILES_SEGMENT = ("segment", "Files", "tools")

NAMES = {
    "A1": "ai-on-at-start",
    "A2": "switch-off",
    "A3": "switch-on",
    "A4": "off-at-start",
    "A5": "row-text",
    "A6": "locked",
    "A7": "record-words",
    "A8": "docs-words",
    "A9": "program-words",
    "A10": "stale-look",
}

results = []
records = []  # every window's control record, for A7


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


def ai_switch(win):
    line = settings_line(win)
    for control in line.get("controls", []) if line else []:
        if control.get("kind") == "switch" and control.get("label") == SWITCH_LABEL:
            return control
    return None


def inside(box, x, y):
    return box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3]


def description(win, control):
    """The text of the description landmark of the settings row that holds `control`, or None."""
    x = control["box"][0] + control["box"][2] / 2
    y = control["box"][1] + control["box"][3] / 2
    rows = win.landmark_lines("settings-row")
    index = next(
        (
            i
            for i, line in rows.items()
            if line.get("box") and inside(line["box"], x, y)
        ),
        None,
    )
    if index is None:
        return None
    return win.landmark_lines("settings-row-description").get(index, {}).get("text")


# ---------------------------------------------------------------- the checks


def ai_on_at_start(win):
    shown = wait_for(lambda: all_shown(win), LIVE_SECONDS)
    check(
        "A1",
        shown,
        f"with post_ai false all three agent controls and Files should be listed ({observed(win)})",
    )


def open_settings(win):
    """Opens Settings with Ctrl+, and returns the switch "AI features", or the reason it could not."""
    if not settings_open(win):
        win.key("ctrl+comma")
        if not wait_for(lambda: settings_open(win), LIVE_SECONDS):
            return None, f"Ctrl+, did not open Settings within {LIVE_SECONDS:g} s"
    control = ai_switch(win)
    if control is None:
        page = (settings_line(win) or {}).get("page")
        labels = [
            c.get("label")
            for c in (settings_line(win) or {}).get("controls", [])
            if c.get("kind") == "switch"
        ]
        return (
            None,
            f"no switch {SWITCH_LABEL!r} on the {page} page (switches {labels})",
        )
    if not control.get("visible", True):
        return None, f"the switch {SWITCH_LABEL!r} is out of view"
    return control, None


def row_text(win):
    control, problem = open_settings(win)
    if problem:
        check("A5", False, problem)
        return
    text = description(win, control)
    check(
        "A5",
        control.get("enabled") is True
        and control.get("checked") is True
        and text == DESCRIPTION,
        f"want enabled, checked and the description {DESCRIPTION!r}; observed enabled {control.get('enabled')}, "
        f"checked {control.get('checked')}, description {text!r}",
    )


def flip(win, number, ai_on):
    """Clicks the switch "AI features" and checks the window and the file within LIVE_SECONDS; ai_on is the state
    the click should bring."""
    control, problem = open_settings(win)
    if problem:
        check(number, False, problem)
        return
    if ai_on and not none_shown(win):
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
    asked_before = post_ai_requests(win)
    win.click_box(control["box"])
    win.away()
    wanted = "false" if ai_on else "true"
    shown_test = all_shown if ai_on else none_shown

    def done():
        switch = ai_switch(win) or {}
        return (
            shown_test(win)
            and config_value(path, "post_ai") == wanted
            and switch.get("checked") is ai_on
            and post_ai_requests(win) > asked_before
        )

    finished = wait_for(done, LIVE_SECONDS)
    expected = "all three" if ai_on else "none of the three"
    check(
        number,
        finished,
        f"within {LIVE_SECONDS:g} s of the click the main window should list {expected} agent controls with "
        f"Files, config.xml post_ai {wanted}, the switch checked {ai_on}, and the window itself should have asked "
        f"the server (a post_ai request) ({observed(win)}; config.xml post_ai {config_value(path, 'post_ai')!r}; "
        f"switch checked {(ai_switch(win) or {}).get('checked')}; post_ai requests {asked_before} -> "
        f"{post_ai_requests(win)})",
    )


def post_ai_requests(win):
    """How many post_ai requests the window has sent (its BOLTTY_REQUEST_LOG, one operation name per line)."""
    log = win.env.get("BOLTTY_REQUEST_LOG")
    try:
        return sum(
            1
            for line in Path(log).read_text(encoding="utf-8").splitlines()
            if line.split()[:1] == ["post_ai"]
        )
    except (OSError, TypeError):
        return 0


def off_at_start(win):
    time.sleep(SETTLE_SECONDS)
    hidden = none_shown(win)
    control, problem = open_settings(win)
    checked = None if control is None else control.get("checked")
    check(
        "A4",
        hidden and control is not None and checked is False,
        f"a window started with post_ai true should list none of the three agent controls, list Files and show "
        f"the switch not checked ({observed(win)}; switch: {problem or f'checked {checked}'})",
    )


def locked(win):
    time.sleep(SETTLE_SECONDS)
    hidden = none_shown(win)
    control, problem = open_settings(win)
    if problem:
        check("A6", False, f"{problem} ({observed(win)})")
        return
    text = description(win, control)
    check(
        "A6",
        hidden
        and control.get("checked") is False
        and control.get("enabled") is False
        and text == LOCKED_DESCRIPTION,
        f"want no agent controls, the switch not checked and not enabled, and the description "
        f"{LOCKED_DESCRIPTION!r}; observed {observed(win)}, checked {control.get('checked')}, enabled "
        f"{control.get('enabled')}, description {text!r}",
    )


def show_more(win):
    """Shows what else could name the mode: the palette with "post" and with "ai" typed, Settings' Keys page and the
    app menu. Nothing here is a check; A7 reads the record afterwards."""
    if settings_open(win):
        page = next(
            (
                c
                for c in settings_line(win).get("controls", [])
                if c.get("kind") == "list-row" and c.get("label") == "Keys"
            ),
            None,
        )
        if page:
            win.click_box(page["box"])
            time.sleep(0.6)
        win.key("Escape")
        time.sleep(0.6)
    for words in ("post", "ai"):
        win.key("ctrl+shift+p")
        time.sleep(0.6)
        win.type(words)
        time.sleep(0.6)
        win.key("Escape")
        time.sleep(0.4)
    menu = next(
        (c for c in main_controls(win) if c.get("label") == "Boltty menu"), None
    )
    if menu:
        win.click_box(menu["box"])
        time.sleep(0.6)
        win.key("Escape")
        time.sleep(0.4)


# ---------------------------------------------------------------- the files


def lines_matching(paths, extra=None):
    """(path, line number, line) for every line of `paths` matching OLD_WORDS; extra maps a path to a line the
    planted fault adds to it."""
    found = []
    for path in paths:
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        if extra and path in extra:
            text += "\n" + extra[path] + "\n"
        # Release history stays as written, as CHANGELOG.md does: a Debian changelog, and an RPM spec's %changelog
        # section (to the end of the file, where rpm keeps it). The spec's description and the rest are read.
        if path.name == "changelog" and path.parent.name == "debian":
            continue
        for number, line in enumerate(text.splitlines(), 1):
            if path.suffix == ".spec" and line.startswith("%changelog"):
                break
            if OLD_WORDS.search(line):
                found.append((path.relative_to(REPO), number, line.strip()))
    return found


def docs_words():
    paths = [REPO / "README.md", *sorted((REPO / "docs").glob("*.md"))]
    paths += sorted(p for p in (REPO / "packaging").rglob("*") if p.is_file())
    extra = (
        {REPO / "docs/settings.md": "Post-AI mode"} if FAULT == "docs-post-ai" else None
    )
    found = lines_matching(paths, extra)
    check("A8", not found, f"{len(found)} lines name Post-AI, first {found[:5]}")


LITERAL = re.compile(r'"(?:[^"\\]|\\.)*"')


def program_words():
    paths = []
    for crate in ("boltty-core", "boltty-gui", "boltty-state", "boltty-api"):
        paths += sorted(
            p
            for p in (REPO / "crates" / crate / "src").rglob("*.rs")
            if not p.name.endswith("tests.rs")
            and "tests" not in p.relative_to(REPO).parts
        )
    general = REPO / "crates/boltty-gui/src/settings/pages/general.rs"
    extra = {general: '"Post-AI mode",'} if FAULT == "source-post-ai" else {}
    found = []
    for path in paths:
        text = path.read_text(encoding="utf-8", errors="replace")
        if path in extra:
            text += "\n" + extra[path] + "\n"
        for number, line in enumerate(text.splitlines(), 1):
            if any(OLD_WORDS.search(literal) for literal in LITERAL.findall(line)):
                found.append((path.relative_to(REPO), number, line.strip()))
    check(
        "A9", not found, f"{len(found)} string literals name Post-AI, first {found[:5]}"
    )


def record_words():
    found = []
    for path in records:
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        found += sorted(
            {
                m.group(0) + ": " + text[max(0, m.start() - 80) : m.end() + 40]
                for m in OLD_WORDS.finditer(text)
            }
        )
    check(
        "A7",
        bool(records) and not found,
        f"{len(found)} places in the control records name Post-AI, first {found[:3]}"
        if records
        else "no control record was written",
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


def stale_look(win):
    """A10: off then on inside a held agent_look reply; the controls come back and stay."""
    if not wait_for(lambda: all_shown(win), LIVE_SECONDS):
        check(
            "A10",
            False,
            f"the agent controls are not listed at the start ({observed(win)})",
        )
        return
    control, problem = open_settings(win)
    if problem:
        check("A10", False, problem)
        return
    win.click_box(control["box"])
    time.sleep(FLIP_GAP_SECONDS)
    win.click_box(control["box"])
    win.away()
    if not wait_for(lambda: all_shown(win), LIVE_SECONDS):
        check(
            "A10",
            False,
            f"within {LIVE_SECONDS:g} s of switching back on the controls are not listed ({observed(win)})",
        )
        return
    deadline = time.monotonic() + STAY_SECONDS
    while time.monotonic() < deadline:
        if not all_shown(win):
            check(
                "A10",
                False,
                f"the agent controls went away after switching back on ({observed(win)})",
            )
            return
        time.sleep(0.1)
    stored = config_value(win.config_path, "post_ai")
    check(
        "A10",
        stored == "false",
        f"config.xml post_ai {stored!r} at the end, want 'false'",
    )


def run_window(post_ai, numbers, steps, args=(), extra_env=None, request_log=False):
    """Starts one window with post_ai set as given and runs `steps` (number, function of the window) in order; the
    window's control record is kept for A7. request_log gives the window a BOLTTY_REQUEST_LOG (A2, A3)."""
    work = Path(tempfile.mkdtemp(prefix="boltty-post-ai-"))
    keep_record = Path(tempfile.mkdtemp(prefix="boltty-ai-record-"))
    extra_env = dict(extra_env or {})
    if request_log:
        extra_env["BOLTTY_REQUEST_LOG"] = str(work / "requests.log")
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT if FAULT in WINDOW_FAULTS else None,
                keep=KEEP,
                config_file=config_writer(post_ai),
                args=args,
                extra_env=extra_env,
            )
        except Fail as error:
            for number in numbers:
                check(number, False, f"the window did not start: {error}")
            shutil.rmtree(keep_record, ignore_errors=True)
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            for number, step in steps:
                try:
                    step(win)
                except (Fail, KeyError, IndexError, TypeError) as error:
                    check(number, False, f"stopped: {error!r}")
            try:
                show_more(win)
            except (Fail, KeyError, IndexError, TypeError) as error:
                print(
                    f"note: showing the palette, Keys and the app menu stopped: {error!r}",
                    flush=True,
                )
        finally:
            if Path(win.record_path).exists():
                copy = keep_record / "controls.jsonl"
                shutil.copyfile(win.record_path, copy)
                records.append(copy)
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    if FAULT is not None and FAULT not in WINDOW_FAULTS | GATE_FAULTS:
        print(f"unknown fault {FAULT!r}; known: {sorted(WINDOW_FAULTS | GATE_FAULTS)}")
        return 2
    run_window(
        False,
        ("A1", "A5", "A2", "A3"),
        (
            ("A1", ai_on_at_start),
            ("A5", row_text),
            ("A2", lambda win: flip(win, "A2", False)),
            ("A3", lambda win: flip(win, "A3", True)),
        ),
        request_log=True,
    )
    run_window(True, ("A4",), (("A4", off_at_start),))
    run_window(False, ("A6",), (("A6", locked),), args=("--post-ai",))
    run_window(
        False,
        ("A10",),
        (("A10", stale_look),),
        extra_env={"BOLTTY_AGENT_LOOK_DELAY_MS": str(LOOK_DELAY_MS)},
    )
    record_words()
    docs_words()
    program_words()
    for path in records:
        shutil.rmtree(path.parent, ignore_errors=True)
    passed = all(results) and len(results) == len(NAMES)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
