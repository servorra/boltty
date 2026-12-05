#!/usr/bin/python3
"""Gate for Settings > Terminal, "Line editor programs": the row that writes line_input_programs.

Usage: gate_line_programs.py [--app PATH] [--fault NAME] [--only LI1|LI2|LI3] [--keep]

Record contract (screen "settings", Settings > Terminal): the row with key "line_input_programs" is a field (kind
field, label "Line editor programs") in group row:line_input_programs, directly under the Ctrl+R row; while the list is
not empty the group also holds "Reset to default". The key is in config::DEFAULTS (empty), so the page reset covers it.

Expected results, fixed before the run.
  LI1 write         No line_input_programs in the file. "mytool" (a link to cat) reads with the terminal raw, so the
                    command input steps aside (command-input's aside is not null). In the field "mytool  other" (two
                    spaces), Enter: the file holds "mytool other". With Settings closed, within 5 s the input takes
                    keys again (aside null), and "hello", Enter reaches mytool, which writes it to the pane.
                    Fault line-programs-not-followed.
  LI2 bad input     A 16-character name, then "a/b": config.xml stays byte for byte, and the banner holds
                    "is not a program name". Fault line-programs-bad-written.
  LI3 reset         A fresh file shows no Reset. From "mytool other", each of these removes the key: the field emptied
                    and Enter; the row's Reset to default; Reset page to defaults. Fault line-programs-empty-kept.

Prints one "PASS LIn name" or "FAIL LIn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults
go in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import sys
import time

import rows_kit as kit

KEY = "line_input_programs"
GROUP = f"row:{KEY}"
REFUSED = "is not a program name"

GATE = kit.Gate(
    names={"LI1": "write", "LI2": "bad-input", "LI3": "reset"},
    faults={
        "line-programs-not-followed": "LI1",
        "line-programs-bad-written": "LI2",
        "line-programs-empty-kept": "LI3",
    },
)


def aside(win):
    """Why the first pane's command input steps aside, or None while it takes keys."""
    line = win.landmark_lines("command-input").get(0)
    if line is None:
        raise kit.Fail("no command-input landmark")
    return line.get("aside")


def field(win):
    return kit.reach(win, GROUP, kind="field")


def li1():
    wrong = []
    with GATE.window(programs=("mytool",)) as win:
        pane = win.panes()[0]
        kit.until(lambda: aside(win) is None, "the command input takes keys at the prompt", 15)
        win.send(0, f"stty -icanon -echo; {win.programs}/mytool\r")
        kit.until(lambda: aside(win) is not None, "the input steps aside for a raw reader it does not know", 10)
        time.sleep(1.0)
        if aside(win) is None:
            raise kit.Fail("the input takes keys before the program is listed")
        kit.open_page(win, "Terminal")
        kit.type_into(win, field(win), "mytool  other")
        kit.expect(wrong, KEY, lambda: kit.text_of(win, KEY), "mytool other")
        kit.close_settings(win)
        ok, got = kit.settles(lambda: aside(win), None, 5)
        if not ok:
            wrong.append(f"the input still steps aside ({got!r})")
        else:
            if "hello" in win.pane_text(pane):
                raise kit.Fail("the pane already shows hello")
            win.type("hello")
            win.key("Return")
            ok, _ = kit.settles(lambda: "hello" in win.pane_text(pane), True, 5)
            if not ok:
                wrong.append("mytool did not get the line")
    return wrong


def li2():
    wrong = []
    with GATE.window() as win:
        kit.open_page(win, "Terminal")
        before = kit.raw(win)
        for text in ("abcdefghijklmnop", "a/b"):
            kit.type_into(win, field(win), text)
            kit.unchanged(wrong, text, win, before)
            said = kit.banner(win)
            if REFUSED not in said:
                wrong.append(f"{text}: the banner says {said!r}, want {REFUSED!r} in it")
            # Escape takes back a typed text the field may still hold.
            if kit.ui.settings_open(win):
                win.key("Escape")
                time.sleep(0.4)
            kit.open_page(win, "Terminal")
    return wrong


def li3():
    wrong = []
    with GATE.window() as win:
        kit.open_page(win, "Terminal")
        field(win)
        if kit.on_page(win, GROUP, "Reset to default"):
            wrong.append("Reset to default on an empty list")
    ways = (
        ("emptied field", lambda win: kit.type_into(win, field(win), "")),
        ("Reset to default", lambda win: kit.click(win, kit.reach(win, GROUP, "Reset to default"))),
        ("page reset", kit.page_reset),
    )
    for what, reset in ways:
        with GATE.window({KEY: "mytool other"}) as win:
            kit.open_page(win, "Terminal")
            shown = kit.row_value(win, KEY)
            if shown != "mytool other":
                wrong.append(f"{what}: the row shows {shown!r}")
            reset(win)
            kit.expect(wrong, what, lambda: kit.text_of(win, KEY), None)
    return wrong


if __name__ == "__main__":
    sys.exit(GATE.run({"LI1": li1, "LI2": li2, "LI3": li3}))
