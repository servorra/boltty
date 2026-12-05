#!/usr/bin/python3
"""Gate for the tools panel's list on Settings > Appearance, Panels: which of Files, Changes, Recent and Agents the
tools panel offers (the config key tools).

Usage: gate_tools_row.py [--app PATH] [--fault NAME] [--only TL1|...|TL7] [--keep]

Record contract (screen "settings", Settings > Appearance): under the Tools panel row, four switch rows with keys
tools.files, tools.changes, tools.recent and tools.agents, in that order, each a switch labelled with the tool's name
in group row:<key>; while tools differs from the default, "Reset to default" in group row:tools.files.

Expected results, fixed before the run (the default is files, changes, recent, agents):
  TL1 off           A click on Recent: tools is [files, changes, agents], and the panel has no Recent segment.
  TL2 order         Files off, Recent off, Files on: tools is [files, changes, agents] (the file's order, not the
                    clicks'). Fault tools-written-in-click-order.
  TL3 default       Recent off, then on again: the file has no tools. Fault tools-default-kept.
  TL4 reset         From tools [agents]: Reset to default removes the key and all four are on; Reset page to defaults
                    removes it too. At the default there is no Reset to default.
  TL5 shown tool    With Recent shown in the panel, Recent off: the panel shows Files.
  TL6 none          All four off: tools is empty, and the window still opens Settings.
  TL7 keyboard      Tab to Recent, Space: tools is [files, changes, agents]; Space again: no tools in the file.

Prints one "PASS TLn name" or "FAIL TLn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults
go in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import sys
import time

import rows_kit as kit

TOOLS = ("files", "changes", "recent", "agents")
WITHOUT_RECENT = ["files", "changes", "agents"]
RESET_GROUP = "row:tools.files"

GATE = kit.Gate(
    names={
        "TL1": "off",
        "TL2": "order",
        "TL3": "default",
        "TL4": "reset",
        "TL5": "shown-tool",
        "TL6": "none",
        "TL7": "keyboard",
    },
    faults={"tools-written-in-click-order": "TL2", "tools-default-kept": "TL3"},
)


def control(win, tool):
    return kit.reach(win, f"row:tools.{tool}", tool.capitalize(), kind="switch")


def flip(win, tool):
    kit.click(win, control(win, tool))


def on(win):
    return [tool for tool in TOOLS if control(win, tool).get("checked")]


def panel(win):
    """{label: checked} of the tools panel's own switcher."""
    return {c.get("label"): c.get("checked") for c in win.controls() if c.get("group") == "tools"}


def appearance(win):
    kit.open_page(win, "Appearance")


def tools(win):
    return kit.tools_of(win)


def tl1():
    wrong = []
    with GATE.window() as win:
        appearance(win)
        flip(win, "recent")
        kit.expect(wrong, "tools", lambda: tools(win), WITHOUT_RECENT)
        kit.close_settings(win)
        ok, _ = kit.settles(lambda: "Recent" in panel(win), False)
        if not ok or "Files" not in panel(win):
            wrong.append(f"the panel's segments are {sorted(panel(win))}")
    return wrong


def tl2():
    wrong = []
    with GATE.window() as win:
        appearance(win)
        for tool in ("files", "recent", "files"):
            flip(win, tool)
        kit.expect(wrong, "tools", lambda: tools(win), WITHOUT_RECENT)
    return wrong


def tl3():
    wrong = []
    with GATE.window() as win:
        appearance(win)
        flip(win, "recent")
        kit.expect(wrong, "after off", lambda: tools(win), WITHOUT_RECENT)
        flip(win, "recent")
        kit.expect(wrong, "after on", lambda: tools(win), None)
    return wrong


def tl4():
    wrong = []
    with GATE.window() as win:
        appearance(win)
        control(win, "files")
        if kit.on_page(win, RESET_GROUP, "Reset to default"):
            wrong.append("Reset to default at the default")
    for what, reset in (
        ("Reset to default", lambda win: kit.click(win, kit.reach(win, RESET_GROUP, "Reset to default"))),
        ("Reset page", kit.page_reset),
    ):
        with GATE.window({"tools": ["agents"]}) as win:
            appearance(win)
            if on(win) != ["agents"]:
                wrong.append(f"{what}: from [agents] the controls show {on(win)}")
            reset(win)
            kit.expect(wrong, what, lambda: tools(win), None)
            ok, got = kit.settles(lambda: on(win), list(TOOLS))
            if not ok:
                wrong.append(f"{what}: on afterwards {got}")
    return wrong


def tl5():
    wrong = []
    with GATE.window() as win:
        segment = kit.until(
            lambda: next((c for c in win.controls() if c.get("group") == "tools" and c.get("label") == "Recent"), None),
            "the panel's Recent segment",
            5,
        )
        kit.click(win, segment)
        kit.until(lambda: panel(win).get("Recent"), "the panel shows Recent", 3)
        appearance(win)
        flip(win, "recent")
        kit.close_settings(win)
        ok, _ = kit.settles(lambda: bool(panel(win).get("Files")), True)
        if not ok:
            wrong.append(f"the panel's segments are {panel(win)}")
    return wrong


def tl6():
    wrong = []
    with GATE.window() as win:
        appearance(win)
        for tool in TOOLS:
            flip(win, tool)
        kit.expect(wrong, "tools", lambda: tools(win), [])
        kit.close_settings(win)
        time.sleep(1.0)
        if win.process.poll() is not None:
            wrong.append(f"the window exited: {win.errors()[-200:]}")
        else:
            appearance(win)
            if on(win):
                wrong.append(f"on afterwards {on(win)}")
    return wrong


def tl7():
    wrong = []
    with GATE.window() as win:
        appearance(win)
        recent = control(win, "recent")
        kit.tab_to(win, recent)
        win.key("space")
        kit.expect(wrong, "after Space", lambda: tools(win), WITHOUT_RECENT)
        win.key("space")
        kit.expect(wrong, "after Space again", lambda: tools(win), None)
    return wrong


if __name__ == "__main__":
    sys.exit(GATE.run({"TL1": tl1, "TL2": tl2, "TL3": tl3, "TL4": tl4, "TL5": tl5, "TL6": tl6, "TL7": tl7}))
