#!/usr/bin/env python3
"""Gate for the Agent mode of the input under a pane (plan S5; Marc, Y42 B): the input is the place to start an
agent, Enter in this pane with the typed text as its first prompt, Alt+Enter in a split; Ctrl+Shift+G keeps the
picker, which starts a tool with `acp_command` in Blocks.

Usage: gate_agent_input.py [--app PATH] [--fault NAME] [--only I1|I2|...] [--keep]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) in agent_kit.AgentWindow, one fresh
window per check: one pane, Editor input, and the two agent tools in this order, "Fake ACP" (with acp_command, the
fake ACP agent on "echo-prompt") and "Fake terminal" (the same program as a plain command). The fake's log is
win.fake_log (README.md, "Log"). Keys and text are typed with xdotool, as a person types them.

Record contract (to go into scripts/window-chrome/RECORD.md), on the pane that last had the keyboard:
  landmark command-input   gains the field "mode": "shell" or "agent" (the input is the prompt box in "agent")
  the agent chip           in Agent mode, a control of kind "chip", group "agent-chip", label the tool the input
                           starts: the first tool in config order until another is chosen from the chip's list
  the Shell | Agent switch the segments "Shell" and "Agent" of group "command-mode", as today; choosing Agent puts
                           the input in Agent mode with the keyboard in it
A pane in Blocks shows landmark agent-strip (S4's and S7's contract: one per pane showing a strip, in the panes'
reading order).

Expected results, fixed before the run (seconds are the longest wait):
  I1 enter          a click on the Agent segment: within 2 s the input's mode is "agent" and the chip "Fake ACP"
                    shows; `Show how many panes need you` typed and Enter: within 5 s the log holds session/new with
                    "cwd" equal to the pane's folder (the owner API's terminal_cwd), then session/prompt with exactly
                    that text; the workspace still has one pane, and that pane shows an agent-strip.
  I2 alt-enter      Agent mode as in I1, `Find the slow test` typed and Alt+Enter: within 5 s the workspace has two
                    panes; the new pane's pane landmark lies right of the first pane's (its x greater); exactly one
                    agent-strip shows, inside the new pane; the log's prompts are exactly ["Find the slow test"]. The
                    first pane is still the shell's: `echo still-shell` sent to it (owner input) ends a block with
                    output "still-shell" within 3 s.
  I3 shell-mode     the input as it starts (mode "shell"): `echo ok` typed and Enter: within 3 s a block `echo ok`
                    ends with exit 0 and output "ok"; 2 s later the fake's log does not exist or is empty.
  I4 picker         Ctrl+Shift+G: within 2 s the agent-picker screen lists the tool rows (group agent-picker-tools)
                    "Fake ACP", "Fake terminal", in that order; Enter (the first, Fake ACP) starts it in a new pane:
                    within 5 s two panes, an agent-strip inside the new one, and session/new in the log.
  I5 post-ai        a window started with post_ai true: no segment "Agent" in command-mode and no agent-chip control;
                    the input's mode is "shell"; `echo pa` typed and Enter runs in the shell (a block with output
                    "pa", 3 s) and the mode stays "shell"; Ctrl+Shift+G writes no agent-picker screen with controls
                    within 1 s; the fake's log does not exist or is empty.

Prints one "PASS In name" or "FAIL In name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go in BOLTTY_CONTROL_FAULT (a boltty-gpui built with the control-faults feature), one per check:
  start-in-new-pane I1, alt-enter-same-pane I2, shell-mode-starts-agent I3, picker-unbound I4, postai-agent-mode I5.
"""

import os
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "terminal-pane"))
from pane_api import blocks, to_shell

from agent_kit import AgentWindow, Fail, FakeLog

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
SCREEN = "main-window"
TOOLS = ["Fake ACP", "Fake terminal"]

