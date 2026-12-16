#!/usr/bin/python3
"""Gate for the finish of the status line, the theme cards and the Accounts & models page: findings 1, 8, 9, 10 and
11 of the 2.3.0 review shots.

Real windows at scale 1 (the AI help kit's AiWindow, 1200 x 800 logical, Graphite dark), each with a private D-Bus
and keyring where the page needs one. The agents are the agent view's fake ACP agent (started in a pane through the
owner API) and a plain connection to the window's socket that says hello, which is how an agent program connects.

Usage: gate_finish_status_settings.py --app PATH [--fault NAME] [--only CHECK] [--keep]

The record contract is scripts/finish-status-settings/CONTRACT.md. Expected results, fixed before the run. An
"agent item" is an entry of the status-line landmark's `items` holding "agent" in any case.

  FB1 one agent item    With no agent: exactly one agent item, "Agents: 0 with access". With the fake agent working
                        in a pane and no socket agent: exactly one, "Agents: 1 working · 0 with access" (the dot is
                        U+00B7 with a space each side). Fault status-agents-two-items.
  FB2 access count      One socket agent connected (the server's look_state lists it): "Agents: 1 with access"
                        within 3 s. Then the fake agent working in the first tab: "Agents: 1 working · 1 with
                        access". The socket agent gone: "Agents: 1 working · 0 with access". A second fake agent in a
                        second tab, waiting on a permission: "Agents: 1 needs you · 1 working · 0 with access".
                        Fault status-access-miscounted.
  FB3 AI features off   post_ai true: the status-line items hold no agent item. Fault status-agents-in-post-ai.
  FB4 theme names       Settings > Appearance: every theme-card control has name_lines 1, and name_shown is its label
                        or a prefix of it followed by "…" (U+2026); within each of the groups theme-dark and
                        theme-light every card's box has the same height. Fault theme-name-wraps.
  FB5 long theme name   The user's theme "Gate Theme With An Uncommonly Long Name" (themes/gate-long-name.json, dark,
                        Graphite's colours): its card's name_shown ends with "…", its tooltip field is the whole name,
                        and with the pointer on the card the tooltip landmark (index 0) has that text within 3 s.
                        Fault theme-name-no-ellipsis.
  FB6 key field         Accounts & models, Anthropic's Set up: the provider-key-row landmark's text_box (the row's
                        title and description) ends at or above the top of the field "Anthropic API key"; the field's
                        left is within 1 px of text_box's left; "Show" and "Save key" (group provider:anthropic) sit
                        right of the field in that order, their vertical centres within 2 px of the field's; "Save
                        key" ends within 2 px of text_box's right; the field is at least 280 px wide; the description
                        takes at most 2 lines (description_lines); no landmark or control shows the words "Store the
                        key". Fault key-field-beside-text.
  FB7 prompt placeholder The text-area "System prompt for Anthropic", empty: its placeholder field is not empty, its box
                        is 88 px high (4 lines of 18 and 8 px above and below), and in its upper left quarter at least
                        15 pixels are 40 or more brighter than its fill (the placeholder drawn). Fault
                        prompt-no-placeholder.
  FB8 prompt grows      Six lines typed into it (field_text holds 6 lines): the box is 124 px high. Emptied again:
                        88 px. Fault prompt-box-fixed.
  FB9 fold chevron      With Anthropic's card open, its header (provider-card field header) holds the icon-button
                        "Fold Anthropic" and no control labelled "Hide" whose middle lies in the header. Pressing it:
                        the card's open is false and the header holds "Unfold Anthropic" and "Set up". Pressing
                        "Unfold Anthropic": open is true again. Fault card-hide-button.

Prints one "PASS FBn name" or "FAIL FBn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). With --fault,
the check the fault is planted for must fail; the gate says so and exits 1 either way.
"""

import json
import os
import socket
import sys
import time
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
for part in ("window-chrome", "side-tabs", "agent-view", "ai-help", "accounts"):
    sys.path.insert(0, str(SCRIPTS / part))

import accounts_kit as ak
import boltty_gate_app
import gate_ai_help as kit
import gate_ai_settings as aset
from agent_kit import ACP_TOOL, FAKE, PYTHON
from chrome_harness import Fail, until

