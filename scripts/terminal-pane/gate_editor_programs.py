#!/usr/bin/env python3
"""Gate for the Editor command input with programs that read their own input (M7) and Tab completion (M4).

Usage: gate_editor_programs.py [--app PATH] [--fault NAME] [--keep] [--only M4|M7]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness, one fresh window per check: fish in Editor input (the default), one pane, PATH=/usr/bin:/bin so the
commands on it are the same on every machine, and a fixed fish prompt ("m4> " or "m7> "). Everything is typed into
the window with xdotool as a person types; what happened is read from the session server (pane rows, the shell's
cursor row, command blocks; see pane_api.py).

The rules, from docs/terminal.md ("Command input") and docs/shortcuts.md, fixed before the run:

  M7. "The input steps aside, dimmed, and keys go straight to the program while a command runs ... It comes back at
  the shell's next prompt." So a program started from the input that reads its own input gets every key typed
  while it runs, and answers; once it ends, its block is a finished block like any other (the docs give each block
  a meta row above its command row, with the folder, start time and duration); at fish's next prompt the input
  takes keys again. The docs promise no blocks for the commands typed inside the program (a nested shell runs
  without Boltty's integration), so the gate asks for none.
    R1 answer   the program's input line typed with xdotool, then Enter: the pane's rows hold the echoed line
                directly followed by the program's answer, within 5 s.
    R2 block    after the program is left, within 5 s its block (the one whose command is the start command) is
                complete, exit code 0, with a command row (command_line not null) and a duration (duration_ms not
                null).
    R3 input    at fish's next prompt (cursor row "m7>"), `echo m7-back` typed leaves fish's cursor row unchanged
                0.5 s later (the input took the keys); Enter then gives one new block, command "echo m7-back",
                output "m7-back", exit 0, within 5 s.
  The programs, each started by typing its command into the input and Enter:
    M7a fish-bash     `bash` (it reads ~/.bashrc: prompt "$ "); line `echo $((6*7))m7`, answer row "42m7";
                      left with `exit`.
    M7b fish-python3  `python3 -q` (prompt ">>>"); line `1+1`, answer row "2"; left with `exit()`.
    M7c fish-cat      `cat`; line `m7-cat-line`, answer: the row "m7-cat-line" twice in a row (the terminal's
                      echo, then cat's copy); left with Ctrl+D.
  ssh is not checked: no ssh server runs here and `ssh localhost` would need one to reach a remote prompt; a
  refused connection ends at once and reads no input, so it proves nothing about keys.

  M4. "Tab completes the word at the caret: commands from PATH and bash builtins for the first word ... One match
  goes in at once; more open a list above the input." With PATH=/usr/bin:/bin the only command starting with
  "ech" is echo (also a builtin, the same name), so one match:
    M4 fish-tab   at fish's prompt (cursor row "m4>"), `ech` typed, then Tab, then `m4-ok` typed: fish's cursor
                  row is unchanged 0.5 s later, no completion-list screen with rows is open, and Enter gives one new
                  block, command "echo m4-ok", output "m4-ok", exit 0, within 5 s. (Without completion the line is
                  "echm4-ok": not found, exit 127.)

Prints one "PASS name" or "FAIL name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults (a
boltty built with the control-faults feature, see control_record.rs):
  --fault tab-completes-nothing  Tab in the command input completes nothing; M4 must fail.
  --fault program-keys-held      keys typed while a command runs stay in the command input; M7a to M7c must fail.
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
from pane_api import blocks, click_output, cursor_row_text, rows_of, wait_for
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

FISH = "/usr/bin/fish"
FIXED_PATH = "/usr/bin:/bin"
RUN_SECONDS = 5.0  # how long a command, an answer or a program's end may take
START_SECONDS = 10.0  # how long a program may take to show its prompt
SETTLE_SECONDS = 1.0
TYPED_SECONDS = 0.5  # how long after typing the shell's row is read

# name -> (start command, its prompt row or None, its input line, the rows its answer makes, how to leave it)
PROGRAMS = {
    "M7a": (
        "bash",
        "$",
        "echo $((6*7))m7",
        ["$ echo $((6*7))m7", "42m7"],
        ("type", "exit"),
    ),
    "M7b": ("python3 -q", ">>>", "1+1", [">>> 1+1", "2"], ("type", "exit()")),
    "M7c": (
        "cat",
        None,
        "m7-cat-line",
        ["m7-cat-line", "m7-cat-line"],
        ("key", "ctrl+d"),
    ),
}

NAMES = {
    "M4": "fish-tab",
    "M7a": "fish-bash",
    "M7b": "fish-python3",
    "M7c": "fish-cat",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def follows(rows, expected):
    """Whether `expected` stands in `rows` as consecutive rows."""
    width = len(expected)
    return any(rows[i : i + width] == expected for i in range(len(rows) - width + 1))


def typed_into_input(win, pane, text):
    """Types `text` (no Enter); None when the shell's cursor row stayed as it was, else (before, after)."""
    before = cursor_row_text(win, pane)
    win.type(text)
    time.sleep(TYPED_SECONDS)
    after = cursor_row_text(win, pane)
    return None if after == before else (before, after)


def run_line(win, pane):
    """Enter after a typed line; the blocks it made, once one finished or RUN_SECONDS passed."""
    count = len(blocks(win, pane))
    win.key("Return")
    wait_for(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]), RUN_SECONDS
    )
    time.sleep(0.3)
    return blocks(win, pane)[count:]


