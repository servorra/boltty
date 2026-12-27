#!/usr/bin/python3
"""Gate for the agent tools on Settings > Agents: Add agent, Remove, up to 32 tools, and what a page reset leaves.

Usage: gate_agent_tools.py [--app PATH] [--fault NAME] [--only AG1|...|AG8] [--keep]

Record contract (screen "settings", Settings > Agents):
  - tool N (0 to 31) is the row with key "agents.N.acp_command": its landmark agent-tool-row (index N, field agent: the
    tool's name), its field and a button "Remove", both controls in group row:agents.N.acp_command.
  - "Add agent": a button in group agent-tools, absent at 32 tools. It opens in place: fields (kind field) labelled
    "Name" and "Command" and a button "Done", all in group agent-editor. Tab goes from Name to Command; Enter or Done
    adds the tool at the end and closes the editor. Escape (at most twice: the first may only take back the field's
    typing) closes the editor and leaves Settings open.
  - a refused value is said in the error banner (landmark error-banner), where Settings says every refused field.

Expected results, fixed before the run. D = Claude Code "claude", Codex "codex", Pi "pi" (the default tools);
F = name "Fake Tool", command "fake-tool --x".
  AG1 add           No agents in the file; Add agent, "Fake Tool", Tab, "fake-tool --x", Enter: within 3 s agents is
                    exactly D then F, the editor is closed, tool row 3 shows "Fake Tool", and the agent picker
                    (Ctrl+Shift+G) lists it. Fault agent-add-not-written.
  AG2 remove        File D then F; Remove on the Pi row: agents is exactly Claude Code, Codex, F, and the picker has no
                    Pi. A file with only F: Remove leaves an empty agents list. Fault agent-remove-wrong-row.
  AG3 kept data     File D with Codex's acp_command "codex-acp --x"; Remove on Claude Code, then add F: agents is
                    exactly Codex (with that acp_command), Pi, F. Fault agent-add-drops-acp.
  AG4 bad input     Empty name, empty command, a 257-byte name, each then Enter: config.xml is byte for byte as before;
                    the banner holds "Give the agent a name and a command." (the first two) and "at most 256 bytes"
                    (the third). Escape from a half-typed editor writes nothing. Fault agent-blank-written.
  AG5 limits        A file with 31 tools shows tool rows 0 to 30 and Add agent; adding one gives rows 0 to 31, the last
                    reachable by scrolling and by Tab, and no Add agent. Fault agent-rows-capped-16.
  AG6 reset         File D then F with agent_pane_access "off"; Reset page to defaults, Reset page: agent_pane_access
                    is gone and agents is exactly as before. Fault page-reset-clears-agents.
  AG7 AI off        With post_ai true the page has no tool row, no Remove and no Add agent.
                    Fault postai-agent-tool-rows.
  AG8 sheet again   The editor closed after typing in it, then opened again with Add agent: both fields are empty, and
                    with no click "x" gives "x" in Name, then Tab and "y" gives "y" in Command. Three times: closed with
                    Escape after a name alone; closed with Escape after a name and a command; closed with Done, which
                    adds F. Escape writes nothing. No planted fault.

Prints one "PASS AGn name" or "FAIL AGn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults
go in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import sys
import time

import rows_kit as kit

DEFAULTS = [
    {"name": "Claude Code", "command": "claude"},
    {"name": "Codex", "command": "codex"},
    {"name": "Pi", "command": "pi"},
]
FAKE = {"name": "Fake Tool", "command": "fake-tool --x"}
PROGRAMS = ("claude", "codex", "pi", "fake-tool")
MISSING = "Give the agent a name and a command."
TOO_LONG = "at most 256 bytes"

GATE = kit.Gate(
    names={
        "AG1": "add",
        "AG2": "remove",
        "AG3": "kept-data",
        "AG4": "bad-input",
        "AG5": "limits",
        "AG6": "page-reset",
        "AG7": "ai-off",
        "AG8": "sheet-again",
    },
    faults={
        "agent-add-not-written": "AG1",
        "agent-remove-wrong-row": "AG2",
        "agent-add-drops-acp": "AG3",
        "agent-blank-written": "AG4",
        "agent-rows-capped-16": "AG5",
        "page-reset-clears-agents": "AG6",
        "postai-agent-tool-rows": "AG7",
    },
)


def window(config=None):
    return GATE.window(config, programs=PROGRAMS)


def editor_open(win):
    return kit.on_page(win, "agent-editor")


def open_editor(win):
    kit.click(win, kit.reach(win, "agent-tools", "Add agent"))
    kit.until(lambda: editor_open(win), "the agent editor opens", 3)


def fill(win, name, command):
    """Opens the editor and types the name, Tab and the command, without Enter."""
    open_editor(win)
    kit.click(win, kit.reach(win, "agent-editor", "Name", kind="field"))
    if name:
        win.type(name)
    win.key("Tab")
    if command:
        win.type(command)


def add(win, tool):
    fill(win, tool["name"], tool["command"])
    win.key("Return")
    time.sleep(0.5)


def drop_editor(win):
    for _ in range(2):
        if editor_open(win):
            win.key("Escape")
            time.sleep(0.4)
    if editor_open(win) or not kit.ui.settings_open(win):
        raise kit.Fail("two Escapes did not close the agent editor and leave Settings open")


def tool_rows(win):
    """{index: name} for every tool row of the page, scrolled from top to bottom."""
    seen = {}

    def look():
        for index, line in win.landmark_lines("agent-tool-row").items():
            if any(line.get("box") or [0, 0, 0, 0]):
                seen[index] = line.get("agent")

    kit.sweep(win, look)
    return seen


def picker_tools(win):
    """The names the agent picker offers."""
    kit.close_settings(win)
    win.key("ctrl+shift+g")
    labels = kit.until(
        lambda: [
            c.get("label")
            for c in (win.screen("agent-picker") or {}).get("controls", [])
            if c.get("group") == "agent-picker-tools"
        ],
        "the agent picker lists its tools",
        3,
    )
    win.key("Escape")
    time.sleep(0.4)
    return labels


def ag1():
    wrong = []
    with window() as win:
        kit.open_page(win, "Agents")
        if kit.agents_of(win) is not None:
            raise kit.Fail("the gate's own file already has agents")
        add(win, FAKE)
        kit.expect(wrong, "agents", lambda: kit.agents_of(win), [*DEFAULTS, FAKE])
        if editor_open(win):
            wrong.append("the editor stays open after Enter")
        rows = tool_rows(win)
        if rows.get(3) != FAKE["name"]:
            wrong.append(f"tool rows {rows}")
        offered = picker_tools(win)
        if not any(FAKE["name"] in label for label in offered):
            wrong.append(f"the picker lists {offered}")
    return wrong


def ag2():
    wrong = []
    with window({"agents": [*DEFAULTS, FAKE]}) as win:
        kit.open_page(win, "Agents")
        kit.click(win, kit.reach(win, "row:agents.2.acp_command", "Remove"))
        kit.expect(wrong, "agents", lambda: kit.agents_of(win), [DEFAULTS[0], DEFAULTS[1], FAKE])
        offered = picker_tools(win)
        if any(label == "Pi" or label.startswith("Pi ") for label in offered):
            wrong.append(f"the picker still lists Pi: {offered}")
    with window({"agents": [FAKE]}) as win:
        kit.open_page(win, "Agents")
        kit.click(win, kit.reach(win, "row:agents.0.acp_command", "Remove"))
        kit.expect(wrong, "agents after removing the only tool", lambda: kit.agents_of(win), [])
    return wrong


def ag3():
    wrong = []
    codex = {**DEFAULTS[1], "acp_command": "codex-acp --x"}
    with window({"agents": [DEFAULTS[0], codex, DEFAULTS[2]]}) as win:
        kit.open_page(win, "Agents")
        kit.click(win, kit.reach(win, "row:agents.0.acp_command", "Remove"))
        kit.expect(wrong, "agents after Remove", lambda: kit.agents_of(win), [codex, DEFAULTS[2]])
        add(win, FAKE)
        kit.expect(wrong, "agents after Add", lambda: kit.agents_of(win), [codex, DEFAULTS[2], FAKE])
    return wrong


def ag4():
    wrong = []
    with window({"agents": DEFAULTS}) as win:
        kit.open_page(win, "Agents")
        before = kit.raw(win)
        cases = (
            ("empty name", "", "fake-tool --x", MISSING),
            ("empty command", "Fake Tool", "", MISSING),
            ("257-byte name", "n" * 257, "fake-tool --x", TOO_LONG),
        )
        for what, name, command, message in cases:
            fill(win, name, command)
            win.key("Return")
            kit.unchanged(wrong, what, win, before)
            said = kit.banner(win)
            if message not in said:
                wrong.append(f"{what}: the banner says {said!r}, want {message!r} in it")
            drop_editor(win)
        fill(win, "Fake Tool", "fake-tool")
        drop_editor(win)
        kit.unchanged(wrong, "Escape", win, before)
    return wrong


def ag5():
    wrong = []
    tools = [{"name": f"Tool {n:02}", "command": f"tool{n:02}"} for n in range(31)]
    last = {"name": "Tool 31", "command": "tool31"}
    with window({"agents": tools}) as win:
        kit.open_page(win, "Agents")
        rows = tool_rows(win)
        want = {n: tool["name"] for n, tool in enumerate(tools)}
        if rows != want:
            wrong.append(f"31 tools: rows {sorted(rows)}")
        add(win, last)
        kit.expect(wrong, "agents", lambda: kit.agents_of(win), [*tools, last])
        rows = tool_rows(win)
        if rows != {**want, 31: last["name"]}:
            wrong.append(f"32 tools: rows {sorted(rows)}")
        if kit.on_page(win, "agent-tools", "Add agent"):
            wrong.append("Add agent is still there at 32 tools")
        field = kit.reach(win, "row:agents.31.acp_command", kind="field")
        kit.tab_to(win, field)
    return wrong


def ag6():
    wrong = []
    with window({"agents": [*DEFAULTS, FAKE], "agent_pane_access": "off"}) as win:
        kit.open_page(win, "Agents")
        kit.page_reset(win)
        kit.expect(wrong, "agent_pane_access", lambda: kit.text_of(win, "agent_pane_access"), None)
        kit.expect(wrong, "agents", lambda: kit.agents_of(win), [*DEFAULTS, FAKE])
    return wrong


def ag7():
    wrong = []
    with window({"agents": DEFAULTS, "post_ai": True}) as win:
        kit.open_page(win, "Agents")
        rows = tool_rows(win)
        if rows:
            wrong.append(f"tool rows with AI off: {rows}")
        shown = [what for what, group in (("Add agent", "agent-tools"), ("the editor", "agent-editor"))
                 if kit.on_page(win, group)]
        if kit.on_page(win, "row:agents.0.acp_command", "Remove"):
            shown.append("Remove")
        if shown:
            wrong.append(f"shown with AI off: {shown}")
    return wrong


def sheet_text(win):
    """The text in the editor's fields, Name then Command, as the record has it."""
    fields = {c["label"]: c.get("field_text") for c in kit.ui.controls(win)
              if c.get("group") == "agent-editor" and c["kind"] == "field"}
    return fields.get("Name"), fields.get("Command")


