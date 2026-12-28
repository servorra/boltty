#!/usr/bin/env python3
"""Gate for three daily-use blockers of the terminal pane: prompt junk after a width change, the first key after a
click lost to the shell, and keyboard scrollback.

Usage: gate_daily_use.py [--app PATH] [--fault NAME] [--keep] [--only B1|B2|B3]

Runs boltty (--app, an absolute path, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at
scale 1 in the side tabs harness. Every window starts with one pane (new_window_panes 1, restore_layout false) and
its own config.xml. Pane text, the rows the view shows, the cursor and the command blocks are read from the session
server's owner API (screen v4, list_blocks v1): `screen` gives the history and the rows visible at the current
scroll position, so "the view" below is what the pane shows, not the window's pixels.

The prompt P, the same text for fish and bash (bash ends it in "$ " instead of "> "), 90 characters: it fits the
pane at the start width (97 columns) and is wider than the pane in some steps below, so it has to wrap or be
shortened there:

  fish   gate-b1@prompt-host /gate/a/rather/long/prompt/path/that/keeps/going/on/for/a/while (b1)>
  bash   gate-b1@prompt-host /gate/a/rather/long/prompt/path/that/keeps/going/on/for/a/while (b1)$

W(text) is the text with every space and line break taken out, so a row break from reflow does not count.

B1 resize junk. One window per shell: fish in Editor input (fish prints its own prompt there), bash in Classic
input (in Editor input bash prints no prompt text at all, only marks). `echo b1-ready` is sent to the shell at the
start width. Then the pane's width is changed eight times, each step one of:
  window narrower (700 px wide), window back (1200 px), zoom in (Ctrl+= three times), zoom out (Ctrl+- three
  times), tools panel off (Ctrl+Shift+B), tools panel on (Ctrl+Shift+B), split right (Ctrl+Shift+D), split
  closed (Ctrl+Shift+W).
Each step must change the pane's column count within 3 s (else the step proved nothing and the check fails), and at
least one step must leave the pane narrower than P (else no drawing of the prompt had to change, and the check fails
for that reason).
Expected within 3 s after each step, W(pane text) holds W(P) + "echob1-ready" exactly once, followed directly by
"b1-ready" and then a rest R that is one drawing of the prompt:
  bash: R == W(P).
  fish: R == W(P), or R is a piece of W(P) with "…" before or after it (fish shortens a prompt wider than the
  pane), or a plain start or end piece of W(P). Any leftover copy or fragment of an earlier drawing makes R
  something else.
  B1a fish-width, B1b bash-width.

B2 first key. Editor input, a fresh window per shell with one pane and nothing run in it before: fish with the
prompt "b2> " (B2a to B2c), bash (B2d to B2f; in Editor input bash prints no prompt text). Q is `printf b2-before`
typed into the first pane's command input and run, then 3 s of rest: its output ends without a line break, so the
shell's next prompt follows on the same row, the situation in which the first key went to the shell. In each window,
in order:
  click-output   Q; a click in the pane's output area (upper quarter), then `pwd` typed.
  new-split      Q; Ctrl+Shift+D, then `pwd` typed into the new pane once its shell has started.
  click-between  a click in the first pane's output area, then `pwd` typed.
Expected for each: the shell's cursor row in every pane is the same 0.5 s after typing as just before it, so no
typed key reached a shell. After Enter, within 5 s the target pane has exactly one new command block, its command
exactly "pwd", complete with exit code 0, its output the pane's folder as the server reports it; no other pane has a
new block 1 s later.

B3 keyboard scrollback. bash, one pane, `seq 1 500` run through the owner API; a click in the pane's output area
first so the pane has the keyboard. ALL is the pane's rows read at the bottom (history then screen), TOTAL the
history's length, ROWS the screen's rows. Expected view after each key, within 2 s:
  start          ALL[TOTAL : TOTAL+ROWS]   (the bottom)
  Shift+PgUp     ALL[TOTAL-ROWS : TOTAL]   (one page up)
  Shift+PgUp     ALL[TOTAL-2*ROWS : TOTAL-ROWS]
  Shift+PgDn     ALL[TOTAL-ROWS : TOTAL]
  Shift+Home     ALL[0 : ROWS]             (the top)
  Shift+End      ALL[TOTAL : TOTAL+ROWS]
  Shift+PgUp, x  ALL[TOTAL : TOTAL+ROWS] with the typed x on its prompt row: typing returns to the bottom; the
                 rows compared are those above the cursor row. BackSpace then takes the x away again.
  B3a editor-scroll (Editor input), B3b classic-scroll (Classic input).

Prints one "PASS Bn name" or "FAIL Bn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs):
  --fault resize-junk         B1a must fail.
  --fault first-key-to-shell  B2a to B2f must fail.
  --fault scroll-keys-dead    B3a and B3b must fail.
"""