NAMES = {"I1": "enter", "I2": "alt-enter", "I3": "shell-mode", "I4": "picker", "I5": "post-ai"}
FAULTS = {
    "start-in-new-pane": "I1",
    "alt-enter-same-pane": "I2",
    "shell-mode-starts-agent": "I3",
    "picker-unbound": "I4",
    "postai-agent-mode": "I5",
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


# ---------------------------------------------------------------- reading the window


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def marks(win, name):
    return {i: line for i, line in win.landmark_lines(name).items() if shown(line.get("box"))}


def controls(win, group=None):
    return [c for c in win.controls() if group is None or c.get("group") == group]


def mode(win):
    return (marks(win, "command-input").get(0) or {}).get("mode")


def chip(win):
    return [c.get("label") for c in controls(win, "agent-chip") if c.get("kind") == "chip"]


def inside(inner, outer):
    x, y, w, h = inner
    ox, oy, ow, oh = outer
    return x >= ox and y >= oy and x + w <= ox + ow and y + h <= oy + oh


def fake(win):
    return FakeLog(win.fake_log)


def log_empty(win):
    return not fake(win).lines()


def agent_segment(win):
    return next(
        (c for c in controls(win, "command-mode") if c.get("kind") == "segment" and c.get("label") == "Agent"), None
    )


def to_agent_mode(win):
    segment = agent_segment(win)
    if segment is None:
        raise Fail(f"no Agent segment in command-mode ({[c.get('label') for c in controls(win, 'command-mode')]})")
    win.click_box(segment["box"])
    win.away()
    if not wait_for(lambda: mode(win) == "agent", 2):
        raise Fail(f"2 s after a click on Agent the input's mode is {mode(win)!r}, want 'agent'")


def block_output(win, pane, command, output, seconds=3):
    """True once the pane holds a finished block running `command` with exit 0 and output exactly `output`."""

    def found():
        for block in blocks(win, pane):
            if block.get("command") == command and block.get("complete") and block.get("exit_code") == 0:
                text = (block.get("output") or "").replace("\r\n", "\n").replace("\r", "\n")
                return text.strip("\n") == output
        return False

    return wait_for(found, seconds, 0.2)


# ---------------------------------------------------------------- the checks


def i1(win):
    pane = win.pane_of(0)
    folder = win.cwd(pane)
    to_agent_mode(win)
    wrong = []
    if chip(win) != ["Fake ACP"]:
        wrong.append(f"the agent chip is {chip(win)}, want ['Fake ACP']")
    text = "Show how many panes need you"
    win.type(text)
    time.sleep(0.2)
    win.key("Return")
    log = fake(win)
    prompted = wait_for(lambda: log.prompts(), 5)
    news = log.received("session/new")
    if not news or news[0]["msg"]["params"].get("cwd") != folder:
        wrong.append(f"session/new {[n['msg'].get('params') for n in news]}, want cwd {folder!r}")
    if prompted != [text]:
        wrong.append(f"the prompts are {log.prompts()}, want [{text!r}]")
    if news and prompted and news[0]["t"] > log.received("session/prompt")[0]["t"]:
        wrong.append("session/prompt came before session/new")
    if len(win.panes()) != 1:
        wrong.append(f"the workspace has {len(win.panes())} panes, want 1")
    if not wait_for(lambda: marks(win, "agent-strip"), 3):
        wrong.append("the pane shows no agent-strip")
    check("I1", not wrong, "; ".join(wrong))


def i2(win):
    first = win.pane_of(0)
    to_agent_mode(win)
    text = "Find the slow test"
    win.type(text)
    time.sleep(0.2)
    win.key("alt+Return")
    wrong = []
    if not wait_for(lambda: len(win.panes()) == 2, 5):
        check("I2", False, f"5 s after Alt+Enter the workspace has {len(win.panes())} panes, want 2")
        return
    panes = win.landmark_lines("pane")
    left, right = (panes.get(0) or {}).get("box"), (panes.get(1) or {}).get("box")
    if not (shown(left) and shown(right)) or right[0] <= left[0]:
        wrong.append(f"pane landmarks {left} and {right}: the new pane is not right of the first")
    strips = wait_for(lambda: marks(win, "agent-strip"), 3) or {}
    if len(strips) != 1 or not (shown(right) and inside(next(iter(strips.values()))["box"], right)):
        wrong.append(f"agent-strips {strips}, want one inside the new pane {right}")
    if wait_for(lambda: fake(win).prompts(), 5) != [text]:
        wrong.append(f"the prompts are {fake(win).prompts()}, want [{text!r}]")
    to_shell(win, first, b"echo still-shell\r")
    if not block_output(win, first, "echo still-shell", "still-shell"):
        wrong.append("the first pane did not run `echo still-shell` as a shell")
    check("I2", not wrong, "; ".join(wrong))


def i3(win):
    pane = win.pane_of(0)
    wrong = []
    if mode(win) != "shell":
        wrong.append(f"the input starts in mode {mode(win)!r}, want 'shell'")
    win.type("echo ok")
    time.sleep(0.2)
    win.key("Return")
    if not block_output(win, pane, "echo ok", "ok"):
        wrong.append("no block `echo ok` with output 'ok' within 3 s")
    time.sleep(2)
    if not log_empty(win):
        wrong.append(f"the fake agent ran: {len(fake(win).lines())} log lines")
    check("I3", not wrong, "; ".join(wrong))


def i4(win):
    win.key("ctrl+shift+g")
    rows = wait_for(
        lambda: [
            c.get("label")
            for c in (win.screen("agent-picker") or {}).get("controls", [])
            if c.get("group") == "agent-picker-tools"
        ],
        2,
    )
    wrong = []
    if rows != TOOLS:
        check("I4", False, f"the picker lists {rows}, want {TOOLS}")
        return
    win.key("Return")
    if not wait_for(lambda: len(win.panes()) == 2, 5):
        wrong.append(f"Enter in the picker left {len(win.panes())} panes, want 2")
    right = (win.landmark_lines("pane").get(1) or {}).get("box")
    strips = wait_for(lambda: marks(win, "agent-strip"), 5) or {}
    if len(strips) != 1 or not (shown(right) and inside(next(iter(strips.values()))["box"], right)):
        wrong.append(f"agent-strips {strips}, want one inside the new pane {right}")
    if not wait_for(lambda: fake(win).received("session/new"), 5):
        wrong.append("the log holds no session/new")
    check("I4", not wrong, "; ".join(wrong))


def i5(win):
    pane = win.pane_of(0)
    wrong = []
    if agent_segment(win):
        wrong.append("the Agent segment is listed")
    if chip(win):
        wrong.append(f"an agent chip is listed: {chip(win)}")
    if mode(win) != "shell":
        wrong.append(f"the input's mode is {mode(win)!r}, want 'shell'")
    win.type("echo pa")
    time.sleep(0.2)
    win.key("Return")
    if not block_output(win, pane, "echo pa", "pa"):
        wrong.append("`echo pa` did not run in the shell")
    if mode(win) != "shell":
        wrong.append(f"after Enter the input's mode is {mode(win)!r}")
    win.key("ctrl+shift+g")
    time.sleep(1)
    if (win.screen("agent-picker") or {}).get("controls"):
        wrong.append("Ctrl+Shift+G opened the agent picker")
    if not log_empty(win):
        wrong.append(f"the fake agent ran: {len(fake(win).lines())} log lines")
    check("I5", not wrong, "; ".join(wrong))


CHECKS = {"I1": (i1, False), "I2": (i2, False), "I3": (i3, False), "I4": (i4, False), "I5": (i5, True)}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        step, post_ai = CHECKS[number]
        try:
            with AgentWindow(APP, scenario="echo-prompt", fault=FAULT, post_ai=post_ai, keep=KEEP) as win:
                step(win)
        except (Fail, OSError, ValueError, KeyError, TypeError, IndexError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
