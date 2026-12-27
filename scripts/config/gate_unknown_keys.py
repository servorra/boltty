#!/usr/bin/env python3
"""Unknown config keys gate (Marc, 2026-11-28, Y86 A): an unknown key in the config file is ignored and named in a
notice in the window; the rest of the file still applies; it is never a config error.

Each check starts a real boltty window (side_window.SideWindow: a private Xvfb, an isolated HOME and XDG
folders, the control record) with a config file of its own. "Unknown" means a top-level key Boltty does not read;
fields inside agents, ai_models and language_servers entries keep their own errors and are not checked here.

The notice. The window's status-line notice (the main window's "notice" landmark, as gate_minor N9 and N13 read it)
holds, and the window's error output holds after "boltty: ", exactly one of these sentences, the keys in file order,
each followed by its line in config.xml (a JSON config has no lines, so " (line N)" is left out):
  one key       Unknown setting "K1" (line L1) in the config file is ignored; remove it or check its spelling
  two keys      Unknown settings "K1" (line L1) and "K2" (line L2) in the config file are ignored; remove them or
                check their spelling
  three keys    Unknown settings "K1" (line L1), "K2" (line L2) and "K3" (line L3) in the config file are ignored;
                remove them or check their spelling
  more (N)      Unknown settings "K1" (line L1), "K2" (line L2), "K3" (line L3) and <N - 3> more in the config file
                are ignored; remove them or check their spelling
A key longer than 64 characters is shown as its first 63 and "…". A key's control characters (below U+0020 and
U+007F) and bidirectional controls (U+202A..U+202E, U+2066..U+2069) are never shown raw.

Checks (a window each; "light" is the window's look, see is_light):
  U1 rest-applies     config.xml: theme light (line 3), new_window_panes 2, <frobnicate> on line 5, font_size 20. The
                      workspace has 2 panes; the pane's cell is JetBrains Mono's at 20 px (boltty_gate_app.gpui_cell,
                      12.0 px) within 0.05 px; the window is light; its error output holds neither "unknown config
                      field" nor "using the default settings".
  U2 notice           the U1 file: within 5 s the notice is the one-key sentence for "frobnicate" (line 5), and the
                      error output holds "boltty: " and that sentence.
  U3 several          config.xml with unknown editor_frobnicate (line 3), ai_frobnicate (line 4), a known theme light
                      (line 5), unknown zz_one (line 6) and zz_two (line 7): the notice is the "more" sentence naming
                      the first three, "and 1 more"; the window is light.
  U4 limits           config.xml with one unknown key of 300 "a"s (line 3) and k0000 .. k0499 (lines 4 to 503): the
                      window draws its first frame within 10 s; the notice is the "more" sentence with the long key
                      as 63 "a"s and "…", then "k0000" (line 4), "k0001" (line 5), "and 498 more"; every line of the
                      error output that holds "Unknown setting" is exactly "boltty: " and that sentence.
  U5 untrusted-name   config.json {"theme": "light", "evil<ESC>[31m<BEL><U+202E>x": 1}: the notice and every
                      error-output line that holds "Unknown setting" hold "evil" and none of the characters above;
                      the window is light.
  U6 json             config.json {"theme": "light", "frobnicate": 1}: the window is light and the notice is the
                      one-key sentence for "frobnicate" with no line.
  U7 server           the session server reads the same file and also applies the rest: config.xml with
                      command_input classic and an unknown key, and a .bashrc whose last line sets PS1='u86> ':
                      within 10 s a line of the first pane's text (owner API screen) starts with "u86>". With command_input editor
                      the window's input hides the shell's prompt, so the prompt shows only when the server read
                      classic. First, the same file without the unknown key must show "u86> " (or the check itself
                      does not work, and U7 fails saying so).
  U8 settings-file    config.xml with an unknown key on a line of its own ("  <frobnicate>yes</frobnicate>"): Ctrl+,
                      opens Settings with no error banner (the "error-banner" landmark absent or its text empty);
                      Appearance > Font size "+" clicked once: within 3 s the file holds <font_size>17</font_size>
                      (the window's 16 plus one step) and still holds the line "  <frobnicate>yes</frobnicate>"
                      unchanged.
  U9 real-errors      config.xml with <opacity>7</opacity> and an unknown key: the error output holds "opacity must
                      be", as before Y86; the unknown key is named in the notice or the error output.

Prints one "PASS Un name" or "FAIL Un name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each failing its check:
  unknown-key-fails U1 and U6 (the file is a config error again: the defaults are used),
  unknown-key-silent U2 (the key is ignored without a notice), unknown-prefix-error U3 (an unknown editor_ or ai_ key
  is still an error), notice-uncapped U4 (every key named, in full), notice-name-raw U5 (the key shown as written),
  server-unknown-key-fails U7 (the session server still rejects the file), save-drops-unknown U8 (a save from
  Settings leaves the unknown key out), bad-value-ignored U9 (every error is treated as an unknown key).

Usage: gate_unknown_keys.py [--app PATH] [--fault NAME] [--only Un] [--keep]
"""