import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from pane_api import (
    all_rows,
    blocks,
    click_output,
    cols,
    cursor_row_text,
    pane_text,
    screen,
    to_shell,
    view,
    wait_for,
)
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

FISH = shutil.which("fish") or "/usr/bin/fish"
BASH = "/bin/bash"
PROMPT_BODY = "gate-b1@prompt-host /gate/a/rather/long/prompt/path/that/keeps/going/on/for/a/while (b1)"
FISH_PROMPT = PROMPT_BODY + "> "
BASH_PROMPT = PROMPT_BODY + "$ "
B2_FISH_PROMPT = "b2> "
# A command whose output ends without a line break, typed before each B2 situation: after it the shell's next
# prompt follows on the same row, which is when the first key went astray.
PRINTF_COMMAND = "printf b2-before"
QUIET_SECONDS = 3.0
ELLIPSIS = "…"
READY_COMMAND, READY_OUTPUT = "echo b1-ready", "b1-ready"
NARROW_WINDOW_PX = 700
WIDTH_SECONDS = 3.0  # how long a width change may take to reach the server and the shell's redraw to settle
VIEW_SECONDS = 2.0  # how long a scroll key may take to move the view
RUN_SECONDS = 5.0  # how long a typed command may take to finish
SETTLE_SECONDS = 1.0
SEQ_COMMAND, SEQ_LAST = "seq 1 500", "500"