# Private displays from :300 up, away from every desktop display.
boltty_gate_app.DISPLAY_FIRST, boltty_gate_app.DISPLAY_LAST = 300, 399

SCREEN = "main-window"
DOT = " · "
LONG_NAME = "Gate Theme With An Uncommonly Long Name"
KEY_FIELD = "Anthropic API key"
PROMPT = "System prompt for Anthropic"
PROMPT_EMPTY, PROMPT_SIX = 4 * 18 + 16, 6 * 18 + 16
KEY_FIELD_MIN = 280
WORKING = [{"say": "Working."}, {"tool": {"id": "w1", "kind": "execute", "title": "npm run test",
                                          "status": "in_progress"}}, {"sleep_ms": 600000}]

NAMES = {
    "FB1": "one agent item",
    "FB2": "access count",
    "FB3": "AI features off",
    "FB4": "theme names",
    "FB5": "long theme name",
    "FB6": "key field",
    "FB7": "prompt placeholder",
    "FB8": "prompt grows",
    "FB9": "fold chevron",
}
FAULTS = {
    "status-agents-two-items": "FB1",
    "status-access-miscounted": "FB2",
    "status-agents-in-post-ai": "FB3",
    "theme-name-wraps": "FB4",
    "theme-name-no-ellipsis": "FB5",
    "key-field-beside-text": "FB6",
    "prompt-no-placeholder": "FB7",
    "prompt-box-fixed": "FB8",
    "card-hide-button": "FB9",
}


# ---------------------------------------------------------------- the status line


def items(win):
    line = win.landmark_lines("status-line").get(0) or {}
    return line.get("items")


def agent_items(win):
    found = items(win)
    return None if found is None else [item for item in found if "agent" in item.lower()]


def wait_items(win, expected, seconds=4.0):
    """The agent items once they are `expected`, or what they were when the time ran out."""
    kit.wait_for(lambda: agent_items(win) == expected, seconds)
    return agent_items(win)


def socket_agents(win):
    return len(win.owner.call(3, "look_state").get("agents", []))


class SocketAgent:
    """A program connected to the window's socket as an agent: it said hello and keeps the connection open."""

    def __init__(self, win):
        self.stream = socket.socket(socket.AF_UNIX)
        self.stream.settimeout(10)
        self.stream.connect(str(win.work / "window.sock"))
        self.stream.sendall(b'{"v":4,"id":"1","op":"hello","client_name":"gate-agent"}\n')
        reply = self.stream.makefile("rb").readline(1 << 20)
        if b'"ok":true' not in reply.replace(b" ", b""):
            raise Fail(f"the socket agent's hello was refused: {reply[:200]!r}")

    def close(self):
        self.stream.close()


def start_fake(win, tab, scenario):
    """Starts the fake ACP agent in tab `tab`'s pane on `scenario` (a name under agent-view/scenarios or a path)."""
    pane = win.pane_of(tab)
    win.owner.call(3, "agent_tool_set", tab_id=pane, name=ACP_TOOL)
    argv = [PYTHON, str(FAKE), "--scenario", str(scenario)]
    win.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=win.cwd(pane) or str(win.work / "home"))
    time.sleep(1.0)
    win.owner.call(4, "agent_prompt", tab_id=pane, text="Go on")


def status_checks(app, fault, keep, only, say):
    # No models means no model choice either: an ai_default naming a model that is not listed fails the config's
    # check, and the window would run on the built-in defaults instead of this config.
    with kit.AiWindow(app, fault=fault, keep=keep, models=[], default=None) as win:
        until(lambda: items(win) is not None, "the status-line landmark's items", 10)
        first = wait_items(win, ["Agents: 0 with access"])
        wrong1 = [] if first == ["Agents: 0 with access"] else [f"with no agent: {first}"]
        wrong2 = []
        agent = SocketAgent(win)
        if not kit.wait_for(lambda: socket_agents(win) == 1, 3):
            raise Fail("the server does not list the socket agent")
        got = wait_items(win, ["Agents: 1 with access"])
        if got != ["Agents: 1 with access"]:
            wrong2.append(f"one socket agent: {got}")
        scenario = win.work / "working.json"
        scenario.write_text(json.dumps({"about": "working", "turns": [WORKING], "stop_reason": "end_turn"}), "utf-8")
        start_fake(win, 0, scenario)
        expected = "Agents: 1 working" + DOT + "1 with access"
        got = wait_items(win, [expected], 8)
        if got != [expected]:
            wrong2.append(f"working and one socket agent: {got}")
        agent.close()
        expected = "Agents: 1 working" + DOT + "0 with access"
        got = wait_items(win, [expected], 5)
        if got != [expected]:
            wrong1.append(f"working, no socket agent: {got}")
        tab = win.new_tab()
        start_fake(win, tab, "ask-run")
        expected = "Agents: 1 needs you" + DOT + "1 working" + DOT + "0 with access"
        got = wait_items(win, [expected], 8)
        if got != [expected]:
            wrong2.append(f"one waiting, one working: {got}")
        if not only or only == "FB1":
            say("FB1", wrong1)
        if not only or only == "FB2":
            say("FB2", wrong2)


