#!/usr/bin/env python3
"""Gate for Settings > Agents and the agent tools' ACP commands (Marc, Y46 A): each agent tool has a row that says
whether it starts in Blocks (it has an `acp_command`) or shows its own screen (it has none), with a field to set or
edit the command, and for a tool without one a line saying which adapter to install. The text only names the
adapter: nothing on the page installs anything or runs npx.

Usage: gate_agent_settings.py [--app PATH] [--fault NAME] [--only E1|E2|...] [--keep]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb in the side tabs
harness (scripts/side-tabs/side_window.py), one fresh window per check, with a config.xml the gate writes: post_ai
false and four agent tools, in this order,

  0 "Claude Code"  command `claude`                          no acp_command
  1 "Codex"        command `codex`                           no acp_command
  2 "Fake ACP"     command and acp_command FAKE              (the fake ACP agent on echo-prompt, README.md here)
  3 "Spare agent"  command `/bin/cat`                        no acp_command

where FAKE is `/usr/bin/python3 <repo>/scripts/agent-view/fake_acp_agent.py --scenario echo-prompt --log
<work>/fake.log`. Settings opens with Ctrl+, and its pages are chosen from the section list (group settings-pages),
as in the Settings gates (scripts/settings/).

Record contract (to go into scripts/window-chrome/RECORD.md), on the `settings` screen while the Agents page is open:
  landmark agent-tool-row  one per agent tool, index its place in the config's agents list, box the tool's row, with
                           "agent" (the tool's name, the key agent-pane-info uses; a landmark's own "name" is the
                           landmark's), "mode" ("blocks" when it has an acp_command, else "terminal")
                           and "hint" (the words under the field: "" for a tool in Blocks, else the hint below);
                           absent ([0,0,0,0]) when not shown
  the field                one control per tool, kind "field", group "row:agents.N.acp_command" (N as above), label
                           the tool's name, "field_text" its acp_command as typed ("" for none); Enter commits (a
                           field emptied and committed removes the tool's acp_command), Escape puts the saved text back
  hints, by the program of the tool's `command` (its first word, without folders):
    claude   "Shows its own screen. For Blocks, install the adapter @agentclientprotocol/claude-agent-acp and put its
              command here."
    codex    "Shows its own screen. For Blocks, install the adapter codex-acp and put its command here."
    other    "Shows its own screen. For Blocks, put the command of its ACP adapter here."
  In the file: <acp_command> inside the tool's <agent>, after <command>.

Expected results, fixed before the run (seconds are the longest wait):
  E1 rows         the Agents page within 2 s: agent-tool-row 0 to 3 with names "Claude Code", "Codex", "Fake ACP",
                  "Spare agent", modes terminal, terminal, blocks, terminal, and hints claude's, codex's, "" and the
                  other one; fields row:agents.0 to 3 with field_text "", "", FAKE, "".
  E2 no installer besides its fields (kind field) the tools' cards hold exactly these controls: in each of the four
                  groups row:agents.N.acp_command one "Remove", the cross in the card's head (kind card-button), and,
                  as the buttons that fill in the usual resume command of the tool's own program (kind button-small,
                  Marc, Y340 B), "Use claude --continue" in row:agents.0.resume_command, "Use claude --resume
                  {conversation}" in row:agents.0.resume_conversation_command and "Use codex resume --last" in
                  row:agents.1.resume_command; the fake and `/bin/cat` have no usual command, so no such button. No
                  control of the page has a label holding "Install", "npm" or "npx", and no landmark text or hint
                  holds "npx".
  E3 live apply   FAKE typed into Spare agent's field and Enter: within 2 s the file's fourth <agent> holds
                  <acp_command> FAKE, its row's mode is blocks and its hint "". With Settings closed, Ctrl+Shift+G,
                  `Spare` typed and Enter start Spare agent in a new pane in Blocks: within 5 s two panes, an
                  agent-strip with "text" "Spare agent", and session/new in the fake's log (its first).
  E4 round trip   `abc` typed into Claude Code's field and Escape: its field_text is "" again and the file is unchanged.
                  Fake ACP's field emptied (Ctrl+A, BackSpace) and Enter: within 2 s the file's third <agent> has no
                  <acp_command> element at all, its row's mode is terminal and its hint the other one; the file's
                  four agents keep their names and commands, in order, and post_ai is still false.
  E5 controls     the controls gate (scripts/window-chrome/gate-controls.py, imported with --settings, its checks
                  unchanged) on its screen settings-agents at scale 1 and 1.5, with the controls gate's own config
                  (three tools, none in Blocks): first the page must list a field in row:agents.0, .1 and .2, then
                  every check passes (record, whole pixels, heights, focus ring, colours, hit boxes, release, tab
                  order, Enter).
  E6 post-ai      with the Agents page's tool rows shown, Post-AI mode switched on (General page, a click on the
                  switch "AI features", on by default, so the click turns AI off; Marc renamed the switch on
                  2026-11-29) and the Agents page opened again: within 2 s no agent-tool-row shows and no
                  control's group starts "row:agents.", as the Keys page drops the agent shortcuts today.

Prints one "PASS En name" or "FAIL En name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go in BOLTTY_CONTROL_FAULT (a boltty built with the control-faults feature), one per check:
  agent-row-mode-swapped E1, adapter-install-button E2, acp-command-not-applied E3 (written to the file, not to the
  open window), acp-command-empty-kept E4 (an emptied field writes an empty <acp_command>), agent-field-out-of-tab-order
  E5, postai-agent-tool-rows E6.
"""

