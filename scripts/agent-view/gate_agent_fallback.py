#!/usr/bin/env python3
"""Gate for the agent view's terminal fallback: the strip over a pane that runs an agent tool without
`acp_command`, and the question bar that answers through the agent's permission hook (Marc, Y41 C and Y47 A).

Usage: gate_agent_fallback.py [--app PATH] [--hook "PROGRAM WORDS"] [--fault NAME] [--keep]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb at scale 1 in the side
tabs harness (scripts/side-tabs/side_window.py), one window, with a config.xml the gate writes: post_ai false and one
agent tool, "Probe agent", whose command is ~/bin/probe-agent, a copy of fallback_probe_agent.py and no
`acp_command`. The probe agent logs every byte it reads from its terminal (raw mode) and runs the permission hook the
gate asks for as its own child, with the pane's environment, as a real agent's hook runs; see its docstring.

The hook is `<hook> ask --pane P --text "Run cargo test?" --options yes,no --timeout T`, with <hook> from --hook,
else "<app> hook": the window's own binary, which already starts the session server and talks to it. P is the agent
pane's tab id as the owner API names it. The hook finds the session server as any program in the pane does (from
the pane's environment); the gate passes it no socket.

Record contract (to go into scripts/window-chrome/RECORD.md):
  landmark agent-strip     one per pane that shows a strip, index from 0 in the panes' reading order, written for
                           every such pane (not only the focused one), with "text" the agent tool's name; written
                           with box [0,0,0,0] when it goes
  landmark agent-question  index 0 while a question bar shows, with "text" the question; box [0,0,0,0] when none
  question controls        on the main-window screen, kind "button", group "agent-question", one per option in
                           the hook's order, label the option with its first letter upper-cased ("Yes", "No")
Hook contract: it prints one word and a newline on stdout and exits 0. A click on the option "yes" gives "allow",
on "no" "deny". No click before the timeout gives "ask" (leave the question to the agent's own menu), and so does
anything that stops the bar from answering (Post-AI mode, no server). It never prints "allow" without a click.

Expected results, fixed before the run (seconds are the longest wait):
  F1 strip        before any agent, the shell pane shows no agent-strip (2 s after the window draws). Ctrl+Shift+G
                  and Enter start Probe agent in a split to the right; once the probe agent runs, within 3 s there
                  is exactly one agent-strip, its "text" is "Probe agent", and its box lies inside the right pane's
                  pane landmark and not inside the left (shell) pane's.
  F2 question bar three hook calls, one at a time:
                  yes    --timeout 30: within 3 s the agent-question landmark shows with "text" "Run cargo test?" and
                         the question controls are exactly the buttons "Yes", "No"; after 3 s more the hook has not
                         answered; a click on Yes gives the hook's stdout "allow" within 3 s, exit 0, and the bar
                         goes within 2 s.
                  no     --timeout 30: the bar shows within 3 s; a click on No gives "deny" within 3 s, exit 0.
                  wait   --timeout 4, no click: the bar shows within 3 s; the hook answers "ask", exit 0, between
                         3.5 s and 6.5 s after it started, and the bar goes within 2 s.
  F3 no keys      the probe agent's terminal receives 0 bytes from the moment the first bar shows to 1 s after the
                  last hook answered: neither the bar showing nor a click types anything into the pane. Then, as
                  the control that the log works, one byte "z" sent to the pane (owner API input) reaches it
                  within 2 s.
  F4 Post-AI      Post-AI mode switched on in Settings (Ctrl+, then a click on the switch "AI features", on by
                  default, so the click turns AI off; Marc renamed the switch on 2026-11-29; then Escape): within 2 s no agent-strip shows; a hook call with --timeout 10 answers "ask", exit 0,
                  within 3 s of starting, and while it runs (sampled every 0.1 s) no agent-question landmark shows
                  and no question control is listed.
  F5 strip height the agent-strip is 40 logical px high, as the Blocks view's (B1) and the mockup's (its 40 px box
                  includes its 1 px bottom divider, box-sizing border-box): the landmark's box, the strip's outer box
                  with that divider, is exactly 40 device px high at scale 1, read in F1's window, and exactly 60 at
                  scale 1.5, read in a second window where Probe agent is started the same way (Ctrl+Shift+G, Enter;
                  3 s for the strip). Exactly, not +-1: record boxes are whole device px and 40 x 1.5 is whole, and
                  +-1 would let a 39 px strip pass at scale 1.

Prints one "PASS Fn name" or "FAIL Fn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go in BOLTTY_CONTROL_FAULT (a boltty-gpui built with the control-faults feature):
  strip-on-shell     the shell pane shows a strip too        -> F1 fails
  hook-default-allow the hook answers "allow" at its timeout -> F2 fails
  bar-types-key      the bar types the option's key into the pane's terminal when clicked -> F3 fails
  postai-hook-bar    the bar shows in Post-AI mode           -> F4 fails
  fallback-strip-39  the strip is drawn 39 logical px high   -> F5 fails
"""