import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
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
ONLY = arg("--only")

NAMES = {
    "U1": "rest-applies",
    "U2": "notice",
    "U3": "several",
    "U4": "limits",
    "U5": "untrusted-name",
    "U6": "json",
    "U7": "server",
    "U8": "settings-file",
    "U9": "real-errors",
}
FAULTS = {
    "unknown-key-fails": "U1",
    "unknown-key-silent": "U2",
    "unknown-prefix-error": "U3",
    "notice-uncapped": "U4",
    "notice-name-raw": "U5",
    "server-unknown-key-fails": "U7",
    "save-drops-unknown": "U8",
    "bad-value-ignored": "U9",
}
# unknown-key-fails also fails U6 (the JSON form of U1); FAULTS names the first check each fault is aimed at.
ALSO_FAILS = {"unknown-key-fails": ["U6"]}

NOTICE_SECONDS = 5.0
FIRST_FRAME_SECONDS = 10.0
PROMPT_SECONDS = 10.0
FILE_SECONDS = 3.0
SETTLE_SECONDS = 1.0
CELL_TOLERANCE = 0.05
PROMPT = "u86> "
# Light or dark from the pixels of the pane's lower right corner (an area no text reaches in these checks): the mean
# of 0.299 R + 0.587 G + 0.114 B over a 24 x 24 px square. The window's default themes (window_theme.rs chosen_id) have the
# backgrounds graphite-light #ffffff (luma 255) and graphite-dark #141414 (luma 20), so the two bounds leave room on
# both sides.
LIGHT_LUMA = 160
DARK_LUMA = 96
CORNER = 24
BAD_CHARS = (
    {chr(c) for c in range(0x20)}
    | {"\x7f"}
    | {chr(c) for c in (*range(0x202A, 0x202F), *range(0x2066, 0x206A))}
)
UNTRUSTED_KEY = "evil\x1b[31m\x07\u202ex"
LONG_KEY = "a" * 300
FIX = "remove {pronoun} or check {possessive} spelling"

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def shown(key):
    """A key as the notice shows it: at most 64 characters, the first 63 and "…" for a longer one."""
    return key if len(key) <= 64 else key[:63] + "…"


def sentence(keys):
    """The notice's sentence for `keys`, a list of (key, line or None) in file order (see the module docstring)."""

    def one(key, line):
        return f'"{shown(key)}"' + (f" (line {line})" if line is not None else "")

    named = [one(key, line) for key, line in keys[:3]]
    if len(keys) == 1:
        return (
            f"Unknown setting {named[0]} in the config file is ignored; "
            + FIX.format(pronoun="it", possessive="its")
        )
    if len(keys) == 2:
        listed = f"{named[0]} and {named[1]}"
    elif len(keys) == 3:
        listed = f"{named[0]}, {named[1]} and {named[2]}"
    else:
        listed = f"{named[0]}, {named[1]}, {named[2]} and {len(keys) - 3} more"
    return f"Unknown settings {listed} in the config file are ignored; " + FIX.format(
        pronoun="them", possessive="their"
    )


def xml_writer(lines, bashrc=None):
    """A config.xml writer whose settings are `lines` (each a whole line, without the newline), in that order after
    the two header lines, so the first of them is line 3. `bashrc`, when given, is added as the last line of the
    window's .bashrc (the home folder exists when the writer runs, and nothing writes .bashrc after it)."""

    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        if bashrc is not None:
            with (work / "home/.bashrc").open("a", encoding="utf-8") as rc:
                rc.write(bashrc + "\n")
        path = work / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            + "".join(line + "\n" for line in lines)
            + "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