import importlib.util
import os
import shutil
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
CHROME = HERE.parent / "window-chrome"
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(CHROME))
sys.path.insert(0, str(HERE))
from agent_kit import FakeLog
from chrome_harness import Fail, RealWindow, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
FAKE = HERE / "fake_acp_agent.py"
LIVE_SECONDS = 2.0

CLAUDE_HINT = (
    "Shows its own screen. For Blocks, install the adapter @agentclientprotocol/claude-agent-acp and put its "
    "command here."
)
CODEX_HINT = "Shows its own screen. For Blocks, install the adapter codex-acp and put its command here."
OTHER_HINT = "Shows its own screen. For Blocks, put the command of its ACP adapter here."
NAMES = {"E1": "rows", "E2": "no-installer", "E3": "live-apply", "E4": "round-trip", "E5": "controls", "E6": "post-ai"}
FAULTS = {
    "agent-row-mode-swapped": "E1",
    "adapter-install-button": "E2",
    "acp-command-not-applied": "E3",
    "acp-command-empty-kept": "E4",
    "agent-field-out-of-tab-order": "E5",
    "postai-agent-tool-rows": "E6",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def wait_for(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def fake_command(folder):
    return f"/usr/bin/python3 {FAKE} --scenario echo-prompt --log {folder / 'fake.log'}"


def tools(folder):
    """(name, command, acp_command or None) of the four tools, in config order."""
    fake = fake_command(folder)
    return [
        ("Claude Code", "claude", None),
        ("Codex", "codex", None),
        ("Fake ACP", fake, fake),
        ("Spare agent", "/bin/cat", None),
    ]


def config_writer(folder):
    folder.mkdir(parents=True, exist_ok=True)
    rows = "".join(
        f"    <agent><name>{escape(name)}</name><command>{escape(command)}</command>"
        + (f"<acp_command>{escape(acp)}</acp_command>" if acp else "")
        + "</agent>\n"
        for name, command, acp in tools(folder)
    )
    path = folder / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n"
        "  <restore_layout>false</restore_layout>\n"
        "  <post_ai>false</post_ai>\n"
        f"  <agents>\n{rows}  </agents>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


# ---------------------------------------------------------------- the window


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def landmark_lines(win, name):
    """{index: line}: the last landmark line written for each index of `name` (any harness window)."""
    latest = {}
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == name:
            latest[line.get("index", 0)] = line
    return latest


def click_box(win, box):
    """A click at the box's centre (any harness window)."""
    x, y, w, h = box
    win.move(x + w / 2, y + h / 2)
    time.sleep(0.15)
    win.x("click", "1")
    time.sleep(0.3)


def settings_line(win):
    return win.screen("settings") or {}


def settings_controls(win):
    return settings_line(win).get("controls", [])


def settings_open(win):
    box = (landmark_lines(win, "settings-panel").get(0) or {}).get("box")
    return shown(box) and bool(settings_controls(win))


def open_page(win, page):
    if not settings_open(win):
        win.x("windowfocus", "--sync", win.wid)
        win.key("ctrl+comma")
        if not wait_for(lambda: settings_open(win), LIVE_SECONDS):
            raise Fail(f"Ctrl+, did not open Settings within {LIVE_SECONDS:g} s")
    if settings_line(win).get("page") != page:
        tab = next(
            (c for c in settings_controls(win) if c.get("group") == "settings-pages" and c.get("label") == page), None
        )
        if tab is None:
            raise Fail(f"no section {page!r} in the Settings list")
        click_box(win, tab["box"])
        if not wait_for(lambda: settings_line(win).get("page") == page, LIVE_SECONDS):
            raise Fail(f"the {page} page did not open")


def close_settings(win):
    if settings_open(win):
        win.key("Escape")
        if not wait_for(lambda: not settings_open(win), LIVE_SECONDS):
            raise Fail("Escape did not close Settings")
    win.away()


def tool_rows(win):
    """{index: line} of the agent-tool-row landmarks shown now."""
    return {i: line for i, line in landmark_lines(win, "agent-tool-row").items() if shown(line.get("box"))}


def tool_fields(win):
    """{index: control} of the tools' fields on the page."""
    out = {}
    for control in settings_controls(win):
        group = control.get("group") or ""
        if group.startswith("row:agents.") and group.endswith(".acp_command") and control.get("kind") == "field":
            out[int(group.split(".")[1])] = control
    return out


def agent_controls(win):
    return [c for c in settings_controls(win) if (c.get("group") or "").startswith("row:agents.")]


def scroll_towards(win, control):
    """Turns the wheel over the Settings body towards `control`, as a user brings a row into view, and waits for the
    record to say the body moved. False when it did not move (the end of the page)."""
    px, py, pw, ph = (landmark_lines(win, "settings-panel").get(0) or {}).get("box")
    _, y, _, h = control["box"]
    before = settings_line(win).get("scroll", {}).get("top")
    # Over the page column, clear of the section list, so the wheel scrolls the body.
    win.wheel(px + pw * 3 // 4, py + ph // 2, 2, down=y + h / 2 > py + ph / 2)
    return bool(wait_for(lambda: settings_line(win).get("scroll", {}).get("top") != before, 1.0))


def field_of(win, index):
    """The tool's field, scrolled into view: the tool rows come after the page's other groups, so they can start
    below the fold."""
    for _ in range(40):
        control = tool_fields(win).get(index)
        if control is None:
            raise Fail(f"no field row:agents.{index}.acp_command on the Agents page")
        if control.get("visible") is not False:
            return control
        if not scroll_towards(win, control):
            break
    raise Fail(f"the field row:agents.{index}.acp_command is out of view and the page does not scroll to it")


def file_agents(path):
    """[(name, command, acp_command element text or None, whether an acp_command element exists)] from the file."""
    try:
        root = ET.parse(path).getroot()
    except (ET.ParseError, OSError) as error:
        raise Fail(f"config.xml does not parse: {error}") from error
    out = []
    for agent in root.findall("agents/agent"):
        acp = agent.find("acp_command")
        out.append(
            (
                (agent.findtext("name") or "").strip(),
                (agent.findtext("command") or "").strip(),
                (acp.text or "").strip() if acp is not None else None,
                acp is not None,
            )
        )
    return out


def file_value(path, key):
    try:
        found = ET.parse(path).getroot().find(key)
    except (ET.ParseError, OSError):
        return None
    return (found.text or "").strip() if found is not None else None


class Window:
    """One window with the gate's config, closed and removed on exit."""

    def __enter__(self):
        self.root = Path(tempfile.mkdtemp(prefix="boltty-agent-settings-"))
        self.win = SideWindow(self.root, APP, {}, fault=FAULT, keep=KEEP, config_file=config_writer)
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        time.sleep(1)
        self.folder = self.win.work
        return self.win

    def __exit__(self, *exc):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.root, ignore_errors=True)
        return False


def type_into(win, index, text, key="Return", clear=True):
    control = field_of(win, index)
    click_box(win, control["box"])
    if clear:
        win.key("ctrl+a")
        if not text:
            win.key("BackSpace")
    if text:
        win.type(text)
    time.sleep(0.2)
    win.key(key)


# ---------------------------------------------------------------- the checks


def e1(win):
    open_page(win, "Agents")
    want = [
        ("Claude Code", "terminal", CLAUDE_HINT),
        ("Codex", "terminal", CODEX_HINT),
        ("Fake ACP", "blocks", ""),
        ("Spare agent", "terminal", OTHER_HINT),
    ]
    wait_for(lambda: len(tool_rows(win)) == 4, LIVE_SECONDS)
    rows = tool_rows(win)
    got = [(rows.get(i, {}).get("agent"), rows.get(i, {}).get("mode"), rows.get(i, {}).get("hint")) for i in range(4)]
    wrong = [f"row {i}: {g}, want {w}" for i, (g, w) in enumerate(zip(got, want)) if g != w]
    if len(rows) != 4:
        wrong.append(f"{len(rows)} agent-tool-row landmarks show, want 4")
    fields = tool_fields(win)
    texts = [(fields.get(i) or {}).get("field_text") for i in range(4)]
    want_texts = ["", "", fake_command(win.work), ""]
    if texts != want_texts:
        wrong.append(f"field texts {texts}, want {want_texts}")
    labels = [(fields.get(i) or {}).get("label") for i in range(4)]
    if labels != [w[0] for w in want]:
        wrong.append(f"field labels {labels}")
    check("E1", not wrong, "; ".join(wrong[:4]))


# The controls of the tools' cards that are no field: (group, kind, label).
CARD_BUTTONS = [
    *((f"row:agents.{index}.acp_command", "card-button", "Remove") for index in range(4)),
    ("row:agents.0.resume_command", "button-small", "Use claude --continue"),
    ("row:agents.0.resume_conversation_command", "button-small", "Use claude --resume {conversation}"),
    ("row:agents.1.resume_command", "button-small", "Use codex resume --last"),
]


def e2(win):
    open_page(win, "Agents")
    if not wait_for(lambda: len(tool_fields(win)) == 4, LIVE_SECONDS):
        check("E2", False, f"the page lists {len(tool_fields(win))} tool fields, want 4")
        return
    wrong = []
    got = sorted((c.get("group"), c.get("kind"), c.get("label")) for c in agent_controls(win) if c.get("kind") != "field")
    want = sorted(CARD_BUTTONS)
    if got != want:
        extra, missing = [c for c in got if c not in want], [c for c in want if c not in got]
        wrong.append(f"besides their fields the tools' cards hold {extra or got}, missing {missing}")
    for control in settings_controls(win):
        label = control.get("label") or ""
        if any(word in label for word in ("Install", "npm", "npx")):
            wrong.append(f"a control is labelled {label!r}")
    for line in win.records():
        if line.get("record") == "landmark" and "npx" in f"{line.get('text', '')} {line.get('hint', '')}":
            wrong.append(f"landmark {line.get('name')} says npx")
            break
    check("E2", not wrong, "; ".join(wrong[:4]))


def e3(win):
    path = win.config_path
    fake = fake_command(win.work)
    open_page(win, "Agents")
    type_into(win, 3, fake)
    wrong = []
    applied = wait_for(
        lambda: (
            len(file_agents(path)) == 4
            and file_agents(path)[3][2] == fake
            and (tool_rows(win).get(3) or {}).get("mode") == "blocks"
            and (tool_rows(win).get(3) or {}).get("hint") == ""
        ),
        LIVE_SECONDS,
    )
    if not applied:
        row = tool_rows(win).get(3) or {}
        wrong.append(
            f"2 s after Enter the file's fourth agent is {file_agents(path)[3:4]}, its row mode {row.get('mode')!r} "
            f"hint {row.get('hint')!r}"
        )
        check("E3", False, "; ".join(wrong))
        return
    close_settings(win)
    before = len(win.panes())
    win.key("ctrl+shift+g")
    if not wait_for(lambda: (win.screen("agent-picker") or {}).get("controls"), LIVE_SECONDS):
        check("E3", False, "Ctrl+Shift+G opened no picker")
        return
    win.type("Spare")
    time.sleep(0.3)
    win.key("Return")
    log = FakeLog(win.work / "fake.log")
    if not wait_for(lambda: len(win.panes()) == before + 1, 5):
        wrong.append(f"the picker left {len(win.panes())} panes, want {before + 1}")
    strips = wait_for(
        lambda: [
            line
            for line in landmark_lines(win, "agent-strip").values()
            if shown(line.get("box")) and line.get("text") == "Spare agent"
        ],
        5,
    )
    if not strips:
        wrong.append("no agent-strip 'Spare agent' within 5 s: it did not start in Blocks")
    if not wait_for(lambda: log.received("session/new"), 5):
        wrong.append("the fake's log holds no session/new")
    check("E3", not wrong, "; ".join(wrong))


def e4(win):
    path = win.config_path
    open_page(win, "Agents")
    before = file_agents(path)
    type_into(win, 0, "abc", key="Escape", clear=False)
    time.sleep(1)
    wrong = []
    if (tool_fields(win).get(0) or {}).get("field_text") != "":
        wrong.append(f"after Escape Claude Code's field holds {(tool_fields(win).get(0) or {}).get('field_text')!r}")
    if file_agents(path) != before:
        wrong.append(f"Escape changed the file: {file_agents(path)}")
    open_page(win, "Agents")
    type_into(win, 2, "")
    cleared = wait_for(
        lambda: (
            len(file_agents(path)) == 4
            and file_agents(path)[2][3] is False
            and (tool_rows(win).get(2) or {}).get("mode") == "terminal"
            and (tool_rows(win).get(2) or {}).get("hint") == OTHER_HINT
        ),
        LIVE_SECONDS,
    )
    if not cleared:
        row = tool_rows(win).get(2) or {}
        wrong.append(
            f"2 s after emptying Fake ACP's field the file has {file_agents(path)[2:3]} (want no acp_command element), "
            f"its row mode {row.get('mode')!r} hint {row.get('hint')!r}"
        )
    names = [(a[0], a[1]) for a in file_agents(path)]
    want = [(name, command) for name, command, _ in tools(win.work)]
    if names != want:
        wrong.append(f"the file's agents are {names}, want {want}")
    if file_value(path, "post_ai") != "false":
        wrong.append(f"post_ai is {file_value(path, 'post_ai')!r} in the file")
    check("E4", not wrong, "; ".join(wrong))


def controls_gate():
    saved = sys.argv
    sys.argv = [str(CHROME / "gate-controls.py"), "--settings", "--scales", "1,1.5", *(["--keep"] if KEEP else [])]
    try:
        spec = importlib.util.spec_from_file_location("gate_controls", CHROME / "gate-controls.py")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    finally:
        sys.argv = saved
    return module


def e5():
    gc = controls_gate()
    spec = gc.SETTINGS_SCREENS.get("settings-agents")
    if spec is None:
        check("E5", False, "the controls gate has no screen settings-agents")
        return
    failed_before = len(gc.FAILED)
    wrong = []
    for scale in (1, 1.5):
        gc.use_expected(scale, gc.THEME)
        root = Path(tempfile.mkdtemp(prefix="boltty-agent-settings-controls-"))
        win = RealWindow(scale, root, APP, gc.CONFIG, FAULT, KEEP)
        try:
            until(lambda w=win: w.screen("main-window"), "the window draws", 20)
            time.sleep(1)
            try:
                open_page(win, "Agents")
            except Fail as error:
                wrong.append(f"@{scale:g} {error}")
                continue
            wait_for(lambda w=win: len(tool_fields(w)) >= 3, LIVE_SECONDS)
            fields = sorted(tool_fields(win))
            if fields[:3] != [0, 1, 2]:
                wrong.append(f"@{scale:g} the page lists tool fields {fields}, want row:agents.0, .1 and .2")
                continue
            close_settings(win)
            gc.Screen(win, "settings-agents", spec).run()
        finally:
            win.close()
            if not KEEP:
                shutil.rmtree(root, ignore_errors=True)
    wrong += [str(line) for line in gc.FAILED[failed_before:]]
    check("E5", not wrong, "; ".join(wrong[:4]))


def e6(win):
    open_page(win, "Agents")
    if not wait_for(lambda: len(tool_rows(win)) == 4, LIVE_SECONDS):
        check("E6", False, f"before Post-AI the page shows {len(tool_rows(win))} tool rows, want 4")
        return
    open_page(win, "General")
    switch = next(
        (c for c in settings_controls(win) if c.get("kind") == "switch" and c.get("label") == "AI features"), None
    )
    if switch is None:
        check("E6", False, "no switch 'AI features' on the General page")
        return
    click_box(win, switch["box"])
    win.away()
    if not wait_for(lambda: file_value(win.config_path, "post_ai") == "true", LIVE_SECONDS):
        check("E6", False, "the Post-AI switch did not write post_ai true")
        return
    open_page(win, "Agents")
    gone = wait_for(lambda: not tool_rows(win) and not agent_controls(win), LIVE_SECONDS)
    check(
        "E6",
        bool(gone),
        f"in Post-AI mode the Agents page still shows rows {sorted(tool_rows(win))} and controls "
        f"{[c.get('group') for c in agent_controls(win)]}",
    )


CHECKS = {"E1": e1, "E2": e2, "E3": e3, "E4": e4, "E5": None, "E6": e6}


def main():
    if unknown := [ONLY] if ONLY and ONLY not in CHECKS else []:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(CHECKS)}", file=sys.stderr)
        return 2
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            if number == "E5":
                e5()
            else:
                with Window() as win:
                    CHECKS[number](win)
        except (Fail, OSError, ValueError, KeyError, TypeError, IndexError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
