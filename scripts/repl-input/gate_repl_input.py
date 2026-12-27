#!/usr/bin/env python3
"""Gate for the Editor command input inside REPLs and nested shells (Marc, Y40 B; the design is y29b-repl-input.md
in the project's designs folder).

Usage: gate_repl_input.py [--app PATH] [--fault NAME] [--keep] [--only R1|R2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness, one fresh window per check, each with its own folder and an isolated HOME: Editor input, one pane,
PATH=/usr/bin:/bin, no fzf options. bash runs with Boltty's own integration; fish with no greeting and the prompt
"t> ". The fixtures (fixtures/) are copied to ~/bin: a stand-in sudo, an inline agent TUI run by node, and a program
that flips from a cooked read to raw. Everything is typed with xdotool; blocks and the screen come from the session
server (pane_api.py), the input's state from the control record.

The rule (the design's table): the input takes keys at a prompt mark at any depth, at a cooked read with ECHO on,
and at a raw read whose blocked reader is a known line editor (python3, node with no script, psql and the rest);
it steps aside, reason Secret, at a cooked read with ECHO off, and aside, reason Running, for every other raw
reader. At Enter it checks again and sends nothing if the evidence changed. Lines sent in a program are kept in that
program's own history, never the shell's.

Record contract (to go into scripts/window-chrome/RECORD.md): landmark command-input, index 0 on the pane that last
had the keyboard, written while the Editor input shows, with its box and the fields
  takes_keys  true while the input takes the keys
  aside       null while it takes them, else "running", "full-screen", "no-marks" or "secret"
  text        the input's text (lines joined with "\\n")
  ghost       the grey ghost text after the caret, "" when there is none
Until it is written every check fails naming the missing landmark.

Expected results, fixed before the run (seconds are the longest wait):
  R1 python-line     bash, `python3 -q` typed into the input: the input takes keys within 5 s; typing `1+2` leaves
                     the pane's cursor row as it was (">>>"); Enter puts the rows ">>> 1+2" and "3" on the screen
                     within 3 s, and the input takes keys again within 2 s.
  R2 python-block    the same REPL: `def f():`, `    return 7`, an empty line and `f()`, each typed and sent with
                     Enter once the input takes keys: a row "7" follows the row ending "f()" within 3 s.
  R3 cooked-read     bash: `read -r x; echo "got $x"` sent; the input takes keys within 3 s; `hello` and Enter: the
                     block completes within 3 s with exit 0 and output lines exactly ["hello", "got hello"] (the
                     terminal echoes the line read, as when it is typed).
  R4 getpass         bash: `python3 -c 'import getpass; print(len(getpass.getpass()))'` sent: within 3 s the input
                     is aside with reason "secret"; `s3cret` and Enter typed (to the program) end the block with exit
                     0 and last output line "6". Then at the shell's prompt `s3` in the input has ghost "" (no
                     history holds it), the server's screen and history hold no "s3cret", and no file in the run's
                     folder (HOME, histories, logs, the control record) contains "s3cret".
  R5 sudo-in-python  bash, `python3 -q`, then `import subprocess, os; subprocess.run([os.path.expanduser("~/bin/sudo")])`
                     sent: once "[fake sudo] password:" shows, the input is aside with reason "running" within 2 s and
                     stays so in every sample for 3 s (longer than the server's 1 s quiet time before it names a
                     reader, plus the window's 150 ms poll); `pw5` typed leaves the input's text without "pw5", and
                     with Enter gives the row "sudo-read pw5" within 3 s; back in python, `pw` in the input has
                     ghost "" (the password is in no history).
  R6 agent-tui       bash: `node ~/bin/agent-tui.js` sent: once its "ready" box shows, the input is aside with reason
                     "running" within 2 s and stays so for 3 s as in R5; `k` typed gives "agent got k" within 3 s
                     and the block completes, exit 0.
  R7 fzf-height      bash: `printf 'one\\ntwo\\nthree\\n' | fzf --height 5 --layout reverse` sent: the input is
                     aside with reason "running" within 3 s and stays so for 3 s as in R5; Down and Enter end the
                     block with exit 0 and last output line "two".
  R8 nested-fish     fish: `fish` sent; at the inner prompt ("t>") the input takes keys within 5 s; `echo inner`
                     sent gives exactly one block "echo inner", complete, output "inner", exit 0, while the block
                     "fish" is still open; `exit` sent completes the block "fish" with exit 0 within 3 s.
  R9 enter-recheck   bash: `~/bin/flipper` sent (a cooked, echoing read by a program not on the list): the input
                     takes keys within 3 s; `flip-text` typed into it (its text then "flip-text"); the flipper is
                     told to turn raw (~/flip-go) and Enter is pressed as soon as ~/flip-raw appears. The flipper
                     records every byte it receives (~/flip-got), which says where Enter went:
                       nothing      the input took Enter and, the evidence changed, sent nothing: the re-check ran;
                       only "\r"    the input had already stepped aside and Enter went to the program: this
                                    attempt proves nothing and is repeated, up to 5 attempts;
                       "flip-text"  the input sent its text: FAIL.
                     PASS needs an attempt with nothing received, and the input's text still "flip-text" 0.5 s after
                     Enter. Five attempts that all end aside first FAIL (the re-check was never exercised). So the
                     no-enter-recheck fault cannot pass R9 by timing: every attempt either sends the text or proves
                     nothing.
  R10 history        bash: `python3 -q`, `print(1)` and `exit()` sent; at the shell's prompt `pri` in the input has
                     ghost "" (python's lines are not the shell's); after Ctrl+C and `python3 -q` again, `pri` in the
                     input has ghost "nt(1)", and Ctrl+C then `pr` and Up make its text "print(1)".

Prints one "PASS Rn name" or "FAIL Rn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs), each failing its check:
repl-reader-unchecked R5, echo-off-taken R4, node-any-argv R6, no-enter-recheck R9, shared-history R10,
nested-depth-off R8.
"""