NAMES = {
    "B1a": "fish-width",
    "B1b": "bash-width",
    "B2a": "fish-click-output",
    "B2b": "fish-new-split",
    "B2c": "fish-click-between",
    "B2d": "bash-click-output",
    "B2e": "bash-new-split",
    "B2f": "bash-click-between",
    "B3a": "editor-scroll",
    "B3b": "classic-scroll",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def squeeze(text):
    """W(text): the text without spaces and line breaks."""
    return "".join(text.split())


# ---------------------------------------------------------------- reading the server


def pane_ids(win):
    return win.panes()


def shell_ready(win, pane, marker):
    until(lambda: marker in pane_text(win, pane), f"the shell in {pane} prompts", 20)


# ---------------------------------------------------------------- B1


def one_drawing(rest, prompt, shortens):
    """Whether `rest` is a single drawing of the squeezed prompt (or, for fish, one shortened drawing of it)."""
    if rest == prompt:
        return True
    if not shortens or not rest:
        return False
    if rest.startswith(ELLIPSIS) or rest.endswith(ELLIPSIS):
        piece = rest.strip(ELLIPSIS)
        return ELLIPSIS not in piece and bool(piece) and piece in prompt
    return prompt.startswith(rest) or prompt.endswith(rest)


def junk_free(win, pane, prompt, shortens):
    """None when the pane's text holds the ready command once and one drawing of the prompt after it, else why."""
    text = squeeze(pane_text(win, pane))
    head = squeeze(prompt) + squeeze(READY_COMMAND)
    if text.count(head) != 1:
        return f"W(prompt)+'echob1-ready' stands {text.count(head)} times in the pane (expected once)"
    after = text.split(head, 1)[1]
    if not after.startswith(READY_OUTPUT):
        return f"the ready command is not followed by its output (after it: {after[:80]!r})"
    rest = after[len(READY_OUTPUT) :]
    if not one_drawing(rest, squeeze(prompt), shortens):
        return (
            f"after the output the pane holds {rest!r}, not one drawing of the prompt"
        )
    return None


WIDTH_STEPS = (
    (
        "window narrower",
        lambda win: win.x(
            "windowsize", "--sync", win.wid, str(NARROW_WINDOW_PX), str(win.ph)
        ),
    ),
    (
        "window back",
        lambda win: win.x("windowsize", "--sync", win.wid, str(win.pw), str(win.ph)),
    ),
    ("zoom in", lambda win: win.key("ctrl+equal", "ctrl+equal", "ctrl+equal")),
    ("zoom out", lambda win: win.key("ctrl+minus", "ctrl+minus", "ctrl+minus")),
    ("tools panel off", lambda win: win.key("ctrl+shift+b")),
    ("tools panel on", lambda win: win.key("ctrl+shift+b")),
    ("split right", lambda win: win.key("ctrl+shift+d")),
    ("split closed", lambda win: win.key("ctrl+shift+w")),
)


def width_check(number, win, prompt, shortens):
    pane = win.pane_of(0)
    shell_ready(win, pane, PROMPT_BODY.split()[0])
    click_output(win, 0)
    # Ctrl+U first: whatever an earlier check left on the shell's line, the ready command stands alone on it.
    win.send(0, "\x15" + READY_COMMAND + "\r")
    if not wait_for(
        lambda: junk_free(win, pane, prompt, shortens) is None, RUN_SECONDS
    ):
        check(
            number,
            False,
            f"at the start width: {junk_free(win, pane, prompt, shortens)}",
        )
        return
    narrowest = cols(win, pane)
    for name, step in WIDTH_STEPS:
        before = cols(win, pane)
        step(win)
        win.away()
        if not wait_for(lambda b=before: cols(win, pane) != b, WIDTH_SECONDS):
            check(
                number,
                False,
                f"step {name!r} did not change the pane's width ({before} columns)",
            )
            return
        narrowest = min(narrowest, cols(win, pane))
        time.sleep(SETTLE_SECONDS)
        if not wait_for(
            lambda: junk_free(win, pane, prompt, shortens) is None, WIDTH_SECONDS
        ):
            why = junk_free(win, pane, prompt, shortens)
            if why is not None:
                check(
                    number,
                    False,
                    f"after {name!r} ({before} -> {cols(win, pane)} columns): {why}",
                )
                return
    if narrowest >= len(prompt):
        check(
            number,
            False,
            f"no step made the pane narrower than the {len(prompt)}-character prompt (narrowest {narrowest} "
            "columns), so no drawing of it had to change",
        )
        return
    if len(pane_ids(win)) != 1:
        check(
            number,
            False,
            f"after the split was closed the tab has {len(pane_ids(win))} panes, not 1",
        )
        return
    check(number, True)


# ---------------------------------------------------------------- B2


def first_key(number, win, target, click_index):
    """Types `pwd` into `target` (after a click on pane landmark `click_index`, unless None) and checks it ran
    there once, from the command input, with nothing typed reaching any shell's own line."""
    panes = pane_ids(win)
    counts = {pane: len(blocks(win, pane)) for pane in panes}
    if click_index is not None:
        click_output(win, click_index)
    before = {pane: cursor_row_text(win, pane) for pane in panes}
    win.type("pwd")
    time.sleep(0.5)
    after = {pane: cursor_row_text(win, pane) for pane in panes}
    leaked = {
        pane: (before[pane], after[pane])
        for pane in panes
        if after[pane] != before[pane]
    }
    win.key("Return")
    wait_for(lambda: len(blocks(win, target)) > counts[target], RUN_SECONDS)
    time.sleep(SETTLE_SECONDS)
    problems = []
    if leaked:
        problems.append(
            f"typing changed the shell's own cursor row (before, after) {leaked}: typed keys reached the shell"
        )
    new = blocks(win, target)[counts[target] :]
    folder = win.cwd(target)
    if len(new) != 1:
        problems.append(
            f"pane {target} has {len(new)} new blocks (expected 1: {[b.get('command') for b in new]})"
        )
    else:
        block = new[0]
        output = (block.get("output") or "").strip()
        if not (
            block.get("command") == "pwd"
            and block.get("complete") is True
            and block.get("exit_code") == 0
            and folder
            and output == folder
        ):
            problems.append(
                f"the new block should be command 'pwd', complete, exit 0, output {folder!r} "
                f"(observed command {block.get('command')!r}, complete {block.get('complete')}, "
                f"exit {block.get('exit_code')}, output {output[-60:]!r})"
            )
    for pane in panes:
        if pane != target and len(blocks(win, pane)) != counts[pane]:
            problems.append(
                f"pane {pane}, which should not have the keyboard, got a new block"
            )
    check(number, not problems, "; ".join(problems))


def quiet_command(win, pane):
    """Types PRINTF_COMMAND into the pane's command input and waits for it to finish; then Ctrl+U goes straight to
    the shell, so whatever reached its line on the way (the bug under test) is gone before the check."""
    count = len(blocks(win, pane))
    win.type(PRINTF_COMMAND)
    win.key("Return")
    wait_for(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]), RUN_SECONDS
    )
    to_shell(win, pane, b"\x15")
    time.sleep(QUIET_SECONDS)
    win.away()


