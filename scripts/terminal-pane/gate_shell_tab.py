#!/usr/bin/env python3
"""Gate for Tab in the Editor command input asking the shell for its completions (Marc, Y29 A).

Usage: gate_shell_tab.py [--app PATH] [--fault NAME] [--keep] [--only T1|T2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness, one fresh window per check: Editor input, one pane, PATH=/usr/bin:/bin. fish runs with the prompt
"t> " and no greeting; bash's ~/.bashrc loads bash-completion (/usr/share/bash-completion/bash_completion), as a
user who wants it does (Boltty starts bash with --init-file, which skips /etc/bash.bashrc). Everything is typed with
xdotool into the input; results come from the session server (pane_api.py).

The rule: Tab completes the word at the caret with the shell's own completions, as the shell's prompt would; one
match goes in at once, more open the list, and Enter takes the highlighted item and runs the line (docs/terminal.md,
"Command input"). On this machine both shells complete `ls --col` to the two matches "--color" and "--color=", in
that order, so `ls --col`, Tab, Enter runs exactly `ls --color` whether the input puts in the common start or takes
the list's first row.

Every check: the shell's own cursor row is the same after the typing (keys stayed in the input), and Enter gives
one new finished block with the expected command, output and exit code, within 5 s.

  T1 fish-option     fish: `ls --col`, Tab, Enter: command "ls --color", exit 0.
  T2 bash-option     bash: the same.
  T3 fish-custom     fish with `complete -c gatecmd -f -a "alpha-choice beta-choice"` and a function gatecmd that
                     echoes "ran $argv": `gatecmd al`, Tab, Enter: command "gatecmd alpha-choice", output
                     "ran alpha-choice", exit 0.
  T4 fish-own        what Boltty completed before keeps working, in fish: `ech`, Tab, `t4-ok`, Enter gives
                     "echo t4-ok" (output "t4-ok"); `cat t4-uni`, Tab, Enter gives "cat t4-unique-file.txt" (output
                     "t4-file-content", a file in the shell's starting folder); after `cd ~/alpha` (a repository on branch side-gate),
                     `git switch side-g`, Tab, Enter gives "git switch side-gate", exit 0.
  T5 bash-own        the same three in bash.

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs):
  --fault shell-completion-off   Tab uses only Boltty's own completer: T1, T2 and T3 must fail.
  --fault tab-completes-nothing  Tab completes nothing: T4 and T5 must fail.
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
from pane_api import blocks, click_output, cursor_row_text, wait_for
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

FISH, BASH = "/usr/bin/fish", "/bin/bash"
FIXED_PATH = "/usr/bin:/bin"
FISH_PROMPT = "t> "
BASH_COMPLETION = "/usr/share/bash-completion/bash_completion"
RUN_SECONDS = 5.0
COMPLETE_SECONDS = 1.5  # how long Tab may take, the shell being asked
SETTLE_SECONDS = 1.0

NAMES = {
    "T1": "fish-option",
    "T2": "bash-option",
    "T3": "fish-custom",
    "T4": "fish-own",
    "T5": "bash-own",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def prompt_row(shell):
    return FISH_PROMPT.strip() if shell == FISH else ""


def ready(win, shell):
    pane = win.pane_of(0)
    until(
        lambda: cursor_row_text(win, pane) == prompt_row(shell),
        "the shell's prompt",
        20,
    )
    time.sleep(SETTLE_SECONDS)
    click_output(win, 0)
    return pane


def attempt(win, pane, shell, parts, command, output=None):
    """Types `parts` (strings typed, "<Tab>" pressed), then Enter; None when the shell's row stayed as it was and
    one new finished block ran `command` with exit 0 (and `output`, when given), else why."""
    count = len(blocks(win, pane))
    until(
        lambda: cursor_row_text(win, pane) == prompt_row(shell),
        "the shell's prompt",
        10,
    )
    before = cursor_row_text(win, pane)
    for part in parts:
        if part == "<Tab>":
            win.key("Tab")
            time.sleep(COMPLETE_SECONDS)
        else:
            win.type(part)
            time.sleep(0.3)
    after = cursor_row_text(win, pane)
    win.key("Return")
    wait_for(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]), RUN_SECONDS
    )
    time.sleep(0.3)
    new = blocks(win, pane)[count:]
    typed = "".join("⇥" if p == "<Tab>" else p for p in parts)
    if after != before:
        return (
            f"{typed!r}: typing changed the shell's own row ({before!r} -> {after!r})"
        )
    if len(new) != 1:
        return f"{typed!r}: {len(new)} new blocks {[b.get('command') for b in new]} (expected one: {command!r})"
    block = new[0]
    got = (block.get("output") or "").strip()
    if (
        block.get("command") == command
        and block.get("complete") is True
        and block.get("exit_code") == 0
        and (output is None or got == output)
    ):
        return None
    return (
        f"{typed!r} then Enter should run {command!r}, exit 0"
        + (f", output {output!r}" if output is not None else "")
        + f" (observed {block.get('command')!r}, exit {block.get('exit_code')}, output {got[-50:]!r})"
    )


# ---------------------------------------------------------------- the checks


def option(number, shell):
    def run(win):
        pane = ready(win, shell)
        why = attempt(win, pane, shell, ["ls --col", "<Tab>"], "ls --color")
        check(number, why is None, why or "")

    return run


def custom(win):
    pane = ready(win, FISH)
    why = attempt(
        win,
        pane,
        FISH,
        ["gatecmd al", "<Tab>"],
        "gatecmd alpha-choice",
        "ran alpha-choice",
    )
    check("T3", why is None, why or "")


def own(number, shell):
    def run(win):
        pane = ready(win, shell)
        problems = [
            attempt(win, pane, shell, ["ech", "<Tab>", "t4-ok"], "echo t4-ok", "t4-ok"),
            attempt(
                win,
                pane,
                shell,
                ["cat t4-uni", "<Tab>"],
                "cat t4-unique-file.txt",
                "t4-file-content",
            ),
        ]
        problems.append(attempt(win, pane, shell, ["cd ~/alpha"], "cd ~/alpha"))
        problems.append(
            attempt(
                win, pane, shell, ["git switch side-g", "<Tab>"], "git switch side-gate"
            )
        )
        problems = [p for p in problems if p]
        check(number, not problems, "; ".join(problems))

    return run


# ---------------------------------------------------------------- the windows


def config_writer(shell):
    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        home = work / "home"
        # bash starts in ~/HIH (the harness's .bashrc), fish in HOME: the file is in both.
        for folder in (home, home / "HIH"):
            (folder / "t4-unique-file.txt").write_text("t4-file-content\n", encoding="utf-8")
        fish = work / "config/fish"
        fish.mkdir(parents=True, exist_ok=True)
        (fish / "config.fish").write_text(
            "set -g fish_greeting ''\n"
            f"function fish_prompt; printf '%s' '{FISH_PROMPT}'; end\n"
            "function gatecmd; echo ran $argv; end\n"
            "complete -c gatecmd -f -a 'alpha-choice beta-choice'\n",
            encoding="utf-8",
        )
        with (home / ".bashrc").open("a", encoding="utf-8") as rc:
            rc.write(f"[[ -r {BASH_COMPLETION} ]] && . {BASH_COMPLETION}\n")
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


def run_window(number, shell, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-shell-tab-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={"SHELL": shell, "PATH": FIXED_PATH},
                keep=KEEP,
                config_file=config_writer(shell),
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
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    checks = (
        ("T1", FISH, option("T1", FISH)),
        ("T2", BASH, option("T2", BASH)),
        ("T3", FISH, custom),
        ("T4", FISH, own("T4", FISH)),
        ("T5", BASH, own("T5", BASH)),
    )
    for number, shell, step in checks:
        if not ONLY or number == ONLY:
            run_window(number, shell, step)
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
