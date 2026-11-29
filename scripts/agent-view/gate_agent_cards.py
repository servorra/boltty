#!/usr/bin/env python3
"""Gates N1 to N12: agent cards in the window and agent desktop notifications (editor-plan.md 13.4 and 13.6, step
N2), built on the session server's agent events (gate_agent_events.py, step N1).

Usage: gate_agent_cards.py [--app PATH] [--fault NAME] [--only N1|...|N12] [--keep]

Each check runs boltty-gpui (built with control-faults) in the side tabs harness (side_window.SideWindow: scratch HOME
and XDG folders, the fixture repositories ~/alpha and ~/beta) at scale 1, with a fake `notify-send` first on PATH that
logs its argv as one JSON line per call. Agents are the fake ACP agent (fake_acp_agent.py), started through the owner
API in a pane whose shell was sent `cd ~/alpha`, so the pane's project is `alpha`; questions come from the window's
own permission hook (`<app> hook ask`) run by that pane's shell. A card shows only for an agent whose pane is not
the focused, visible one (its inline Blocks card is the notice there), so each agent gets a tab of its own, hidden
behind tab 0 (a plain shell), unless a check says otherwise. Keyboard focus is taken from the window with
SideWindow.unfocus (X focus None), as switching to another program does.

Record contract (to go into scripts/window-chrome/RECORD.md):
  landmark event-card        one per agent card drawn, index its place from the corner (0 nearest it), with fields
                             kind ("needs_you" | "done" | "stopped"), title ("claude needs you", "pi is done",
                             "codex stopped, exit code 1"), text (the one line: the permission's title, the turn's last
                             line or the exit reason, masked), agent, project, pane (the tab id), event (the
                             agent_events id) and remaining_ms (the time left before it leaves; null for needs_you)
  controls (main-window)     each card's buttons, kind "button", group "event-card:<event>": the permission's or the
                             question's options as the Blocks card and the question bar label them, then "Open",
                             "Dismiss", and "Restart" on a stopped card whose agent can be started again
  landmark event-cards-more  the "+N more" pill, text "+N more"; absent while three or fewer cards wait
Settings keys (Settings > Agents, Notifications): notify_needs_you, notify_done, notify_stopped, each
"card-and-desktop" (the default) | "card" | "desktop" | "nothing"; notify_card_seconds 2 to 60 (default 8);
notify_corner "bottom-right" (the default) | "top-right".

Expected results, fixed before the run (seconds are the longest wait):
  N1 needs you, ACP   ask-run (agent "claude"), prompt "Run the test": within 5 s one event-card, kind needs_you,
                      title "claude needs you", text "cargo test -j 8 -p boltty-gpui status_line", project "alpha",
                      its option buttons exactly ["Allow once", "Always allow cargo test", "Deny"] (the Blocks card's
                      agent-ask labels, the same list); a click on "Allow once": within 2 s the fake's log holds the
                      response {"outcome": "selected", "optionId": "allow_once"}, the Blocks card's agent-ask buttons
                      are gone, the card is gone; the agent got no other prompt and the prompt box is empty.
  N2 needs you, hook  the pane's shell runs `<app> hook ask --pane T --text "Run cargo test?" --options yes,no
                      --timeout 30`: within 5 s an event-card, kind needs_you, text "Run cargo test?", buttons "Yes"
                      and "No" before Open; a click on Yes: the hook prints "allow" and exits 0 within 3 s, the card
                      goes, and the pane's command input holds no text.
  N3 done, stopped    agent "pi" on a turn saying "Looking.\\nAll three tests pass.": a card "pi is done", text "All
                      three tests pass.", present at 6 s and gone by 10 s with the pointer away; a second such turn
                      with the pointer held on the card from 1 s: present at 12 s, gone between 6 s and 10 s after the
                      pointer leaves. Agent "pi" whose turn is {"exit": 0}: a card "pi is done", never one "stopped".
                      Agent "codex" on crash: a card "codex stopped, exit code 1" with a Restart button. ask-run
                      waiting: its card still there after 60 s.
  N3b placement       four ask-run agents (claude, pi, codex, gemini) asking one after another: exactly three
                      event-cards, each 360 wide, x the same, 8 apart, their bottoms in the window's lower half, index 0
                      the newest (gemini) and lowest, and event-cards-more "+1 more". With notify_corner "top-right":
                      the same in the upper half, index 0 the newest and highest.
  N4 answered else-   ask-run's card, then "Allow once" clicked in the Blocks card (agent-ask): the event-card is gone
     where            within 1 s.
  N5 keyboard         ask-run's card, the prompt box focused: "next" typed and Enter: the fake got no permission
                      response (the prompt queues behind the turn); Ctrl+F6 until a button of group event-card:* has the
                      keyboard (at most 40 presses), Enter: the response is the card's first option, allow_once.
  N6 desktop          window unfocused, ask-run: within 5 s exactly one notify-send call, argv exactly
                      ["--app-name=Boltty", "--", "claude needs you",
                      "cargo test -j 8 -p boltty-gpui status_line · alpha · <tab id>"], none holding "--action". A
                      second window, focused, same story: no call within 5 s.
  N7 markup           window unfocused, a permission titled `<a href="http://127.0.0.1:PORT/">x</a> & <img src=x>`
                      (PORT the gate's own listener): the body argument starts with
                      `&lt;a href="http://127.0.0.1:PORT/"&gt;x&lt;/a&gt; &amp; &lt;img src=x&gt;`, and the
                      listener accepted 0 connections.
  N8 masked           window unfocused, a permission titled "deploy with " + the fixture secret: the card's text and
                      the body argument hold "deploy with " + 40 "*" and not the secret.
  N9 rate             window unfocused, one agent asking 20 permissions 100 ms apart: 5 s after the first, 1
                      notify-send call and exactly one event-card for that pane.
  N10 per event       notify_done "nothing": a done turn gives no card and no call (window unfocused).
                      notify_stopped "card" (and notify_needs_you "card", since crash asks a permission first): crash
                      gives a stopped card and no call (unfocused). notify_needs_you "desktop",
                      unfocused: ask-run gives one call and no card. notify_card_seconds 3: a done card is present at
                      1.5 s and gone by 4.5 s.
  N11 Post-AI         a window with post_ai true, unfocused: the hook asked in a pane is refused, agent_events stays
                      empty, no event-card, no notify-send call for 5 s; then `printf '\\e]9;osc-nine\\a'` in a pane:
                      within 5 s one notify-send call whose argv holds "osc-nine" (programs' notifications unchanged).
  N13 focused pane    a card shows only for an agent whose pane is not the focused, visible one: ask-run in the
                      focused first pane: its inline Blocks card (agent-ask) within 5 s and no event-card 2 s on; ask-run
                      (agent "codex") in a tab of its own, hidden: a card "codex needs you" within 5 s; that tab made
                      active: the card gone within 1 s. Every other story starts its agents in tabs hidden behind tab
                      0, so their pane is never the focused one.
  N12 programs        `cargo test --release -j 8 -p boltty-core --lib anchor_tests` and
     unchanged        scripts/terminal-pane/gate_minor.py --app APP both pass.

The fixture secret is the masker's GitHub token pattern, "ghp_" and 36 A's, made at run time so no file holds it.

Planted faults (BOLTTY_CONTROL_FAULT; each must fail exactly its check):
  card-types-key N1, card-hook-keys N2, done-sticks N3, exit0-stopped N3, cards-uncapped N3b, card-orphan N4,
  card-steals-enter N5, desktop-when-focused N6, desktop-actions N6, markup-raw N7, card-unmasked N8, no-rate N9,
  setting-ignored N10, postai-cards N11, card-for-focused-pane N13

Prints one "PASS Nn name" or "FAIL Nn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). While the window
draws no agent cards, every check that needs one fails with what it did not find.
"""

