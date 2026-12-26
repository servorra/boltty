#!/usr/bin/python3
"""Gate for the Settings rows that bring agents back after a restart: the mode, each agent's commands and their fill
buttons.

Usage: gate_restore_settings.py [--app PATH] [--fault NAME] [--only W2|...|W6] [--keep]

Record contract (screen "settings"):
  - Settings > Sessions has the row with key restore_agents, its value the choice's text, its control a menu button in
    group row:restore_agents that opens the popover screen model-menu, a menu-item for each choice. The lines under it are the
    landmarks settings-note, their buttons the controls of group settings-notes.
  - Settings > Agents has, under each agent N, the rows agents.N.resume_command and
    agents.N.resume_conversation_command, their field (kind field) and their fill button (label "Use " and what it
    writes) in group row:KEY. For an agent that cannot tell its conversation the second row has no field and its value
    is the sentence it shows.

Expected results, fixed before the run:
  W2 mode           The row says "Also those I typed" and the file has no restore_agents; choosing "Only those started
                    from Boltty" writes boltty, "Off" writes off; Reset to default takes the key out.
                    Fault restore-agents-row-not-written.
  W3 conversation   In an agent's Resume this pane's conversation: "gate --open {conversation}" is written as it is; one
                    without {conversation}, with it twice or inside a word leaves config.xml byte for byte as it was and
                    the banner says "Write {conversation} where the conversation's id goes."; emptied, the key is gone.
                    Fault placeholder-not-required.
  W2b its lines     Under the row one line for each agent without a Resume command, "NAME · No Resume command: comes
                    back as a shell"; its Set in Agents opens Agents with the keyboard in that agent's Resume command.
                    None with Off.
  W2c greyed        With Restore layout off the row is greyed, without those lines and without a menu.
  W4 bad mode       restore_agents "sometimes" in the file: the error the window writes on standard error, and
                    Settings' error banner, name the key and "off", "boltty" and "typed".
  W5 who has one    Fill buttons for exactly: claude (both fields), codex (Resume command alone) and pi (both), a path
                    kept in what is written; none for a command with flags, a wrapper, another program, or a field that
                    holds text. codex and agy have no conversation field but "NAME does not tell its conversation yet."
                    Opening the page writes nothing. Faults fill-for-any-command, fill-over-text.
  W6 a click        writes that one field and nothing else, puts the keyboard in it and takes the button away; no agent
                    program starts. The field emptied: the key is gone and the button is back. Text typed and not yet
                    entered: no button. Text entered: written as typed, no button.
                    Faults fill-writes-both, fill-starts-agent.

Prints one "PASS Wn name" or "FAIL Wn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults go
in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import json
import sys
import time

import rows_kit as kit

NEEDS_PLACE = "Write {conversation} where the conversation's id goes."
AGENTS = [
    {"name": "Bare one", "command": "claude"},
    {"name": "Bare two", "command": "codex"},
    {"name": "With a path", "command": "/opt/gate/pi"},
    {"name": "With flags", "command": "claude --model x"},
    {"name": "Wrapper", "command": "claude-work"},
    {"name": "Silent", "command": "agy"},
    {"name": "Set by hand", "command": "pi", "resume_command": "pi --mine"},
]
# By agent: the fill button of Resume command and of Resume this pane's conversation.
BUTTONS = [
    ("Use claude --continue", "Use claude --resume {conversation}"),
    ("Use codex resume --last", None),
    ("Use /opt/gate/pi --continue", "Use /opt/gate/pi --session {conversation}"),
    (None, None),
    (None, None),
    (None, None),
    (None, "Use pi --session {conversation}"),
]
CHOICES = ["Off", "Only those started from Boltty", "Also those I typed"]
SILENT = {1: "Bare two", 5: "Silent"}
RECORDER = '#!/bin/sh\necho "$0 $*" >> "$HOME/started"\nexec cat\n'

GATE = kit.Gate(
    names={
        "W2": "mode",
        "W2b": "its-lines",
        "W2c": "greyed",
        "W3": "conversation-command",
        "W4": "bad-mode",
        "W5": "who-has-a-button",
        "W6": "a-click",
    },
    faults={
        "restore-agents-row-not-written": "W2",
        "placeholder-not-required": "W3",
        "fill-for-any-command": "W5",
        "fill-over-text": "W5",
        "fill-writes-both": "W6",
        "fill-starts-agent": "W6",
    },
)


def row(place, conversation=False):
    return f"row:agents.{place}.resume_{'conversation_' if conversation else ''}command"


def fills(win, group):
    """The labels of the group's fill buttons, anywhere on the page."""
    return [
        c.get("label")
        for c in kit.ui.controls(win)
        if c.get("group") == group and str(c.get("label") or "").startswith("Use ")
    ]