def one_block(new, command, output):
    """None when `new` is one finished block of `command` with `output` and exit 0, else why."""
    if len(new) != 1:
        return f"{len(new)} new blocks (expected 1: {[b.get('command') for b in new]})"
    block = new[0]
    got = (block.get("output") or "").strip()
    if (
        block.get("command") == command
        and block.get("complete") is True
        and block.get("exit_code") == 0
        and got == output
    ):
        return None
    return (
        f"the block should be {command!r}, exit 0, output {output!r} (observed {block.get('command')!r}, "
        f"complete {block.get('complete')}, exit {block.get('exit_code')}, output {got[-60:]!r})"
    )


# ---------------------------------------------------------------- M4


def tab_check(win):
    pane = win.pane_of(0)
    until(lambda: cursor_row_text(win, pane) == "m4>", "fish's prompt", 20)
    time.sleep(SETTLE_SECONDS)
    click_output(win, 0)
    problems = []
    leaked = [typed_into_input(win, pane, "ech")]
    win.key("Tab")
    time.sleep(TYPED_SECONDS)
    leaked.append(typed_into_input(win, pane, "m4-ok"))
    leaked = [change for change in leaked if change]
    if leaked:
        problems.append(
            f"typing changed fish's own cursor row {leaked}: keys reached the shell"
        )
    listed = win.screen("completion-list")
    if listed and listed.get("controls"):
        problems.append(
            f"a completion list opened ({[c.get('label') for c in listed['controls']]}), expected the one match "
            "to go in at once"
        )
    why = one_block(run_line(win, pane), "echo m4-ok", "m4-ok")
    if why:
        problems.append(f"after ech, Tab, m4-ok and Enter: {why}")
    check("M4", not problems, "; ".join(problems))


# ---------------------------------------------------------------- M7


def program_check(number):
    start, prompt, line, answer, (leave_kind, leave) = PROGRAMS[number]

    def run(win):
        pane = win.pane_of(0)
        until(lambda: cursor_row_text(win, pane) == "m7>", "fish's prompt", 20)
        time.sleep(SETTLE_SECONDS)
        click_output(win, 0)
        count = len(blocks(win, pane))
        win.type(start)
        win.key("Return")
        if not wait_for(lambda: len(blocks(win, pane)) > count, RUN_SECONDS):
            check(number, False, f"typing {start!r} and Enter started no block")
            return
        if prompt is not None and not wait_for(
            lambda: cursor_row_text(win, pane) == prompt, START_SECONDS
        ):
            check(
                number,
                False,
                f"{start!r} showed no prompt {prompt!r} (cursor row {cursor_row_text(win, pane)!r})",
            )
            return
        time.sleep(SETTLE_SECONDS)
        problems = []
        # R1: the program gets the keys and answers.
        win.type(line)
        win.key("Return")
        if not wait_for(lambda: follows(rows_of(win, pane), answer), RUN_SECONDS):
            tail = [row for row in rows_of(win, pane) if row][-4:]
            problems.append(
                f"R1: typing {line!r} and Enter should give the rows {answer} (last rows {tail})"
            )
        # Leave the program.
        if leave_kind == "type":
            win.type(leave)
            win.key("Return")
        else:
            win.key(leave)
        # R2: its block, finished.
        mine = lambda: next(
            (b for b in blocks(win, pane)[count:] if b.get("command") == start),
            None,
        )
        wait_for(lambda: (mine() or {}).get("complete") is True, RUN_SECONDS)
        block = mine()
        if block is None:
            problems.append(f"R2: no block with the command {start!r}")
        elif not (
            block.get("complete") is True
            and block.get("exit_code") == 0
            and block.get("command_line") is not None
            and block.get("duration_ms") is not None
        ):
            problems.append(
                f"R2: the {start!r} block should be complete, exit 0, with a command row and a duration "
                f"(observed complete {block.get('complete')}, exit {block.get('exit_code')}, "
                f"command_line {block.get('command_line')}, duration_ms {block.get('duration_ms')})"
            )
        # R3: the input is back at fish's next prompt.
        if not wait_for(lambda: cursor_row_text(win, pane) == "m7>", RUN_SECONDS):
            problems.append(
                f"R3: fish's prompt did not come back after leaving {start!r} "
                f"(cursor row {cursor_row_text(win, pane)!r})"
            )
        else:
            time.sleep(SETTLE_SECONDS)
            leaked = typed_into_input(win, pane, "echo m7-back")
            if leaked:
                problems.append(
                    f"R3: back at fish's prompt, typing changed fish's own cursor row {leaked}: the input did "
                    "not take the keys"
                )
            why = one_block(run_line(win, pane), "echo m7-back", "m7-back")
            if why:
                problems.append(f"R3: {why}")
        check(number, not problems, "; ".join(problems))

    return run


# ---------------------------------------------------------------- the windows


def config_writer(prompt):
    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        fish = work / "config/fish"
        fish.mkdir(parents=True, exist_ok=True)
        (fish / "config.fish").write_text(
            "set -g fish_greeting ''\n"
            f"function fish_prompt; printf '%s' '{prompt}'; end\n",
            encoding="utf-8",
        )
        path = work / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <command_input>editor</command_input>\n"
            "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def run_window(number, prompt, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-editor-programs-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={"SHELL": FISH, "PATH": FIXED_PATH},
                keep=KEEP,
                config_file=config_writer(prompt),
            )
        except Fail as error:
            check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            try:
                step(win)
            except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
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
    checks = [("M4", "m4> ", tab_check)] + [
        (number, "m7> ", program_check(number)) for number in PROGRAMS
    ]
    for number, prompt, step in checks:
        if not ONLY or number.startswith(ONLY):
            run_window(number, prompt, step)
    wanted = [n for n in NAMES if not ONLY or n.startswith(ONLY)]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