# Settings every window here starts with, after the lines a check is about, so those keep their line numbers.
STEADY = [
    "  <restore_layout>false</restore_layout>",
    "  <animations>false</animations>",
    "  <cursor_blink>off</cursor_blink>",
]
STEADY_JSON = {
    "restore_layout": False,
    "animations": False,
    "cursor_blink": "off",
}


def with_window(step, config_file=None, config=None, extra_env=None):
    """Runs `step(win)` in a fresh window (config.xml from `config_file`, else config.json holding `config`); raises
    Fail when the window does not start."""
    work = Path(tempfile.mkdtemp(prefix="boltty-unknown-keys-"))
    try:
        win = SideWindow(
            work,
            APP,
            config or {},
            fault=FAULT,
            extra_env={"SHELL": "/bin/bash", **(extra_env or {})},
            keep=KEEP,
            config_file=config_file,
        )
        try:
            until(
                lambda: win.screen("main-window"),
                "the window draws",
                FIRST_FRAME_SECONDS,
            )
            time.sleep(SETTLE_SECONDS)
            return step(win)
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def wait_for(test, seconds):
    try:
        until(test, "condition", timeout=seconds)
        return True
    except Fail:
        return False


def notice(win):
    line = win.landmark_lines("notice").get(0) or {}
    return line.get("text") or ""


def unknown_lines(win):
    return [line for line in win.errors().splitlines() if "Unknown setting" in line]


def luma(win):
    """The mean luma of the CORNER x CORNER device px square at the lower right of the first pane's text area."""
    box = until(lambda: win.landmark_box("pane-text", 0), "the pane-text landmark", 10)
    image = win.shot("corner")
    x, y, w, h = box
    right, bottom = int(x + w) - 4, int(y + h) - 4
    square = image[bottom - CORNER : bottom, right - CORNER : right]
    return float(
        (
            0.299 * square[..., 0] + 0.587 * square[..., 1] + 0.114 * square[..., 2]
        ).mean()
    )


def look_problem(win, want_light=True):
    """None when the window looks as wanted, else why not."""
    value = luma(win)
    if want_light and value <= LIGHT_LUMA:
        return (
            f"the window is not light (luma {value:.0f}, light is above {LIGHT_LUMA})"
        )
    if not want_light and value >= DARK_LUMA:
        return f"the window is not dark (luma {value:.0f}, dark is below {DARK_LUMA})"
    return None


def cell_width(win):
    pane = win.pane_of(0)
    box = until(lambda: win.landmark_box("pane-text", 0), "the pane-text landmark", 10)
    cols = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)[
        "cols"
    ]
    return box[2] / cols if cols else 0.0


def notice_problem(win, want):
    """None when the notice becomes `want` within NOTICE_SECONDS, else why not."""
    if wait_for(lambda: notice(win) == want, NOTICE_SECONDS):
        return None
    return f"the notice is {notice(win)!r}, want {want!r}"


# ---------------------------------------------------------------- the checks


U1_LINES = [
    "  <theme>light</theme>",
    "  <new_window_panes>2</new_window_panes>",
    "  <frobnicate>yes</frobnicate>",
    "  <font_size>20</font_size>",
    *STEADY,
]


def rest_applies_and_notice():
    from boltty_gate_app import gpui_cell

    want_cell = gpui_cell("JetBrains Mono", 15, 1.0)[0]  # 15 pt = 20 px
    want = sentence([("frobnicate", 5)])

    def step(win):
        u1, u2 = [], []
        panes = len(win.panes())
        if panes != 2:
            u1.append(f"the workspace has {panes} panes, want 2")
        cell = cell_width(win)
        if abs(cell - want_cell) > CELL_TOLERANCE:
            u1.append(
                f"the cell is {cell:.3f} px, JetBrains Mono at 20 px is {want_cell:.3f}"
            )
        problem = look_problem(win)
        if problem:
            u1.append(problem)
        said = win.errors()
        for bad in ("unknown config field", "using the default settings"):
            if bad in said:
                u1.append(f"the error output says {bad!r}: {said.strip()[-200:]!r}")
        problem = notice_problem(win, want)
        if problem:
            u2.append(problem)
        if f"boltty: {want}" not in win.errors():
            u2.append(
                f"the error output lacks the sentence (it says {win.errors().strip()[-200:]!r})"
            )
        return u1, u2

    return step, want