def offered(win, mark=0):
    """The choices of the open menu by label, from the record since line `mark`."""
    lines = [line for line in win.records()[mark:] if line.get("record") == "screen" and line.get("screen") == "model-menu"]
    controls = lines[-1].get("controls", []) if lines else []
    return {item.get("label"): item for item in controls if item.get("kind") == "menu-item"}


def menu_button(win):
    """The row's own control, in view; a changed row has a Reset to default button beside it."""
    # Only scrolled to when it is not in view: that goes through the whole page.
    if not kit.find(win, "row:restore_agents"):
        kit.reach(win, "row:restore_agents")
    found = [c for c in kit.ui.controls(win) if c.get("group") == "row:restore_agents"]
    return next(c for c in found if c.get("label") != "Reset to default")


def choose(win, label):
    mark = len(win.records())
    kit.click(win, menu_button(win))
    item = kit.until(lambda: offered(win, mark).get(label), f"the menu offers {label!r}", 3)
    if list(offered(win, mark)) != CHOICES:
        raise kit.Fail(f"the menu offers {list(offered(win, mark))}, want {CHOICES}")
    kit.click(win, item)


def notes(win):
    """The texts of the lines under the rows of the open page. A landmark's last line stays in the record when it is no
    longer drawn; the lines' buttons are in the screen's own list, which each frame writes anew."""
    drawn = sum(control.get("group") == "settings-notes" for control in kit.ui.controls(win))
    lines = sorted(win.landmark_lines("settings-note").items())
    return [str(line.get("text")) for _, line in lines[:drawn]]


def w2():
    wrong = []
    with GATE.window({"restore_layout": True}) as win:
        kit.open_page(win, "Sessions")
        if kit.row_value(win, "restore_agents") != "Also those I typed" or kit.text_of(win, "restore_agents"):
            wrong.append(f"at first the row says {kit.row_value(win, 'restore_agents')!r}")
        for label, value in (("Only those started from Boltty", "boltty"), ("Off", "off")):
            choose(win, label)
            kit.expect(wrong, label, lambda: kit.text_of(win, "restore_agents"), value)
        kit.click(win, kit.reach(win, "row:restore_agents", "Reset to default"))
        kit.expect(wrong, "after the reset", lambda: kit.text_of(win, "restore_agents"), None)
    return wrong


def w2b():
    wrong = []
    agents = [{"name": "No command", "command": "gate-one"}, {**AGENTS[6], "name": "Has one"}]
    line = "No command · No Resume command: comes back as a shell"
    with GATE.window({"restore_layout": True, "agents": agents}) as win:
        kit.open_page(win, "Sessions")
        kit.reach(win, "row:restore_agents")
        if notes(win) != [line]:
            wrong.append(f"the lines under the row are {notes(win)}, want {[line]}")
        choose(win, "Off")
        if not kit.settles(lambda: notes(win), [])[0]:
            wrong.append(f"with Off the lines are still there: {notes(win)}")
        choose(win, "Also those I typed")
        kit.click(win, kit.reach(win, "settings-notes", "Set in Agents"))
        kit.until(lambda: (win.screen("settings") or {}).get("page") == "Agents", "Set in Agents opens Agents", 3)
        field = kit.reach(win, row(0), kind="field")
        if (win.screen("settings") or {}).get("focus") != field["id"]:
            wrong.append("Set in Agents does not put the keyboard in that agent's Resume command")
    return wrong


def w2c():
    wrong = []
    agents = [{"name": "No command", "command": "gate-one"}]
    with GATE.window({"restore_layout": False, "agents": agents}) as win:
        before = kit.raw(win)
        kit.open_page(win, "Sessions")
        control = menu_button(win)
        if control.get("enabled") is not False:
            wrong.append("with Restore layout off the row is not greyed")
        if notes(win):
            wrong.append(f"with Restore layout off the lines are there: {notes(win)}")
        mark = len(win.records())
        kit.click(win, control)
        time.sleep(1)
        if offered(win, mark):
            wrong.append("the greyed row opens its menu")
        kit.unchanged(wrong, "a click on the greyed row", win, before)
    return wrong


def w3():
    wrong = []
    entry = {"name": "Gate agent", "command": "gate"}
    good = "gate --open {conversation}"
    with GATE.window({"agents": [entry]}) as win:
        kit.open_page(win, "Agents")
        field = lambda: kit.reach(win, row(0, True), kind="field")
        kit.type_into(win, field(), good)
        kit.expect(
            wrong, "a good one", lambda: kit.agents_of(win), [{**entry, "resume_conversation_command": good}]
        )
        before = kit.raw(win)
        for text in ("gate --open", "gate {conversation} {conversation}", "gate --open={conversation}"):
            kit.type_into(win, field(), text)
            kit.unchanged(wrong, repr(text), win, before)
            if NEEDS_PLACE not in kit.banner(win):
                wrong.append(f"{text!r}: the banner says {kit.banner(win)!r}")
        kit.type_into(win, field(), "")
        kit.expect(wrong, "emptied", lambda: kit.agents_of(win), [entry])
    return wrong