def first_key_checks(numbers, prompt_row):
    """The three B2 situations in a fresh window, as checks `numbers`."""
    click_first, new_split, click_between = numbers

    def run(win):
        first = win.pane_of(0)
        until(lambda: cursor_row_text(win, first) == prompt_row, "the first prompt", 20)
        time.sleep(SETTLE_SECONDS)
        click_output(win, 0)
        quiet_command(win, first)
        first_key(click_first, win, first, 0)
        quiet_command(win, first)
        before = set(pane_ids(win))
        win.key("ctrl+shift+d")
        try:
            until(lambda: len(pane_ids(win)) == len(before) + 1, "the split opens", 10)
        except Fail:
            check(new_split, False, "Ctrl+Shift+D opened no second pane")
            check(click_between, False, "no second pane to click away from")
            return
        (second,) = set(pane_ids(win)) - before
        until(
            lambda: win.cwd(second) and cursor_row_text(win, second) == prompt_row,
            "the new pane's shell prompts",
            20,
        )
        time.sleep(SETTLE_SECONDS)
        win.away()
        first_key(new_split, win, second, None)
        first_key(click_between, win, first, 0)

    return run


# ---------------------------------------------------------------- B3


def scroll_check(number, win):
    pane = win.pane_of(0)
    count = len(blocks(win, pane))
    win.send(0, SEQ_COMMAND + "\r")
    until(
        lambda: any(
            b.get("command") == SEQ_COMMAND and b.get("complete")
            for b in blocks(win, pane)[count:]
        ),
        "seq finishes",
        20,
    )
    time.sleep(SETTLE_SECONDS)
    click_output(win, 0)
    history, total, bottom, rows, _ = all_rows(win, pane)
    everything = history + bottom
    if total < 2 * rows:
        check(
            number,
            False,
            f"the history holds {total} rows, fewer than two pages of {rows}",
        )
        return
    pages = (
        ("start", None, everything[total : total + rows]),
        ("Shift+PgUp", "shift+Prior", everything[total - rows : total]),
        (
            "Shift+PgUp again",
            "shift+Prior",
            everything[total - 2 * rows : total - rows],
        ),
        ("Shift+PgDn", "shift+Next", everything[total - rows : total]),
        ("Shift+Home", "shift+Home", everything[0:rows]),
        ("Shift+End", "shift+End", everything[total : total + rows]),
    )
    for name, key, expected in pages:
        if key:
            win.key(key)
        if not wait_for(lambda e=expected: view(win, pane) == e, VIEW_SECONDS):
            shown = view(win, pane)
            check(
                number,
                False,
                f"after {name} the view should show rows from {expected[0]!r} to {expected[-1]!r}, "
                f"it shows {shown[0]!r} to {shown[-1]!r}",
            )
            return
    win.key("shift+Prior")
    time.sleep(0.5)
    win.type("x")
    cursor = screen(win, pane)["cursor"][0]
    back = wait_for(
        lambda: view(win, pane)[:cursor] == everything[total : total + cursor],
        VIEW_SECONDS,
    )
    shown = view(win, pane)
    win.key("BackSpace")
    # Ctrl+U straight to the shell: its line is empty whichever way the x went, so the next check starts clean.
    win.send(0, "\x15")
    time.sleep(0.3)
    check(
        number,
        back,
        f"typing x after Shift+PgUp should return to the bottom (first row {everything[total]!r}), "
        f"the view's first row is {shown[0]!r}",
    )