import json
import os
import shlex
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
PYTHON = "/usr/bin/python3"
FAKE = HERE / "fake_acp_agent.py"
SCENARIOS = HERE / "scenarios"
SCREEN = "main-window"
ASK_RUN_TITLE = "cargo test -j 8 -p boltty-gpui status_line"
ASK_RUN_OPTIONS = ["Allow once", "Always allow cargo test", "Deny"]
SECRET = "ghp_" + "A" * 36
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "startup_animation": False,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
}
NAMES = {
    "N1": "needs-you-acp",
    "N2": "needs-you-hook",
    "N3": "done-stopped",
    "N3b": "placement",
    "N4": "answered-elsewhere",
    "N5": "keyboard",
    "N6": "desktop",
    "N7": "markup",
    "N8": "masked",
    "N9": "rate",
    "N10": "per-event",
    "N11": "post-ai",
    "N12": "programs-unchanged",
    "N13": "focused-pane",
}
FAULTS = {
    "card-types-key": "N1",
    "card-hook-keys": "N2",
    "done-sticks": "N3",
    "exit0-stopped": "N3",
    "cards-uncapped": "N3b",
    "card-orphan": "N4",
    "card-steals-enter": "N5",
    "desktop-when-focused": "N6",
    "desktop-actions": "N6",
    "markup-raw": "N7",
    "card-unmasked": "N8",
    "no-rate": "N9",
    "setting-ignored": "N10",
    "postai-cards": "N11",
    "card-for-focused-pane": "N13",
}
results = {}


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wait(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def shown(line):
    return bool(line) and any(line.get("box") or [0, 0, 0, 0])


NOTIFY_SEND = """#!/usr/bin/python3
import json, sys
with open({log!r}, "a", encoding="utf-8") as out:
    out.write(json.dumps(sys.argv[1:]) + "\\n")
"""


class Story:
    """One window with the fake notify-send first on PATH."""

    def __init__(self, **config):
        self.root = Path(tempfile.mkdtemp(prefix="boltty-cards-"))
        shim = self.root / "shim"
        shim.mkdir()
        self.calls_log = self.root / "notify-send.log"
        (shim / "notify-send").write_text(NOTIFY_SEND.format(log=str(self.calls_log)))
        (shim / "notify-send").chmod(0o755)
        self.win = SideWindow(
            self.root,
            APP,
            {**CONFIG, **config},
            fault=FAULT,
            extra_env={"SHELL": "/bin/bash", "PATH": f"{shim}:/usr/bin:/bin"},
            keep=KEEP,
        )
        chrome_harness.until(lambda: self.win.screen(SCREEN), "the window draws", 20)
        self.owner = self.win.owner
        self.home = self.win.work / "home"
        self.agents = 0

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.root, ignore_errors=True)

    # agents and questions

    def show_tab(self, index):
        """Makes tab `index` the active one (Ctrl+Tab until the workspace says so)."""
        for _ in range(len(self.win.workspace()["groups"]) + 1):
            if self.win.workspace().get("active") == index:
                return
            self.win.x("windowfocus", "--sync", self.win.wid)
            self.win.key("ctrl+Tab")
            time.sleep(0.4)
        if self.win.workspace().get("active") != index:
            raise Fail(f"tab {index} did not become active")

    def pane_in_alpha(self, first=False):
        """A pane whose shell is in ~/alpha (the project `alpha`): a new tab, left hidden behind tab 0 (a card shows
        only for an agent whose pane is not the focused, visible one), or with `first` the focused first pane."""
        tab = 0 if first else self.win.new_tab()
        pane = self.win.pane_of(tab)
        self.win.send(tab, "cd ~/alpha\n")
        if not wait(lambda: self.win.cwd(pane).endswith("/alpha"), 10):
            raise Fail(f"the pane's shell did not reach ~/alpha ({self.win.cwd(pane)!r})")
        if not first:
            self.show_tab(0)
        return tab, pane

    def start_agent(self, scenario, name, prompt="Run the test", first=False, away=False):
        """An ACP agent named `name` on `scenario` (a name in scenarios/ or a path) in a pane in ~/alpha, in a tab of
        its own behind tab 0 (or with `first` in the focused first pane); returns (pane id, the fake's log). With
        `away` the window loses the keyboard once the tab is set up (opening and switching tabs gives it back) and
        before the agent starts."""
        self.last_tab, pane = self.pane_in_alpha(first)
        if away:
            self.win.unfocus()
        self.agents += 1
        log = self.root / f"fake-{self.agents}.log"
        path = scenario if isinstance(scenario, Path) else SCENARIOS / f"{scenario}.json"
        argv = [PYTHON, str(FAKE), "--scenario", str(path), "--log", str(log)]
        self.owner.call(3, "agent_tool_set", tab_id=pane, name=name)
        self.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(self.home / "alpha"), name=name)
        if prompt is not None:
            self.owner.call(4, "agent_prompt", tab_id=pane, text=prompt)
        return pane, log

    def write_scenario(self, name, turns):
        path = self.root / f"{name}.json"
        path.write_text(json.dumps({"about": f"gate_agent_cards {name}", "turns": turns}), encoding="utf-8")
        return path

    def hook(self, tab, pane, text, options="yes,no", timeout=30):
        """The pane's shell runs the permission hook; its answer and exit code go to ~/hook.out."""
        out = self.home / "hook.out"
        out.unlink(missing_ok=True)
        command = (
            f"{shlex.quote(str(APP))} hook ask --pane {pane} --text {shlex.quote(text)} --options {options} "
            f"--timeout {timeout} > {shlex.quote(str(out))}; echo \"exit $?\" >> {shlex.quote(str(out))}\n"
        )
        self.win.send(tab, command)
        return out

    # the record

    def latest(self, name):
        found = {}
        for line in self.win.records():
            if line.get("record") == "landmark" and line.get("name") == name:
                found[line.get("index", 0)] = line
        return found

    def cards(self):
        return [line for _, line in sorted(self.latest("event-card").items()) if shown(line)]

    def card(self, kind=None, title=None):
        return next(
            (c for c in self.cards() if (kind is None or c.get("kind") == kind) and (title is None or c.get("title") == title)),
            None,
        )

    def more(self):
        line = self.latest("event-cards-more").get(0)
        return line.get("text") if shown(line) else None

    def controls(self, group=None):
        line = self.win.screen(SCREEN) or {}
        return [c for c in line.get("controls", []) if group is None or c.get("group") == group]

    def buttons(self, card):
        return [c.get("label") for c in self.controls(f"event-card:{card.get('event')}")]

    def click(self, control):
        x, y, w, h = control["box"]
        self.win.move(x + w / 2, y + h / 2)
        time.sleep(0.15)
        self.win.x("click", "1")
        time.sleep(0.3)

    def click_label(self, group, label):
        control = next((c for c in self.controls(group) if c.get("label") == label), None)
        if control is None:
            raise Fail(f"no button {label!r} in group {group} (it has {[c.get('label') for c in self.controls(group)]})")
        self.click(control)

    def focused(self):
        line = self.win.screen(SCREEN) or {}
        return next((c for c in line.get("controls", []) if c.get("id") == line.get("focus")), None)

    def calls(self):
        if not self.calls_log.exists():
            return []
        return [json.loads(line) for line in self.calls_log.read_text().splitlines() if line.strip()]