def w4():
    wrong = []
    with GATE.window({"restore_agents": "sometimes"}) as win:
        kit.settles(lambda: "restore_agents" in win.errors(), True, 5)
        printed = win.errors()
        kit.open_page(win, "Sessions")
        for where, text in (("standard error", printed), ("Settings", kit.banner(win))):
            missing = [word for word in ("restore_agents", '"off"', '"boltty"', '"typed"') if word not in text]
            if missing:
                wrong.append(f"{where} says {text[-200:]!r}, without {missing}")
    return wrong


def w5():
    wrong = []
    with GATE.window({"agents": AGENTS}) as win:
        before = kit.raw(win)
        kit.open_page(win, "Agents")
        for place, wanted in enumerate(BUTTONS):
            for conversation, label in enumerate(wanted):
                got = fills(win, row(place, bool(conversation)))
                if got != ([label] if label else []):
                    field = "conversation" if conversation else "Resume command"
                    wrong.append(f"{AGENTS[place]['command']}, {field}: buttons {got}, want {label}")
        for place, agent in enumerate(AGENTS):
            has_field = kit.on_page(win, row(place, True), kind="field")
            if has_field == (place in SILENT):
                wrong.append(f"{agent['command']}: conversation field {'shown' if has_field else 'missing'}")
        for place, name in SILENT.items():
            says = kit.row_value(win, f"agents.{place}.resume_conversation_command")
            if says != f"{name} does not tell its conversation yet.":
                wrong.append(f"{name}: the row says {says!r}")
        kit.unchanged(wrong, "opening the page", win, before)
    with GATE.window() as win:
        before = kit.raw(win)
        kit.open_page(win, "Agents")
        time.sleep(1)
        kit.close_settings(win)
        kit.unchanged(wrong, "a new install, the page opened and closed", win, before)
    return wrong


def w6():
    wrong = []
    agents = [AGENTS[0], AGENTS[1]]
    with GATE.window({"agents": agents}, programs=("claude", "codex", "pi")) as win:
        # In the place of the links: programs that note each start.
        for name in ("claude", "codex", "pi"):
            (win.programs / name).unlink()
            (win.programs / name).write_text(RECORDER, encoding="utf-8")
            (win.programs / name).chmod(0o755)
        kit.open_page(win, "Agents")
        rest = lambda: [e for e in kit.ET.fromstring(kit.raw(win)) if e.tag != "agents"]
        others = [kit.ET.tostring(e) for e in rest()]
        first = dict(agents[0])
        for conversation, (key, text) in enumerate(
            (("resume_command", "claude --continue"), ("resume_conversation_command", "claude --resume {conversation}"))
        ):
            group = row(0, bool(conversation))
            kit.click(win, kit.reach(win, group, f"Use {text}"))
            first[key] = text
            kit.expect(wrong, f"{key} after the click", lambda: kit.agents_of(win), [dict(first), agents[1]])
            field = kit.reach(win, group, kind="field")
            if (win.screen("settings") or {}).get("focus") != field["id"]:
                wrong.append(f"{key}: the keyboard is not in the field")
            if fills(win, group):
                wrong.append(f"{key}: the button is still there")
        group = row(0)
        kit.type_into(win, kit.reach(win, group, kind="field"), "")
        del first["resume_command"]
        kit.expect(wrong, "emptied", lambda: kit.agents_of(win), [dict(first), agents[1]])
        if fills(win, group) != ["Use claude --continue"]:
            wrong.append(f"emptied: buttons {fills(win, group)}")
        kit.click(win, kit.reach(win, group, kind="field"))
        win.type("claude --mine")
        time.sleep(0.5)
        if fills(win, group):
            wrong.append("the button is there beside text not yet entered")
        win.key("Return")
        first["resume_command"] = "claude --mine"
        kit.expect(wrong, "typed", lambda: kit.agents_of(win), [dict(first), agents[1]])
        if fills(win, group):
            wrong.append("the button is there beside entered text")
        if [kit.ET.tostring(e) for e in rest()] != others:
            wrong.append("another setting changed")
        time.sleep(2)
        started = win.work / "home/started"
        if started.exists():
            wrong.append(f"started: {json.dumps(started.read_text())}")
    return wrong


if __name__ == "__main__":
    sys.exit(GATE.run({"W2": w2, "W2b": w2b, "W2c": w2c, "W3": w3, "W4": w4, "W5": w5, "W6": w6}))