def post_ai_check(app, fault, keep):
    with kit.AiWindow(app, fault=fault, keep=keep, models=[], default=None, post_ai=True) as win:
        until(lambda: items(win) is not None, "the status-line landmark's items", 10)
        time.sleep(2.0)
        found = agent_items(win)
        return [f"agent items {found} with AI features off"] if found else []


# ---------------------------------------------------------------- Settings


class ThemeWindow(kit.AiWindow):
    """An AiWindow whose config folder holds the user's theme with a long name."""

    def config_file(self, xml):
        write = super().config_file(xml)

        def with_theme(work):
            themes = work / "config" / "boltty" / "themes"
            themes.mkdir(parents=True, exist_ok=True)
            theme = json.loads((REPO / "assets/themes/graphite-dark.json").read_text(encoding="utf-8"))
            theme["name"] = LONG_NAME
            (themes / "gate-long-name.json").write_text(json.dumps(theme, indent=2), encoding="utf-8")
            return write(work)

        return with_theme


def cards(win):
    return [c for c in aset.controls(win) if c.get("kind") == "theme-card"]


def fb4(win):
    found = cards(win)
    if not found:
        return ["no theme-card controls"]
    wrong = []
    for card in found:
        label, shown = card.get("label", ""), card.get("name_shown")
        if card.get("name_lines") != 1:
            wrong.append(f"{label!r}: name_lines {card.get('name_lines')}")
        if not isinstance(shown, str) or not (shown == label or (shown.endswith("…") and len(shown) > 1
                                                                  and label.startswith(shown[:-1]))):
            wrong.append(f"{label!r}: name_shown {shown!r}")
    for group in ("theme-dark", "theme-light"):
        heights = {c["box"][3] for c in found if c.get("group") == group}
        if len(heights) != 1:
            wrong.append(f"{group}: card heights {sorted(heights)}")
    return wrong