def run_u1_u2():
    step, _ = rest_applies_and_notice()
    u1, u2 = with_window(step, config_file=xml_writer(U1_LINES))
    if not ONLY or ONLY == "U1":
        check("U1", not u1, "; ".join(u1))
    if not ONLY or ONLY == "U2":
        check("U2", not u2, "; ".join(u2))


def several():
    lines = [
        "  <editor_frobnicate>1</editor_frobnicate>",
        "  <ai_frobnicate>1</ai_frobnicate>",
        "  <theme>light</theme>",
        "  <zz_one>1</zz_one>",
        "  <zz_two>1</zz_two>",
        *STEADY,
    ]
    want = sentence(
        [("editor_frobnicate", 3), ("ai_frobnicate", 4), ("zz_one", 6), ("zz_two", 7)]
    )

    def step(win):
        problems = [p for p in (notice_problem(win, want), look_problem(win)) if p]
        return problems

    problems = with_window(step, config_file=xml_writer(lines))
    check("U3", not problems, "; ".join(problems))


def limits():
    lines = [f"  <{LONG_KEY}>1</{LONG_KEY}>"]
    lines += [f"  <k{n:04d}>1</k{n:04d}>" for n in range(500)]
    lines += STEADY
    keys = [(LONG_KEY, 3)] + [(f"k{n:04d}", 4 + n) for n in range(500)]
    want = sentence(keys)

    def step(win):
        problems = []
        problem = notice_problem(win, want)
        if problem:
            problems.append(problem[:400])
        said = unknown_lines(win)
        if not said:
            problems.append("the error output names no unknown setting")
        wrong = [line for line in said if line != f"boltty: {want}"]
        if wrong:
            problems.append(
                f"{len(wrong)} error-output lines differ, the first {wrong[0][:300]!r}"
            )
        return problems

    try:
        problems = with_window(step, config_file=xml_writer(lines))
    except Fail as error:
        problems = [f"no first frame within {FIRST_FRAME_SECONDS:g} s: {error}"]
    check("U4", not problems, "; ".join(problems))


def untrusted_name():
    config = {"theme": "light", UNTRUSTED_KEY: 1, **STEADY_JSON}

    def step(win):
        problems = []
        wait_for(lambda: "evil" in notice(win), NOTICE_SECONDS)
        texts = [("the notice", notice(win))] + [
            ("an error-output line", line) for line in unknown_lines(win)
        ]
        if "evil" not in notice(win):
            problems.append(f"the notice does not name the key: {notice(win)!r}")
        if not unknown_lines(win):
            problems.append("the error output names no unknown setting")
        for where, text in texts:
            raw = sorted({f"U+{ord(c):04X}" for c in text if c in BAD_CHARS})
            if raw:
                problems.append(f"{where} holds {', '.join(raw)} raw")
        problem = look_problem(win)
        if problem:
            problems.append(problem)
        return problems

    problems = with_window(step, config=config)
    check("U5", not problems, "; ".join(problems))


def json_form():
    config = {"theme": "light", "frobnicate": 1, **STEADY_JSON}
    want = sentence([("frobnicate", None)])

    def step(win):
        return [p for p in (look_problem(win), notice_problem(win, want)) if p]

    problems = with_window(step, config=config)
    check("U6", not problems, "; ".join(problems))


def prompt_shows(lines):
    """Whether the first pane shows the fixture's prompt within PROMPT_SECONDS: a line of its text that starts with
    the prompt (the screen text drops a line's trailing spaces, so the prompt's own space is not compared)."""

    def step(win):
        pane = win.pane_of(0)
        mark = PROMPT.rstrip()
        return wait_for(
            lambda: any(
                line.startswith(mark) for line in win.pane_text(pane).splitlines()
            ),
            PROMPT_SECONDS,
        )

    return with_window(step, config_file=xml_writer(lines, bashrc=f"PS1='{PROMPT}'"))