# ---------------------------------------------------------------- the windows


def config_writer(command_input, shell, prompt):
    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        fish = work / "config/fish"
        fish.mkdir(parents=True, exist_ok=True)
        (fish / "config.fish").write_text(
            "set -g fish_greeting ''\n"
            f"function fish_prompt; printf '%s' '{prompt}'; end\n",
            encoding="utf-8",
        )
        if shell == BASH:
            with (work / "home/.bashrc").open("a", encoding="utf-8") as rc:
                rc.write(f"PS1='{prompt}'\n")
        path = work / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <tools_panel>on</tools_panel>\n"
            f"  <command_input>{command_input}</command_input>\n"
            "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def run_window(command_input, shell, prompt, steps):
    """One window; `steps` is a list of (numbers, function of the window), run in order."""
    numbers = [n for group, _ in steps for n in group]
    work = Path(tempfile.mkdtemp(prefix="boltty-daily-use-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={"SHELL": shell},
                keep=KEEP,
                config_file=config_writer(command_input, shell, prompt),
            )
        except Fail as error:
            for number in numbers:
                check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            for group, step in steps:
                try:
                    step(win)
                except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
                    for number in group:
                        if number not in results:
                            check(number, False, f"stopped: {error!r}")
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    if unknown := [ONLY] if ONLY and not any(number.startswith(ONLY) for number in NAMES) else []:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    windows = (
        (
            "B1",
            "editor",
            FISH,
            FISH_PROMPT,
            [(("B1a",), lambda w: width_check("B1a", w, FISH_PROMPT, True))],
        ),
        (
            "B3B1",
            "classic",
            BASH,
            BASH_PROMPT,
            [
                (("B3b",), lambda w: scroll_check("B3b", w)),
                (("B1b",), lambda w: width_check("B1b", w, BASH_PROMPT, False)),
            ],
        ),
        (
            "B3",
            "editor",
            BASH,
            BASH_PROMPT,
            [(("B3a",), lambda w: scroll_check("B3a", w))],
        ),
        (
            "B2 fish",
            "editor",
            FISH,
            B2_FISH_PROMPT,
            [
                (
                    ("B2a", "B2b", "B2c"),
                    first_key_checks(("B2a", "B2b", "B2c"), B2_FISH_PROMPT.strip()),
                )
            ],
        ),
        (
            "B2 bash",
            "editor",
            BASH,
            BASH_PROMPT,
            [(("B2d", "B2e", "B2f"), first_key_checks(("B2d", "B2e", "B2f"), ""))],
        ),
    )
    for _, command_input, shell, prompt, steps in windows:
        if ONLY:
            steps = [
                (group, step)
                for group, step in steps
                if any(n.startswith(ONLY) for n in group)
            ]
        if steps:
            run_window(command_input, shell, prompt, steps)
    wanted = [n for n in NAMES if not ONLY or n.startswith(ONLY)]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