def fb5(win):
    card = next((c for c in cards(win) if c.get("label") == LONG_NAME), None)
    if card is None:
        return [f"no card {LONG_NAME!r}"]
    wrong = []
    if not str(card.get("name_shown", "")).endswith("…"):
        wrong.append(f"name_shown {card.get('name_shown')!r}")
    if card.get("tooltip") != LONG_NAME:
        wrong.append(f"tooltip {card.get('tooltip')!r}")
    card = aset.scroll_to(win, lambda: next((c for c in cards(win) if c.get("label") == LONG_NAME
                                             and c.get("visible", True)), None))
    x, y, w, h = card["box"]
    win.move(x + w // 2, y + h // 2)
    shown = kit.wait_for(lambda: (win.landmark_lines("tooltip").get(0) or {}).get("text") == LONG_NAME, 3)
    if not shown:
        wrong.append(f"the tooltip shows {(win.landmark_lines('tooltip').get(0) or {}).get('text')!r}")
    win.away()
    return wrong


def below(box):
    return box[1] + box[3]


def centre(box):
    return box[1] + box[3] / 2


def fb6(win):
    field = ak.reveal(win, "anthropic", KEY_FIELD, "field")
    show, save = ak.locate(win, "anthropic", "Show"), ak.locate(win, "anthropic", "Save key")
    row = (ak.lines(win, "provider-key-row") or [{}])[0]
    text_box = row.get("text_box")
    if not field or not show or not save:
        return [f"field {bool(field)}, Show {bool(show)}, Save key {bool(save)}"]
    wrong = []
    f, s, k = field["box"], show["box"], save["box"]
    if not (s[0] >= f[0] + f[2] and k[0] >= s[0] + s[2]):
        wrong.append(f"field {f}, Show {s}, Save key {k} are not in that order")
    if abs(centre(s) - centre(f)) > 2 or abs(centre(k) - centre(f)) > 2:
        wrong.append(f"Show {s} and Save key {k} are not on the field's line {f}")
    if not text_box:
        wrong.append("provider-key-row has no text_box")
    else:
        if below(text_box) > f[1]:
            wrong.append(f"the field {f} is not under its text {text_box}")
        if abs(f[0] - text_box[0]) > 1:
            wrong.append(f"the field starts at {f[0]}, its text at {text_box[0]}")
        if abs(k[0] + k[2] - (text_box[0] + text_box[2])) > 2:
            wrong.append(f"Save key ends at {k[0] + k[2]}, the text at {text_box[0] + text_box[2]}")
    if f[2] < KEY_FIELD_MIN:
        wrong.append(f"the field is {f[2]} px wide")
    if not isinstance(row.get("description_lines"), int) or row["description_lines"] > 2:
        wrong.append(f"description_lines {row.get('description_lines')!r}")
    shown = json.dumps(ak.lines(win, "settings-row-title") +
                       ak.lines(win, "settings-row-description") + aset.controls(win))
    if "Store the key" in shown:
        wrong.append("the words 'Store the key' are still drawn")
    return wrong


def prompt_box(win):
    return ak.reveal(win, "anthropic", PROMPT, "text-area") or next(
        (c for c in aset.controls(win) if c.get("kind") == "text-area" and c.get("label") == PROMPT), None)


def fb7(win):
    box = prompt_box(win)
    if box is None:
        return [f"no text-area {PROMPT!r}"]
    wrong = []
    if not box.get("placeholder"):
        wrong.append(f"placeholder {box.get('placeholder')!r}")
    x, y, w, h = box["box"]
    if abs(h - PROMPT_EMPTY) > 1:
        wrong.append(f"the empty box is {h} px high, {PROMPT_EMPTY} expected")
    win.away()
    time.sleep(0.5)
    image = win.shot("prompt")
    fill = image[y + h - 6, x + w - 10]
    area = image[y + 2:y + h // 2, x + 2:x + w // 2]
    drawn = int(((area.max(axis=2) - int(fill.max())) >= 40).sum())
    if drawn < 15:
        wrong.append(f"{drawn} placeholder pixels drawn in the empty box")
    return wrong


def fb8(win):
    box = prompt_box(win)
    if box is None:
        return [f"no text-area {PROMPT!r}"]
    win.click_box(box["box"])
    for number in range(1, 7):
        if number > 1:
            win.key("Return")
        win.type(f"prompt line {number}")
    time.sleep(0.6)
    box = prompt_box(win)
    text = box.get("field_text")
    if not isinstance(text, str) or len(text.split("\n")) != 6:
        return [f"field_text {text!r}: six lines were typed"]
    wrong = []
    if abs(box["box"][3] - PROMPT_SIX) > 1:
        wrong.append(f"with six lines the box is {box['box'][3]} px high, {PROMPT_SIX} expected")
    win.key("ctrl+a")
    win.key("BackSpace")
    time.sleep(0.6)
    box = prompt_box(win)
    if abs(box["box"][3] - PROMPT_EMPTY) > 1:
        wrong.append(f"emptied again the box is {box['box'][3]} px high, {PROMPT_EMPTY} expected")
    win.key("Escape")
    return wrong


def header_of(win):
    card = ak.cards(win).get("anthropic") or {}
    return card, card.get("header")


def in_header(control, header):
    x, y, w, h = control["box"]
    return header[0] <= x + w / 2 <= header[0] + header[2] and header[1] <= y + h / 2 <= header[1] + header[3]


def fb9(win):
    card, header = header_of(win)
    group = [c for c in aset.controls(win) if c.get("group") == "provider:anthropic"]
    if not card.get("open") or not header:
        hides = [c["kind"] for c in group if c.get("label") == "Hide"]
        folds = [c["kind"] for c in group if c.get("label") == "Fold Anthropic"]
        found = f"the card holds Hide as {hides} and Fold Anthropic as {folds}"
        return [f"the open card has open {card.get('open')!r} and header {header}; {found}"]
    wrong = []
    if not any(c.get("kind") == "icon-button" and c.get("label") == "Fold Anthropic" and in_header(c, header)
               for c in group):
        wrong.append("no icon-button 'Fold Anthropic' in the header")
    hides = [c["box"] for c in group if c.get("label") == "Hide" and in_header(c, header)]
    if hides:
        wrong.append(f"the header still holds Hide at {hides}")
    if wrong:
        return wrong
    ak.press(win, "anthropic", "Fold Anthropic", 0.6)
    card, header = header_of(win)
    labels = [c.get("label") for c in aset.controls(win) if c.get("group") == "provider:anthropic"
              and header and in_header(c, header)]
    if card.get("open") is not False or "Unfold Anthropic" not in labels or "Set up" not in labels:
        return [f"folded: open {card.get('open')!r}, header {labels}"]
    ak.press(win, "anthropic", "Unfold Anthropic", 0.6)
    if (ak.cards(win).get("anthropic") or {}).get("open") is not True:
        wrong.append("Unfold Anthropic did not open the card")
    return wrong


def settings_checks(app, fault, keep, only, say, attempt):
    with kit.PrivateKeyring() as keyring, ThemeWindow(app, fault=fault, keep=keep, models=[], default=None,
                                                          keyring=keyring) as win:
        if not only or only in ("FB4", "FB5"):
            aset.open_ai_page(win, "Appearance")
            aset.scroll_to(win, lambda: [c for c in cards(win) if c.get("visible", True)])
            time.sleep(0.5)
            attempt("FB4", fb4, win)
            attempt("FB5", fb5, win)
        if not only or only in ("FB6", "FB7", "FB8", "FB9"):
            ak.open_accounts(win)
            ak.press(win, "anthropic", "Set up", 0.8)
            attempt("FB6", fb6, win)
            attempt("FB7", fb7, win)
            attempt("FB8", fb8, win)
            attempt("FB9", fb9, win)


# ---------------------------------------------------------------- the run


def run(app, fault, keep, only):
    results = {}

    def say(number, wrong):
        results[number] = not wrong
        print(f"PASS {number} {NAMES[number]}" if not wrong else f"FAIL {number} {NAMES[number]}: {'; '.join(wrong)}",
              flush=True)

    def attempt(number, function, *args):
        if only and number != only:
            return
        try:
            say(number, function(*args))
        except Exception as error:  # noqa: BLE001
            say(number, [f"{type(error).__name__}: {error}"])
            if os.environ.get("BOLTTY_GATE_TRACE"):
                traceback.print_exc()

    def group(numbers, function, *args):
        if only and only not in numbers:
            return
        try:
            function(*args)
        except Exception as error:  # noqa: BLE001
            for number in numbers:
                if number not in results and (not only or number == only):
                    say(number, [f"{type(error).__name__}: {error}"])
            if os.environ.get("BOLTTY_GATE_TRACE"):
                traceback.print_exc()

    group(("FB1", "FB2"), status_checks, app, fault, keep, only, say)
    attempt("FB3", post_ai_check, app, fault, keep)
    group(("FB4", "FB5", "FB6", "FB7", "FB8", "FB9"), settings_checks, app, fault, keep, only, say, attempt)
    return results


def main(argv):
    def arg(name, default=None):
        return argv[argv.index(name) + 1] if name in argv else default

    app = arg("--app")
    if not app:
        print("FAIL: --app PATH is required")
        return 1
    fault, only, keep = arg("--fault"), arg("--only"), "--keep" in argv
    if fault is not None and fault not in FAULTS:
        print(f"FAIL: unknown fault {fault!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if only is not None and only not in NAMES:
        print(f"FAIL: unknown check {only!r}")
        return 1
    if fault and not only:
        only = FAULTS[fault]
    results = run(Path(app).resolve(), fault, keep, only)
    passed = bool(results) and all(results.values())
    if fault:
        caught = results.get(FAULTS[fault]) is False
        print(f"{'PASS' if caught else 'FAIL'} fault {fault} {'caught' if caught else 'not caught'} by "
              f"{FAULTS[fault]}")
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