def server():
    classic = ["  <command_input>classic</command_input>", *STEADY]
    if not prompt_shows(classic):
        check(
            "U7",
            False,
            f"without an unknown key the pane never shows {PROMPT!r}, so the check itself does not work",
        )
        return
    shows = prompt_shows([classic[0], "  <frobnicate>yes</frobnicate>", *STEADY])
    check(
        "U7",
        shows,
        f"with an unknown key the pane never shows {PROMPT!r} within {PROMPT_SECONDS:g} s: the session server "
        "did not use command_input classic",
    )


UNKNOWN_LINE = "  <frobnicate>yes</frobnicate>"


def settings_file():
    def step(win):
        problems = []
        path = win.config_path
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+comma")

        def settings_open():
            box = win.landmark_box("settings-panel")
            line = win.screen("settings") or {}
            return bool(box and box != [0, 0, 0, 0] and line.get("controls"))

        if not wait_for(settings_open, 3.0):
            return ["Ctrl+, did not open Settings"]
        banner = win.landmark_lines("error-banner").get(0) or {}
        if banner.get("box") not in (None, [0, 0, 0, 0]) and banner.get("text"):
            problems.append(f"Settings shows an error banner: {banner.get('text')!r}")

        def controls():
            return (win.screen("settings") or {}).get("controls", [])

        page = next(
            (
                c
                for c in controls()
                if c.get("group") == "settings-pages" and c.get("label") == "Appearance"
            ),
            None,
        )
        if page is None:
            return problems + ["Settings has no Appearance page"]
        win.click_box(page["box"])
        if not wait_for(
            lambda: (win.screen("settings") or {}).get("page") == "Appearance", 3.0
        ):
            return problems + ["the Appearance page did not open"]
        def shown():
            return [c for c in controls() if c.get("visible", True) is not False]

        # The page is longer than the window, so the stepper is scrolled into view.
        for _ in range(20):
            plus = next((c for c in shown() if c.get("group") == "row:font_size" and c.get("label") == "+"), None)
            content = [c for c in shown() if c.get("group") != "settings-pages" and c.get("box")]
            if plus is not None or not content:
                break
            x, y, w, h = content[len(content) // 2]["box"]
            win.move(x + w // 2, y + h // 2)
            win.x("click", "--repeat", "3", "5")
            time.sleep(0.4)
        if plus is None:
            return problems + ["the Font size stepper's + is not on the page"]
        win.click_box(plus["box"])
        if not wait_for(
            lambda: "<font_size>17</font_size>" in path.read_text(encoding="utf-8"),
            FILE_SECONDS,
        ):
            problems.append(
                f"the file does not hold <font_size>17</font_size> within {FILE_SECONDS:g} s"
            )
        if UNKNOWN_LINE not in path.read_text(encoding="utf-8").splitlines():
            problems.append(f"the file lost the line {UNKNOWN_LINE!r}")
        return problems

    problems = with_window(step, config_file=xml_writer([UNKNOWN_LINE, *STEADY]))
    check("U8", not problems, "; ".join(problems))


def real_errors():
    lines = ["  <opacity>7</opacity>", "  <frobnicate>yes</frobnicate>", *STEADY]

    def step(win):
        problems = []
        wait_for(lambda: "frobnicate" in notice(win), NOTICE_SECONDS)
        said = win.errors()
        if "opacity must be" not in said:
            problems.append(
                f'the error output lacks "opacity must be": {said.strip()[-200:]!r}'
            )
        if "frobnicate" not in notice(win) and "frobnicate" not in said:
            problems.append(
                "the unknown key is named neither in the notice nor in the error output"
            )
        return problems

    problems = with_window(step, config_file=xml_writer(lines))
    check("U9", not problems, "; ".join(problems))


def main():
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(
            f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}",
            file=sys.stderr,
        )
        return 2
    steps = [
        (("U1", "U2"), run_u1_u2),
        (("U3",), several),
        (("U4",), limits),
        (("U5",), untrusted_name),
        (("U6",), json_form),
        (("U7",), server),
        (("U8",), settings_file),
        (("U9",), real_errors),
    ]
    for numbers, step in steps:
        if ONLY and ONLY not in numbers:
            continue
        try:
            step()
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            for number in numbers:
                if number not in results and (not ONLY or number == ONLY):
                    check(number, False, f"stopped: {error!r}")
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