import json
import os
import shlex
import shutil
import sys
import tempfile
import time
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "terminal-pane"))
from chrome_harness import Fail, RealWindow, until
from pane_api import to_shell
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
HOOK = shlex.split(arg("--hook", "")) or [str(APP), "hook"]
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
FAULTS = ("strip-on-shell", "hook-default-allow", "bar-types-key", "postai-hook-bar", "fallback-strip-39")

TOOL_NAME = "Probe agent"
QUESTION = "Run cargo test?"
PROBE = HERE / "fallback_probe_agent.py"
NAMES = {"F1": "strip", "F2": "question-bar", "F3": "no-keys", "F4": "post-ai", "F5": "strip-height"}
STRIP_HEIGHT = 40  # logical px, the mockup's strip (plan B1)


class ScaledWindow(SideWindow):
    """SideWindow at another scale: the same fixtures, and GPUI_X11_SCALE_FACTOR set to the scale."""

    def __init__(self, scale, work, app, fault=None, keep=False, config_file=None):
        self.extra_env = {"GPUI_X11_SCALE_FACTOR": f"{scale:g}"}
        self.config_file = config_file
        self.screen_size = None  # SideWindow._start reads it; the default screen is the window's size plus 200
        RealWindow.__init__(self, scale, work, app, {}, fault, keep)


def strip_height(win):
    """The one agent-strip's height in device px once it shows (3 s), or None."""
    found = wait_for(lambda: len(strips(win)) == 1 and strips(win), 3)
    return next(iter(found.values()))["box"][3] if found else None


def f5(heights, work):
    """heights: {scale: device px} measured so far; adds scale 1.5 from a window of its own."""
    try:
        win = ScaledWindow(1.5, work, APP, fault=FAULT, keep=KEEP, config_file=config_writer)
    except Fail as error:
        check("F5", False, f"the scale 1.5 window did not start: {error}")
        return
    try:
        until(lambda: win.screen("main-window"), "the window draws", 20)
        time.sleep(2)
        start_agent(win)
        heights[1.5] = strip_height(win)
    except Fail as error:
        heights.setdefault(1.5, None)
        check("F5", False, f"@1.5 {error}")
        return
    finally:
        try:
            Probe(win).quit()
        except OSError:
            pass
        win.close()
    wrong = [
        f"@{scale:g} {got} device px, want {STRIP_HEIGHT * scale:g}"
        for scale, got in sorted(heights.items())
        if got != STRIP_HEIGHT * scale
    ]
    check("F5", not wrong, "; ".join(wrong))