def fake_lines(log):
    if not log.exists():
        return []
    out = []
    for raw in log.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            out.append(json.loads(raw))
        except ValueError:
            continue
    return out


def responses(log):
    """The outcomes the window sent for the fake's permission requests, in order."""
    lines = fake_lines(log)
    asked = {
        line["msg"]["id"]
        for line in lines
        if line.get("dir") == "out" and line.get("msg", {}).get("method") == "session/request_permission"
    }
    return [
        (line["msg"].get("result") or {}).get("outcome")
        for line in lines
        if line.get("dir") == "in" and "msg" in line and "method" not in line["msg"] and line["msg"].get("id") in asked
    ]


def prompts(log):
    return [
        "".join(b.get("text", "") for b in line["msg"]["params"].get("prompt", []) if b.get("type") == "text")
        for line in fake_lines(log)
        if line.get("dir") == "in" and line.get("msg", {}).get("method") == "session/prompt"
    ]


def ask_step(tool, title, wait_for_answer=True):
    options = [
        {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
        {"optionId": "reject_once", "name": "Deny", "kind": "reject_once"},
    ]
    step = {"ask": {"tool": tool, "title": title, "kind": "execute", "options": options}}
    if not wait_for_answer:
        step["ask"]["wait"] = False
    return [{"tool": {"id": tool, "kind": "execute", "title": title, "status": "pending"}}, step]


def run(number, body):
    wrong = []
    try:
        body(wrong)
    except (Fail, chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError,
            subprocess.CalledProcessError) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    check(number, not wrong, "; ".join(wrong))


def story(body, **config):
    """Runs body(s, wrong) in a fresh window, closing it whatever happens."""

    def inner(wrong):
        s = Story(**config)
        try:
            body(s, wrong)
        finally:
            s.close()

    return inner


# ---------------------------------------------------------------- the checks


def n1(s, wrong):
    _, log = s.start_agent("ask-run", "claude")
    card = wait(lambda: s.card("needs_you"), 5)
    if card is None:
        raise Fail("no needs_you event-card within 5 s of the permission request")
    found = (card.get("title"), card.get("text"), card.get("project"))
    if found != ("claude needs you", ASK_RUN_TITLE, "alpha"):
        wrong.append(f"card title, text, project {found}")
    options = [b for b in s.buttons(card) if b not in ("Open", "Dismiss", "Restart")]
    if options != ASK_RUN_OPTIONS:
        wrong.append(f"card options {options}, want the Blocks card's {ASK_RUN_OPTIONS}")
    s.click_label(f"event-card:{card.get('event')}", "Allow once")
    if not wait(lambda: responses(log) == [{"outcome": "selected", "optionId": "allow_once"}], 2):
        wrong.append(f"after Allow once: responses {responses(log)}")
    if not wait(lambda: s.card("needs_you") is None, 2):
        wrong.append("the event-card still waits after the answer")
    # The agent's own pane: its Blocks card is answered too.
    s.show_tab(s.last_tab)
    time.sleep(1)
    if s.controls("agent-ask"):
        wrong.append(f"the Blocks card still offers {[c.get('label') for c in s.controls('agent-ask')]}")
    prompt_box = s.latest("agent-prompt").get(0) or {}
    if prompts(log) != ["Run the test"] or (prompt_box.get("text") or ""):
        wrong.append(f"the agent's prompts {prompts(log)}, the prompt box {prompt_box.get('text')!r}")


def n2(s, wrong):
    tab, pane = s.pane_in_alpha()
    s.owner.call(3, "agent_tool_set", tab_id=pane, name="Probe agent")
    out = s.hook(tab, pane, "Run cargo test?")
    card = wait(lambda: s.card("needs_you"), 5)
    if card is None:
        raise Fail("no needs_you event-card within 5 s of the hook's question")
    if card.get("text") != "Run cargo test?":
        wrong.append(f"card text {card.get('text')!r}")
    if s.buttons(card)[:2] != ["Yes", "No"]:
        wrong.append(f"card buttons {s.buttons(card)}, want Yes, No first")
    s.click_label(f"event-card:{card.get('event')}", "Yes")
    if not wait(lambda: out.exists() and out.read_text().split() == ["allow", "exit", "0"], 3):
        wrong.append(f"the hook's answer {out.read_text() if out.exists() else None!r}, want allow and exit 0")
    if not wait(lambda: s.card("needs_you") is None, 2):
        wrong.append("the card stays after the answer")
    s.show_tab(tab)
    time.sleep(0.8)
    typed = (s.latest("command-input").get(0) or {}).get("text") or ""
    if typed:
        wrong.append(f"the pane's command input holds {typed!r}: a key was typed")


def n3(s, wrong):
    said = s.write_scenario("pi-done", [[{"say": "Looking.\nAll three tests pass."}],
                                        [{"say": "Looking.\nAll three tests pass."}]])
    pane, _log = s.start_agent(said, "pi", prompt="Check")
    started = time.monotonic()
    card = wait(lambda: s.card("done", "pi is done"), 5)
    if card is None:
        raise Fail("no 'pi is done' card within 5 s of the turn's end")
    if card.get("text") != "All three tests pass.":
        wrong.append(f"done card text {card.get('text')!r}")
    s.win.away()
    time.sleep(max(0, 6 - (time.monotonic() - started)))
    if s.card("done", "pi is done") is None:
        wrong.append("the done card left before 6 s")
    time.sleep(max(0, 10 - (time.monotonic() - started)))
    if s.card("done", "pi is done") is not None:
        wrong.append("the done card is still there at 10 s")
    s.owner.call(4, "agent_prompt", tab_id=pane, text="Check again")
    card = wait(lambda: s.card("done", "pi is done"), 5)
    if card is None:
        wrong.append("no card for the second turn")
    else:
        shown_at = time.monotonic()
        time.sleep(1)
        x, y, w, h = card["box"]
        s.win.move(x + w / 2, y + h / 2)
        time.sleep(max(0, 12 - (time.monotonic() - shown_at)))
        if s.card("done", "pi is done") is None:
            wrong.append("with the pointer on it the card left before 12 s")
        s.win.away()
        left = time.monotonic()
        time.sleep(6)
        if s.card("done", "pi is done") is None:
            wrong.append("the card left within 6 s of the pointer leaving")
        time.sleep(max(0, 10 - (time.monotonic() - left)))
        if s.card("done", "pi is done") is not None:
            wrong.append("the card is still there 10 s after the pointer left")
    exits = s.write_scenario("exit0", [[{"exit": 0}]])
    s.start_agent(exits, "pi", prompt="Go", first=False)
    if not wait(lambda: s.card("done", "pi is done"), 5):
        wrong.append("an agent exiting 0 gives no 'pi is done' card")
    if any(c.get("kind") == "stopped" and c.get("agent") == "pi" for c in s.cards()):
        wrong.append("an agent exiting 0 gives a stopped card")
    s.start_agent("crash", "codex", prompt="Build", first=False)
    stopped = wait(lambda: s.card("stopped", "codex stopped, exit code 1"), 5)
    if stopped is None:
        wrong.append(f"no 'codex stopped, exit code 1' card (cards {[c.get('title') for c in s.cards()]})")
    elif "Restart" not in s.buttons(stopped):
        wrong.append(f"the stopped card's buttons {s.buttons(stopped)} have no Restart")
    s.start_agent("ask-run", "claude", first=False)
    asking = wait(lambda: s.card("needs_you", "claude needs you"), 5)
    if asking is None:
        wrong.append("no needs-you card for claude")
    else:
        time.sleep(60)
        if s.card("needs_you", "claude needs you") is None:
            wrong.append("the needs-you card left before 60 s")


def placement(s, wrong, top):
    names = ["claude", "pi", "codex", "gemini"]
    for name in names:
        s.start_agent("ask-run", name)
        if not wait(lambda name=name: any(c.get("agent") == name for c in s.cards()) or len(s.cards()) >= 3, 5):
            raise Fail(f"no card for {name} within 5 s")
        time.sleep(0.3)
    time.sleep(1)
    cards = s.cards()
    corner = "top right" if top else "bottom right"
    if len(cards) != 3:
        wrong.append(f"{corner}: {len(cards)} cards drawn, want 3")
    if s.more() != "+1 more":
        wrong.append(f"{corner}: the pill reads {s.more()!r}, want '+1 more'")
    if not cards:
        return
    boxes = [c["box"] for c in cards]
    if any(b[2] != 360 for b in boxes) or len({b[0] for b in boxes}) != 1:
        wrong.append(f"{corner}: card boxes {boxes}, want 360 wide at one x")
    ordered = sorted(boxes, key=lambda b: b[1])
    gaps = [ordered[i + 1][1] - (ordered[i][1] + ordered[i][3]) for i in range(len(ordered) - 1)]
    if any(g != 8 for g in gaps):
        wrong.append(f"{corner}: gaps between cards {gaps}, want 8")
    if cards[0].get("agent") != "gemini":
        wrong.append(f"{corner}: the card nearest the corner is {cards[0].get('agent')!r}, want the newest, gemini")
    height = s.win.ph
    first = boxes[0]
    if top:
        if first[1] != min(b[1] for b in boxes) or first[1] + first[3] > height / 2:
            wrong.append(f"top right: the newest card {first} is not the highest in the upper half")
    elif first[1] != max(b[1] for b in boxes) or first[1] < height / 2:
        wrong.append(f"bottom right: the newest card {first} is not the lowest in the lower half")


def n3b(wrong):
    story(lambda s, w: placement(s, w, False))(wrong)
    story(lambda s, w: placement(s, w, True), notify_corner="top-right")(wrong)


def n4(s, wrong):
    # Answered elsewhere: through the owner API (another window, or a Blocks view this window does not draw now),
    # with the agent's tab left hidden, since showing it would take the card away by itself.
    pane, _ = s.start_agent("ask-run", "claude")
    if wait(lambda: s.card("needs_you"), 5) is None:
        raise Fail("no needs_you card within 5 s")
    events = s.owner.call(4, "agent_events", after=0)["events"]
    asked = [e.get("permission_id") for e in events if e.get("kind") == "needs_you" and e.get("tab_id") == pane]
    if not asked:
        raise Fail(f"no needs_you event with a permission_id for the pane: {events}")
    s.owner.call(4, "agent_answer", tab_id=pane, permission_id=asked[-1], option_id="allow_once")
    if not wait(lambda: s.card("needs_you") is None, 1):
        wrong.append("the event-card is still there 1 s after the permission was answered elsewhere")


def n5(s, wrong):
    # The prompt box is that of an agent in the focused pane (its turns only say something); the card is another
    # agent's, whose tab is hidden.
    said = s.write_scenario("idle", [[{"say": "Ready."}], [{"say": "Noted."}]])
    s.start_agent(said, "pi", prompt="Hello", first=True)
    _, log = s.start_agent("ask-run", "claude")
    if wait(lambda: s.card("needs_you"), 5) is None:
        raise Fail("no needs_you card within 5 s")
    # The card comes with the event at once; the pane's Blocks view with the window's next look at the server.
    prompt = wait(lambda: (s.latest("agent-prompt").get(0) or {}).get("box"), 3)
    box = prompt or None
    if not box or not any(box):
        raise Fail("no agent-prompt box to type in within 3 s")
    s.click({"box": box})
    s.win.type("next")
    s.win.key("Return")
    time.sleep(1)
    if responses(log):
        wrong.append(f"Enter in the prompt box answered the card: {responses(log)}")
    reached = None
    for _ in range(40):
        focused = s.focused()
        if focused and str(focused.get("group", "")).startswith("event-card:"):
            reached = focused
            break
        s.win.key("ctrl+F6")
    if reached is None:
        raise Fail("Ctrl+F6 did not reach a card's button in 40 presses")
    s.win.key("Return")
    if not wait(lambda: responses(log)[:1] == [{"outcome": "selected", "optionId": "allow_once"}], 2):
        wrong.append(f"Enter on the card: responses {responses(log)}, want allow_once")


def n6(wrong):
    def away(s, wrong):
        pane, _ = s.start_agent("ask-run", "claude", away=True)
        if not wait(lambda: s.calls(), 5):
            raise Fail("no notify-send call within 5 s with the window unfocused")
        time.sleep(1)
        want = ["--app-name=Boltty", "--", "claude needs you", f"{ASK_RUN_TITLE} · alpha · {pane}"]
        calls = s.calls()
        if calls != [want]:
            wrong.append(f"notify-send calls {calls}, want [{want}]")
        if any("--action" in a for c in calls for a in c):
            wrong.append("a notify-send call has an --action")

    def here(s, wrong):
        s.win.focus_window()
        s.start_agent("ask-run", "claude")
        if wait(lambda: s.card("needs_you"), 5) is None:
            wrong.append("focused: no card")
        time.sleep(5)
        if s.calls():
            wrong.append(f"focused: notify-send was called {s.calls()}")

    story(away)(wrong)
    story(here)(wrong)


class Listener:
    """A local TCP listener that counts the connections it accepts."""

    def __init__(self):
        self.sock = socket.socket()
        self.sock.bind(("127.0.0.1", 0))
        self.sock.listen(8)
        self.port = self.sock.getsockname()[1]
        self.accepted = 0
        threading.Thread(target=self.serve, daemon=True).start()

    def serve(self):
        while True:
            try:
                conn, _ = self.sock.accept()
            except OSError:
                return
            self.accepted += 1
            conn.close()

    def close(self):
        self.sock.close()


def n7(s, wrong):
    listener = Listener()
    try:
        title = f'<a href="http://127.0.0.1:{listener.port}/">x</a> & <img src=x>'
        s.start_agent(s.write_scenario("markup", [ask_step("m1", title)]), "claude", away=True)
        if not wait(lambda: s.calls(), 5):
            raise Fail("no notify-send call within 5 s")
        body = s.calls()[0][-1]
        want = f'&lt;a href="http://127.0.0.1:{listener.port}/"&gt;x&lt;/a&gt; &amp; &lt;img src=x&gt;'
        if not body.startswith(want):
            wrong.append(f"body {body!r}, want it to start with {want!r}")
        time.sleep(2)
        if listener.accepted:
            wrong.append(f"the listener accepted {listener.accepted} connections")
    finally:
        listener.close()


def n8(s, wrong):
    s.start_agent(s.write_scenario("secret", [ask_step("s1", "deploy with " + SECRET)]), "claude", away=True)
    card = wait(lambda: s.card("needs_you"), 5)
    masked = "deploy with " + "*" * 40
    if card is None or card.get("text") != masked:
        wrong.append(f"card text {card and card.get('text')!r}, want {masked!r}")
    if not wait(lambda: s.calls(), 5):
        wrong.append("no notify-send call")
    elif not s.calls()[0][-1].startswith(masked):
        wrong.append(f"body {s.calls()[0][-1]!r}")
    shown_cards = [line for line in s.win.records() if line.get("name") in ("event-card", "event-cards-more")]
    if SECRET in json.dumps(shown_cards) or SECRET in json.dumps(s.calls()):
        wrong.append("the secret is in a card's record lines or in notify-send's argv")


def n9(s, wrong):
    steps = []
    for i in range(20):
        steps += ask_step(f"q{i}", f"step {i}", wait_for_answer=False) + [{"sleep_ms": 100}]
    pane, _ = s.start_agent(s.write_scenario("twenty", [steps + [{"sleep_ms": 10_000}]]), "claude", away=True)
    time.sleep(5)
    mine = [c for c in s.cards() if c.get("pane") == pane]
    if len(s.calls()) != 1 or len(mine) != 1:
        wrong.append(f"{len(s.calls())} notify-send calls and {len(mine)} cards for the pane, want 1 and 1")


def n10(wrong):
    said = [[{"say": "Done here."}]]

    def done_nothing(s, wrong):
        s.start_agent(s.write_scenario("done", said), "pi", prompt="Go", away=True)
        time.sleep(4)
        if s.cards() or s.calls():
            wrong.append(f"notify_done nothing: cards {[c.get('title') for c in s.cards()]}, calls {s.calls()}")

    def stopped_card(s, wrong):
        s.start_agent("crash", "codex", prompt="Build", away=True)
        if not wait(lambda: s.card("stopped"), 5):
            wrong.append("notify_stopped card: no stopped card")
        time.sleep(2)
        if s.calls():
            wrong.append(f"notify_stopped card: notify-send called {s.calls()}")

    def needs_desktop(s, wrong):
        s.start_agent("ask-run", "claude", away=True)
        if not wait(lambda: s.calls(), 5):
            wrong.append("notify_needs_you desktop: no notify-send call")
        time.sleep(1)
        if s.cards():
            wrong.append(f"notify_needs_you desktop: cards {[c.get('title') for c in s.cards()]}")

    def three_seconds(s, wrong):
        s.start_agent(s.write_scenario("done", said), "pi", prompt="Go")
        if not wait(lambda: s.card("done"), 5):
            wrong.append("notify_card_seconds 3: no done card")
            return
        shown_at = time.monotonic()
        s.win.away()
        time.sleep(1.5)
        if s.card("done") is None:
            wrong.append("notify_card_seconds 3: the card left before 1.5 s")
        time.sleep(max(0, 4.5 - (time.monotonic() - shown_at)))
        if s.card("done") is not None:
            wrong.append("notify_card_seconds 3: the card is still there at 4.5 s")

    story(done_nothing, notify_done="nothing")(wrong)
    # The crash scenario asks a permission before it stops: its needs-you event stays off the desktop too, so only
    # the stopped event's setting is tested.
    story(stopped_card, notify_stopped="card", notify_needs_you="card")(wrong)
    story(needs_desktop, notify_needs_you="desktop")(wrong)
    story(three_seconds, notify_card_seconds=3)(wrong)


def n11(s, wrong):
    tab, pane = s.pane_in_alpha()
    s.win.unfocus()
    s.hook(tab, pane, "Run cargo test?", timeout=3)
    time.sleep(5)
    events = s.owner.call(4, "agent_events", after=0)["events"]
    if events or s.cards() or s.calls():
        wrong.append(f"Post-AI: events {events}, cards {[c.get('title') for c in s.cards()]}, calls {s.calls()}")
    s.win.send(tab, "printf '\\033]9;osc-nine\\a'\n")
    if not wait(lambda: any("osc-nine" in a for c in s.calls() for a in c), 5):
        wrong.append(f"Post-AI: a program's OSC 9 did not reach notify-send ({s.calls()})")


def n13(s, wrong):
    # The focused, visible pane's agent: its own Blocks card is the notice, and no event-card shows.
    s.start_agent("ask-run", "claude", first=True)
    if not wait(lambda: s.controls("agent-ask"), 5):
        raise Fail("no inline Blocks card (agent-ask) for the focused pane's agent within 5 s")
    time.sleep(2)
    if s.cards():
        wrong.append(f"focused pane: event-cards {[c.get('title') for c in s.cards()]}, want none")
    # An agent in another tab: an event-card.
    s.start_agent("ask-run", "codex")
    card = wait(lambda: s.card("needs_you", "codex needs you"), 5)
    if card is None:
        raise Fail(f"no 'codex needs you' card for the hidden tab's agent (cards {[c.get('title') for c in s.cards()]})")
    # Focusing that tab: its card goes within 1 s.
    s.show_tab(s.last_tab)
    if not wait(lambda: s.card("needs_you", "codex needs you") is None, 1):
        wrong.append("the card stays more than 1 s after its pane became the focused one")


def n12(wrong):
    env = {**os.environ}
    env.pop("BOLTTY_CONTROL_FAULT", None)
    tests = subprocess.run(
        ["cargo", "test", "--release", "-j", "8", "-p", "boltty-core", "--lib", "anchor_tests"],
        cwd=REPO, env=env, capture_output=True, text=True, check=False,
    )
    if tests.returncode:
        wrong.append(f"anchor_tests: {(tests.stdout + tests.stderr).strip().splitlines()[-1:]}")
    minor = subprocess.run(
        [sys.executable, str(REPO / "scripts/terminal-pane/gate_minor.py"), "--app", str(APP)],
        cwd=REPO, env=env, capture_output=True, text=True, check=False,
    )
    if minor.returncode:
        failed = [line for line in minor.stdout.splitlines() if line.startswith("FAIL")]
        wrong.append(f"gate_minor.py: {failed[:3] or minor.stdout.strip().splitlines()[-1:]}")


CHECKS = {
    "N1": lambda: run("N1", story(n1)),
    "N2": lambda: run("N2", story(n2)),
    "N3": lambda: run("N3", story(n3)),
    "N3b": lambda: run("N3b", n3b),
    "N4": lambda: run("N4", story(n4)),
    "N5": lambda: run("N5", story(n5)),
    "N6": lambda: run("N6", n6),
    "N7": lambda: run("N7", story(n7)),
    "N8": lambda: run("N8", story(n8)),
    "N9": lambda: run("N9", story(n9)),
    "N10": lambda: run("N10", n10),
    "N11": lambda: run("N11", story(n11, post_ai=True)),
    "N12": lambda: run("N12", n12),
    "N13": lambda: run("N13", story(n13)),
}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty-gpui at {APP}")
        return 1
    chosen = [ONLY] if ONLY else ([FAULTS[FAULT]] if FAULT else list(CHECKS))
    for number in chosen:
        CHECKS[number]()
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