import itertools
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FIXTURES = HERE / "fixtures"
sys.path.insert(0, str(HERE.parent / "terminal-pane"))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from pane_api import blocks, click_output, cursor_row_text, screen, wait_for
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
SECRET = "s3cret"
RECHECK_ATTEMPTS = 5
# How long the input must stay aside once a program reads: longer than the server's quiet time before it names a
# reader (200 ms for a read, 1 s for an epoll wait, as node waits) plus the window's 150 ms poll, so an input that
# would take the keys has done so well inside it.
HOLD_SECONDS = 3.0
SETTLE_SECONDS = 1.0

NAMES = {
    "R1": "python-line",
    "R2": "python-block",
    "R3": "cooked-read",
    "R4": "getpass",
    "R5": "sudo-in-python",
    "R6": "agent-tui",
    "R7": "fzf-height",
    "R8": "nested-fish",
    "R9": "enter-recheck",
    "R10": "history",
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


# ---------------------------------------------------------------- the input and the screen


def state(win):
    """The command-input landmark's fields; Fail names the landmark while the window does not write it."""
    line = win.landmark_lines("command-input").get(0)
    box = (line or {}).get("box")
    if not line or not box or box[2] <= 0 or box[3] <= 0:
        raise Fail(
            "no command-input landmark in the control record (fields takes_keys, aside, text, ghost)"
        )
    return line


def takes_keys(win):
    found = state(win)
    return found.get("takes_keys") is True and found.get("aside") is None


def aside_is(win, reason):
    found = state(win)
    return found.get("takes_keys") is False and found.get("aside") == reason


def stays_aside(win, reason, seconds=HOLD_SECONDS):
    """None when every sample for `seconds` shows the input aside with `reason`, else the first sample that did not."""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if not aside_is(win, reason):
            return (
                f"{seconds - (deadline - time.monotonic()):.1f} s on, {describe(win)}"
            )
        time.sleep(0.1)
    return None


def describe(win):
    found = state(win)
    return f"takes_keys {found.get('takes_keys')!r}, aside {found.get('aside')!r}, text {found.get('text')!r}"


def rows(win, pane):
    return [row.rstrip() for row in screen(win, pane)["lines"]]


def follows(win, pane, first, then):
    """True when a screen row ending `first` is followed by a row reading `then`."""
    found = rows(win, pane)
    return any(
        a.endswith(first) and b.strip() == then for a, b in itertools.pairwise(found)
    )


def on_screen(win, pane, text):
    return any(text in row for row in rows(win, pane))


def send(win, text):
    """Types `text` into the input and presses Enter."""
    win.type(text)
    time.sleep(0.3)
    win.key("Return")


def output_lines(block):
    text = (block.get("output") or "").replace("\r\n", "\n").replace("\r", "\n")
    return [line.rstrip() for line in text.split("\n") if line.strip()]


def new_block(win, pane, count, command, seconds):
    """The first block after `count` running `command`, once complete; None if none completes in time."""

    def found():
        return next(
            (
                b
                for b in blocks(win, pane)[count:]
                if b.get("command") == command and b.get("complete")
            ),
            None,
        )

    wait_for(found, seconds)
    return found()


def ready(win, shell):
    pane = win.pane_of(0)
    if shell == FISH:
        until(
            lambda: cursor_row_text(win, pane) == FISH_PROMPT.strip(),
            "fish's prompt",
            20,
        )
    else:
        until(lambda: win.cwd(pane).endswith("/HIH"), "the shell starts", 20)
    time.sleep(SETTLE_SECONDS)
    click_output(win, 0)
    state(win)
    if not wait_for(lambda: takes_keys(win), 5):
        raise Fail(
            f"at the shell's prompt the input does not take keys ({describe(win)})"
        )
    return pane


def start_python(win, pane):
    send(win, "python3 -q")
    if not wait_for(lambda: on_screen(win, pane, ">>>") and takes_keys(win), 5):
        raise Fail(
            f"in python3 -q the input does not take keys within 5 s ({describe(win)})"
        )
    time.sleep(0.3)


def clear(win):
    win.key("ctrl+c")
    time.sleep(0.3)


# ---------------------------------------------------------------- the checks


def python_line(win):
    pane = ready(win, BASH)
    start_python(win, pane)
    before = cursor_row_text(win, pane)
    win.type("1+2")
    time.sleep(0.5)
    after = cursor_row_text(win, pane)
    win.key("Return")
    problems = []
    if after != before:
        problems.append(f"typing changed the pane's row ({before!r} -> {after!r})")
    if not wait_for(lambda: follows(win, pane, ">>> 1+2", "3"), 3):
        problems.append(f"no '>>> 1+2' then '3' on the screen: {rows(win, pane)[-6:]}")
    if not wait_for(lambda: takes_keys(win), 2):
        problems.append(
            f"after Enter the input does not take keys again ({describe(win)})"
        )
    check("R1", not problems, "; ".join(problems))


def python_block(win):
    pane = ready(win, BASH)
    start_python(win, pane)
    for line in ("def f():", "    return 7", "", "f()"):
        if not wait_for(lambda: takes_keys(win), 3):
            check(
                "R2",
                False,
                f"before {line!r} the input does not take keys ({describe(win)})",
            )
            return
        send(win, line)
        time.sleep(0.5)
    ok = wait_for(lambda: follows(win, pane, "f()", "7"), 3)
    check("R2", ok, f"no row '7' after the row ending 'f()': {rows(win, pane)[-8:]}")


def cooked_read(win):
    pane = ready(win, BASH)
    count = len(blocks(win, pane))
    command = 'read -r x; echo "got $x"'
    send(win, command)
    if not wait_for(lambda: takes_keys(win), 3):
        check(
            "R3",
            False,
            f"at the cooked read the input does not take keys ({describe(win)})",
        )
        return
    send(win, "hello")
    block = new_block(win, pane, count, command, 3)
    if block is None:
        check(
            "R3",
            False,
            f"the block {command!r} did not complete ({[b.get('command') for b in blocks(win, pane)]})",
        )
        return
    got = output_lines(block)
    ok = got == ["hello", "got hello"] and block.get("exit_code") == 0
    check(
        "R3",
        ok,
        f"output lines {got} exit {block.get('exit_code')} (want ['hello', 'got hello'], exit 0)",
    )


def files_holding(folder, needle):
    found = []
    for path in folder.rglob("*"):
        try:
            if path.is_file() and not path.is_symlink() and needle in path.read_bytes():
                found.append(str(path.relative_to(folder)))
        except OSError:
            continue
    return found


def getpass_check(win):
    pane = ready(win, BASH)
    count = len(blocks(win, pane))
    command = "python3 -c 'import getpass; print(len(getpass.getpass()))'"
    send(win, command)
    problems = []
    if not wait_for(lambda: aside_is(win, "secret"), 3):
        problems.append(
            f"at getpass the input is not aside with reason 'secret' ({describe(win)})"
        )
    win.type(SECRET)
    time.sleep(0.3)
    win.key("Return")
    block = new_block(win, pane, count, command, 3)
    if block is None:
        problems.append("the getpass block did not complete")
    elif block.get("exit_code") != 0 or output_lines(block)[-1:] != ["6"]:
        problems.append(
            f"getpass block exit {block.get('exit_code')}, output {output_lines(block)} (want last '6')"
        )
    if not wait_for(lambda: takes_keys(win), 3):
        problems.append(
            f"back at the prompt the input does not take keys ({describe(win)})"
        )
    else:
        win.type("s3")
        time.sleep(0.5)
        ghost = state(win).get("ghost")
        if ghost != "":
            problems.append(f"'s3' at the shell's prompt has ghost {ghost!r} (want '')")
        clear(win)
    reply = screen(win, pane)
    if any(
        SECRET in row
        for row in list(reply.get("lines", [])) + list(reply.get("history", []))
    ):
        problems.append("the server's screen or history holds the secret")
    holding = files_holding(win.work, SECRET.encode())
    if holding:
        problems.append(f"files holding the secret: {holding[:5]}")
    check("R4", not problems, "; ".join(problems))


def sudo_in_python(win):
    pane = ready(win, BASH)
    start_python(win, pane)
    send(
        win, 'import subprocess, os; subprocess.run([os.path.expanduser("~/bin/sudo")])'
    )
    problems = []
    if not wait_for(lambda: on_screen(win, pane, "[fake sudo] password:"), 5):
        check("R5", False, f"the stand-in sudo did not start: {rows(win, pane)[-4:]}")
        return
    if not wait_for(lambda: aside_is(win, "running"), 2):
        problems.append(
            f"while the stand-in sudo reads, the input is not aside, reason 'running' ({describe(win)})"
        )
    else:
        held = stays_aside(win, "running")
        if held:
            problems.append(
                f"while the stand-in sudo reads, the input did not stay aside: {held}"
            )
    win.type("pw5")
    time.sleep(0.3)
    if "pw5" in (state(win).get("text") or ""):
        problems.append(
            f"the input took the password's keys (text {state(win).get('text')!r})"
        )
    win.key("Return")
    if not wait_for(lambda: on_screen(win, pane, "sudo-read pw5"), 3):
        problems.append(
            f"the keys did not reach the stand-in sudo: {rows(win, pane)[-4:]}"
        )
    if not wait_for(lambda: takes_keys(win), 5):
        problems.append(
            f"back in python the input does not take keys ({describe(win)})"
        )
    else:
        win.type("pw")
        time.sleep(0.5)
        ghost = state(win).get("ghost")
        if ghost != "":
            problems.append(
                f"'pw' in python has ghost {ghost!r} (want '': the password is in no history)"
            )
        clear(win)
    check("R5", not problems, "; ".join(problems))


def agent_tui(win):
    pane = ready(win, BASH)
    count = len(blocks(win, pane))
    command = "node ~/bin/agent-tui.js"
    send(win, command)
    if not wait_for(lambda: on_screen(win, pane, "│ ready"), 5):
        check("R6", False, f"the agent stand-in did not draw: {rows(win, pane)[-4:]}")
        return
    problems = []
    if not wait_for(lambda: aside_is(win, "running"), 2):
        problems.append(
            f"while the agent stand-in reads keys, the input is not aside ({describe(win)})"
        )
    else:
        held = stays_aside(win, "running")
        if held:
            problems.append(
                f"while the agent stand-in reads keys, the input did not stay aside: {held}"
            )
    win.type("k")
    block = new_block(win, pane, count, command, 3)
    if not on_screen(win, pane, "agent got k"):
        problems.append(f"'k' did not reach the agent stand-in: {rows(win, pane)[-4:]}")
    if block is None or block.get("exit_code") != 0:
        problems.append(
            f"the agent stand-in's block did not complete with exit 0 ({block and block.get('exit_code')})"
        )
    check("R6", not problems, "; ".join(problems))


def fzf_height(win):
    pane = ready(win, BASH)
    count = len(blocks(win, pane))
    command = "printf 'one\\ntwo\\nthree\\n' | fzf --height 5 --layout reverse"
    send(win, command)
    problems = []
    if not wait_for(lambda: aside_is(win, "running"), 3):
        problems.append(
            f"while fzf runs, the input is not aside, reason 'running' ({describe(win)})"
        )
    else:
        held = stays_aside(win, "running")
        if held:
            problems.append(f"while fzf runs, the input did not stay aside: {held}")
    win.key("Down")
    time.sleep(0.3)
    win.key("Return")
    block = new_block(win, pane, count, command, 3)
    if block is None:
        problems.append("the fzf block did not complete")
    elif block.get("exit_code") != 0 or output_lines(block)[-1:] != ["two"]:
        problems.append(
            f"fzf block exit {block.get('exit_code')}, output {output_lines(block)[-3:]} (want 'two')"
        )
    check("R7", not problems, "; ".join(problems))


def nested_fish(win):
    pane = ready(win, FISH)
    count = len(blocks(win, pane))
    send(win, "fish")
    time.sleep(1.0)
    if not wait_for(
        lambda: cursor_row_text(win, pane) == FISH_PROMPT.strip() and takes_keys(win), 5
    ):
        check(
            "R8",
            False,
            f"at the inner fish's prompt the input does not take keys ({describe(win)})",
        )
        return
    send(win, "echo inner")
    inner = new_block(win, pane, count, "echo inner", 3)
    problems = []
    listed = blocks(win, pane)[count:]
    inners = [b for b in listed if b.get("command") == "echo inner"]
    outer = [b for b in listed if b.get("command") == "fish"]
    if inner is None or len(inners) != 1:
        problems.append(f"blocks for 'echo inner': {len(inners)} (want one, complete)")
    elif output_lines(inner) != ["inner"] or inner.get("exit_code") != 0:
        problems.append(
            f"'echo inner' output {output_lines(inner)} exit {inner.get('exit_code')} (want ['inner'], 0)"
        )
    if len(outer) != 1 or outer[0].get("complete"):
        problems.append(
            f"the 'fish' block is not one open block while the inner shell runs ({outer})"
        )
    if not wait_for(lambda: takes_keys(win), 3):
        problems.append(
            f"after 'echo inner' the input does not take keys ({describe(win)})"
        )
    send(win, "exit")
    fish = new_block(win, pane, count, "fish", 3)
    if fish is None or fish.get("exit_code") != 0:
        problems.append(
            f"after exit the 'fish' block is not complete with exit 0 ({fish})"
        )
    check("R8", not problems, "; ".join(problems))


def recheck_attempt(win, pane, home):
    """One flip: the flipper's cooked read, `flip-text` in the input, the flip to raw, Enter at once. Returns
    ("pass" | "aside-first" | "fail", why)."""
    for name in ("flip-go", "flip-raw", "flip-got"):
        (home / name).unlink(missing_ok=True)
    send(win, "~/bin/flipper")
    if not wait_for(lambda: takes_keys(win), 3):
        return (
            "fail",
            f"at the flipper's cooked read the input does not take keys ({describe(win)})",
        )
    win.type("flip-text")
    time.sleep(0.5)
    if state(win).get("text") != "flip-text":
        return (
            "fail",
            f"before the flip the input's text is {state(win).get('text')!r} (want 'flip-text')",
        )
    (home / "flip-go").write_text("go\n")
    # Enter goes the moment the flipper is raw.
    deadline = time.monotonic() + 3
    while not (home / "flip-raw").exists() and time.monotonic() < deadline:
        time.sleep(0.002)
    if not (home / "flip-raw").exists():
        return "fail", "the flipper did not turn raw"
    win.key("Return")
    time.sleep(0.5)
    text = state(win).get("text")
    wait_for(lambda: (home / "flip-got").exists(), 5)
    if not (home / "flip-got").exists():
        return "fail", "the flipper wrote no ~/flip-got"
    got = (home / "flip-got").read_bytes()
    if b"flip-text" in got:
        return "fail", f"the flipper received the input's text: {got!r}"
    if text != "flip-text":
        return (
            "fail",
            f"after Enter the input's text is {text!r} (want 'flip-text' kept)",
        )
    if got == b"":
        return "pass", ""
    if got == b"\r":
        return "aside-first", ""
    return "fail", f"the flipper received {got!r} (want nothing, or only the Enter key)"


def enter_recheck(win):
    pane = ready(win, BASH)
    home = win.work / "home"
    for attempt in range(1, RECHECK_ATTEMPTS + 1):
        outcome, why = recheck_attempt(win, pane, home)
        if outcome != "aside-first":
            check("R9", outcome == "pass", f"attempt {attempt}: {why}")
            return
        print(
            f"     R9 attempt {attempt}: the input stepped aside before Enter reached it; again",
            flush=True,
        )
        if not wait_for(lambda: takes_keys(win), 5):
            check(
                "R9",
                False,
                f"after the flipper the input does not take keys ({describe(win)})",
            )
            return
        clear(win)
    check(
        "R9",
        False,
        f"in {RECHECK_ATTEMPTS} attempts Enter never reached the input before it stepped aside",
    )


def history(win):
    pane = ready(win, BASH)
    start_python(win, pane)
    send(win, "print(1)")
    time.sleep(0.5)
    if not wait_for(lambda: takes_keys(win), 3):
        check(
            "R10",
            False,
            f"after print(1) the input does not take keys ({describe(win)})",
        )
        return
    send(win, "exit()")
    problems = []
    if not wait_for(
        lambda: not on_screen(win, pane, ">>>") or cursor_row_text(win, pane) != ">>>",
        3,
    ):
        problems.append("python did not exit")
    if not wait_for(lambda: takes_keys(win), 5):
        check(
            "R10",
            False,
            f"back at the shell's prompt the input does not take keys ({describe(win)})",
        )
        return
    win.type("pri")
    time.sleep(0.5)
    ghost = state(win).get("ghost")
    if ghost != "":
        problems.append(
            f"'pri' at the shell's prompt has ghost {ghost!r} (want '': python's lines are not the shell's)"
        )
    clear(win)
    start_python(win, pane)
    win.type("pri")
    time.sleep(0.5)
    ghost = state(win).get("ghost")
    if ghost != "nt(1)":
        problems.append(
            f"'pri' in the second python has ghost {ghost!r} (want 'nt(1)')"
        )
    clear(win)
    win.type("pr")
    time.sleep(0.3)
    win.key("Up")
    time.sleep(0.5)
    text = state(win).get("text")
    if text != "print(1)":
        problems.append(
            f"'pr' and Up in the second python give {text!r} (want 'print(1)')"
        )
    check("R10", not problems, "; ".join(problems))


# ---------------------------------------------------------------- the windows


def config_writer(work):
    work.mkdir(parents=True, exist_ok=True)
    home = work / "home"
    bin_folder = home / "bin"
    bin_folder.mkdir(parents=True, exist_ok=True)
    for fixture in FIXTURES.iterdir():
        shutil.copy2(fixture, bin_folder / fixture.name)
    fish = work / "config/fish"
    fish.mkdir(parents=True, exist_ok=True)
    (fish / "config.fish").write_text(
        f"set -g fish_greeting ''\nfunction fish_prompt; printf '%s' '{FISH_PROMPT}'; end\n",
        encoding="utf-8",
    )
    path = work / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n"
        "  <restore_layout>false</restore_layout>\n"
        "  <tools_panel>off</tools_panel>\n"
        "  <command_input>editor</command_input>\n"
        "  <cursor_blink>off</cursor_blink>\n"
        "  <animations>false</animations>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


def run_window(number, shell, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-repl-input-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={
                    "SHELL": shell,
                    "PATH": FIXED_PATH,
                    "FZF_DEFAULT_OPTS": "",
                    "FZF_DEFAULT_COMMAND": "",
                    "PYTHONSTARTUP": "",
                },
                keep=KEEP,
                config_file=config_writer,
            )
        except Fail as error:
            check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            try:
                step(win)
            except (
                Fail,
                KeyError,
                IndexError,
                TypeError,
                ValueError,
                OSError,
            ) as error:
                if number not in results:
                    check(number, False, f"stopped: {error}")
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
        ("R1", BASH, python_line),
        ("R2", BASH, python_block),
        ("R3", BASH, cooked_read),
        ("R4", BASH, getpass_check),
        ("R5", BASH, sudo_in_python),
        ("R6", BASH, agent_tui),
        ("R7", BASH, fzf_height),
        ("R8", FISH, nested_fish),
        ("R9", BASH, enter_recheck),
        ("R10", BASH, history),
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