results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def wait_for(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


# ---------------------------------------------------------------- the window's record


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def strips(win):
    """{index: line} of every agent-strip landmark showing now."""
    return {i: line for i, line in win.landmark_lines("agent-strip").items() if shown(line.get("box"))}


def bar(win):
    """The agent-question landmark line while the bar shows, else None."""
    line = win.landmark_lines("agent-question").get(0)
    return line if line and shown(line.get("box")) else None


def question_controls(win):
    return [c for c in win.controls() if c.get("group") == "agent-question"]


def bar_state(win):
    line = bar(win)
    controls = question_controls(win)
    return (
        f"agent-question {'shows, text ' + repr(line.get('text')) if line else 'not shown'}; "
        f"controls {[(c.get('kind'), c.get('label')) for c in controls]}"
    )


def bar_ready(win):
    line = bar(win)
    labels = [(c.get("kind"), c.get("label")) for c in question_controls(win)]
    return bool(line) and line.get("text") == QUESTION and labels == [("button", "Yes"), ("button", "No")]


def inside(inner, outer):
    x, y, w, h = inner
    ox, oy, ow, oh = outer
    return x >= ox and y >= oy and x + w <= ox + ow and y + h <= oy + oh


# ---------------------------------------------------------------- the probe agent


class Probe:
    """The files the probe agent shares with the gate, in the window's HOME."""

    def __init__(self, win):
        self.home = win.work / "home"

    def ready(self):
        return (self.home / "probe-ready").exists()

    def got(self):
        path = self.home / "probe-got"
        return path.stat().st_size if path.exists() else 0

    def got_text(self):
        path = self.home / "probe-got"
        return path.read_bytes()[:80] if path.exists() else b""

    def ask(self, ident, pane, timeout, limit):
        argv = [*HOOK, "ask", "--pane", pane, "--text", QUESTION, "--options", "yes,no", "--timeout", str(timeout)]
        temporary = self.home / "probe-ask.json.tmp"
        temporary.write_text(json.dumps({"id": ident, "argv": argv, "limit": limit}), encoding="utf-8")
        temporary.rename(self.home / "probe-ask.json")

    def reply(self, ident):
        path = self.home / f"probe-reply-{ident}.json"
        return json.loads(path.read_text(encoding="utf-8")) if path.exists() else None

    def quit(self):
        (self.home / "probe-quit").write_text("", encoding="utf-8")


def answer_text(reply):
    if reply is None:
        return "no answer"
    if reply["killed"]:
        return f"no answer: killed after {reply['seconds']} s"
    stderr = reply["stderr"].strip().splitlines()
    return f"stdout {reply['stdout']!r}, exit {reply['code']} after {reply['seconds']} s" + (
        f", stderr {stderr[-1][:160]!r}" if stderr else ""
    )


def answered(reply, word):
    return reply is not None and not reply["killed"] and reply["stdout"] == word + "\n" and reply["code"] == 0


# ---------------------------------------------------------------- the checks


def start_agent(win):
    """Ctrl+Shift+G and Enter; returns (agent pane id, shell pane id) or raises Fail."""
    before = win.panes()
    win.key("ctrl+shift+g")
    if not wait_for(lambda: (win.screen("agent-picker") or {}).get("controls"), 3):
        raise Fail("Ctrl+Shift+G opened no agent-picker screen")
    win.key("Return")
    if not wait_for(lambda: len(win.panes()) == len(before) + 1, 10):
        raise Fail(f"Enter in the picker opened no pane (panes {win.panes()})")
    new = [pane for pane in win.panes() if pane not in before]
    probe = Probe(win)
    if not wait_for(probe.ready, 10):
        raise Fail("the probe agent did not start in the new pane within 10 s")
    return new[0], before[0]


def f1(win, agent_pane_started):
    """Part one (no strip on the lone shell pane) runs before the agent starts; part two after."""
    early = strips(win)
    try:
        agent_pane_started()
    except Fail as error:
        check("F1", False, str(error))
        raise
    if early:
        check("F1", False, f"before any agent the shell pane shows agent-strip {early}")
        return
    one = wait_for(lambda: len(strips(win)) == 1 and strips(win), 3)
    now = strips(win)
    if not one:
        check("F1", False, f"{len(now)} agent-strip landmarks show, want 1 ({now})")
        return
    line = next(iter(now.values()))
    panes = win.landmark_lines("pane")
    left, right = (panes.get(0) or {}).get("box"), (panes.get(1) or {}).get("box")
    wrong = []
    if line.get("text") != TOOL_NAME:
        wrong.append(f"text {line.get('text')!r}, want {TOOL_NAME!r}")
    if not (shown(left) and shown(right)):
        wrong.append(f"pane landmarks 0 and 1 are {left} and {right}")
    elif not inside(line["box"], right) or inside(line["box"], left):
        wrong.append(f"box {line['box']} is not inside the agent pane {right} alone (shell pane {left})")
    check("F1", not wrong, "; ".join(wrong))


def f2_f3(win, pane):
    probe = Probe(win)
    wrong, baseline, last_answer = [], None, None

    def show(ident, timeout, limit):
        nonlocal baseline
        probe.ask(ident, pane, timeout, limit)
        ready = wait_for(lambda: bar_ready(win) or probe.reply(ident), 3)
        if not bar_ready(win):
            wrong.append(f"{ident}: no bar within 3 s ({bar_state(win)}; hook {answer_text(probe.reply(ident))})")
            return False
        if baseline is None:
            baseline = probe.got()
        return bool(ready)

    def click(label):
        control = next((c for c in question_controls(win) if c.get("label") == label), None)
        win.click_box(control["box"])
        win.away()

    if show("yes", 30, 40):
        time.sleep(3)
        early = probe.reply("yes")
        if early is not None:
            wrong.append(f"yes: the hook answered before any click ({answer_text(early)})")
        else:
            click("Yes")
            reply = wait_for(lambda: probe.reply("yes"), 3)
            last_answer = time.monotonic()
            if not answered(reply, "allow"):
                wrong.append(f"yes: after the click on Yes, {answer_text(reply)}, want 'allow'")
            if not wait_for(lambda: not bar(win), 2):
                wrong.append(f"yes: the bar still shows 2 s after the answer ({bar_state(win)})")
    if show("no", 30, 40):
        click("No")
        reply = wait_for(lambda: probe.reply("no"), 3)
        last_answer = time.monotonic()
        if not answered(reply, "deny"):
            wrong.append(f"no: after the click on No, {answer_text(reply)}, want 'deny'")
        wait_for(lambda: not bar(win), 2)
    if show("wait", 4, 15):
        reply = wait_for(lambda: probe.reply("wait"), 8)
        last_answer = time.monotonic()
        if not answered(reply, "ask") or not 3.5 <= reply["seconds"] <= 6.5:
            wrong.append(f"wait: with no click, {answer_text(reply)}, want 'ask' after 3.5 to 6.5 s")
        if not wait_for(lambda: not bar(win), 2):
            wrong.append(f"wait: the bar still shows 2 s after the answer ({bar_state(win)})")
    check("F2", not wrong, "; ".join(wrong[:3]))

    if baseline is None or last_answer is None:
        check("F3", False, "no question bar showed, so nothing could be measured")
        return
    time.sleep(max(0.0, last_answer + 1 - time.monotonic()))
    grown = probe.got() - baseline
    if grown:
        check(
            "F3",
            False,
            f"the agent's terminal received {grown} bytes while the bar showed or was clicked ({probe.got_text()!r})",
        )
        return
    # The control: one byte sent to the pane must reach the log, or 0 bytes above proves nothing.
    after = probe.got()
    to_shell(win, pane, b"z")
    reached = wait_for(lambda: probe.got() == after + 1, 2)
    check("F3", bool(reached), f"a byte sent to the pane did not reach the probe's log ({probe.got() - after} bytes)")


def post_ai_on(win):
    win.key("ctrl+comma")
    switch = wait_for(
        lambda: next(
            (
                c
                for c in (win.screen("settings") or {}).get("controls", [])
                if c.get("kind") == "switch" and c.get("label") == "AI features"
            ),
            None,
        ),
        2,
    )
    if not switch:
        raise Fail("Ctrl+, showed no switch 'AI features' within 2 s")
    win.click_box(switch["box"])
    win.away()
    time.sleep(0.5)
    win.key("Escape")


def f4(win, pane):
    probe = Probe(win)
    try:
        post_ai_on(win)
    except Fail as error:
        check("F4", False, str(error))
        return
    wrong = []
    if not wait_for(lambda: not strips(win), 2):
        wrong.append(f"agent-strip still shows 2 s after Post-AI went on ({strips(win)})")
    probe.ask("post-ai", pane, 10, 15)
    seen = None
    deadline = time.monotonic() + 3
    while time.monotonic() < deadline and probe.reply("post-ai") is None:
        if seen is None and (bar(win) or question_controls(win)):
            seen = bar_state(win)
        time.sleep(0.1)
    reply = probe.reply("post-ai") or wait_for(lambda: probe.reply("post-ai"), 12)
    if seen:
        wrong.append(f"a question showed in Post-AI mode ({seen})")
    if not answered(reply, "ask") or reply["seconds"] > 3:
        wrong.append(f"the hook gave {answer_text(reply)}, want 'ask' within 3 s")
    check("F4", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- running it


def config_writer(folder):
    """config.xml for the window: post_ai false and the probe agent as the one agent tool."""
    home = folder / "home"
    (home / "bin").mkdir(parents=True, exist_ok=True)
    agent = home / "bin" / "probe-agent"
    shutil.copyfile(PROBE, agent)
    agent.chmod(0o755)
    config_dir = folder / "config" / "boltty"
    config_dir.mkdir(parents=True, exist_ok=True)
    path = config_dir / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <post_ai>false</post_ai>\n"
        "  <agents>\n"
        f"    <agent><name>{escape(TOOL_NAME)}</name><command>{escape(str(agent))}</command></agent>\n"
        "  </agents>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    work = Path(tempfile.mkdtemp(prefix="boltty-agent-fallback-"))
    try:
        try:
            win = SideWindow(work, APP, {}, fault=FAULT, keep=KEEP, config_file=config_writer)
        except Fail as error:
            for number in NAMES:
                check(number, False, f"the window did not start: {error}")
            return finish()
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(2)
            panes, heights = {}, {}

            def started():
                panes["agent"], panes["shell"] = start_agent(win)

            try:
                f1(win, started)
            except Fail as error:
                for number in ("F2", "F3", "F4", "F5"):
                    check(number, False, f"no agent pane to check: {error}")
                return finish()
            heights[1] = strip_height(win)
            for number, step in (("F2", lambda: f2_f3(win, panes["agent"])), ("F4", lambda: f4(win, panes["agent"]))):
                try:
                    step()
                except (Fail, KeyError, IndexError, TypeError) as error:
                    check(number, False, f"stopped: {error!r}")
                    if number == "F2" and "F3" not in results:
                        check("F3", False, f"stopped with F2: {error!r}")
        finally:
            try:
                Probe(win).quit()
            except OSError:
                pass
            win.close()
        if "F5" not in results:
            f5(heights, work)
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    return finish()


def finish():
    passed = all(results.get(number) for number in NAMES)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