def empty_again(win, wrong, what):
    """Opens the editor and types in it as it stands: a click would start the field's edit anew."""
    open_editor(win)
    time.sleep(0.5)
    steps = (("opened", (), ("", "")), ('"x" typed', ("x",), ("x", "")), ('Tab and "y"', ("Tab", "y"), ("x", "y")))
    for step, keys, want in steps:
        if keys:
            win.key(*keys)
        kit.expect(wrong, f"{what}, {step}", lambda: sheet_text(win), want, seconds=1.5)
    drop_editor(win)


def ag8():
    wrong = []
    with window({"agents": DEFAULTS}) as win:
        kit.open_page(win, "Agents")
        before = kit.raw(win)
        for what, name, command in (("after a name", "Old name", ""), ("after both", "Old name", "old-command")):
            fill(win, name, command)
            kit.expect(wrong, f"{what}, typed", lambda: sheet_text(win), (name, command))
            drop_editor(win)
            empty_again(win, wrong, what)
        kit.unchanged(wrong, "Escape", win, before)
        fill(win, FAKE["name"], FAKE["command"])
        kit.click(win, kit.reach(win, "agent-editor", "Done"))
        kit.expect(wrong, "agents after Done", lambda: kit.agents_of(win), [*DEFAULTS, FAKE])
        empty_again(win, wrong, "after Done")
        kit.expect(wrong, "agents at the end", lambda: kit.agents_of(win), [*DEFAULTS, FAKE])
    return wrong


if __name__ == "__main__":
    sys.exit(GATE.run({"AG1": ag1, "AG2": ag2, "AG3": ag3, "AG4": ag4, "AG5": ag5, "AG6": ag6, "AG7": ag7, "AG8": ag8}))
