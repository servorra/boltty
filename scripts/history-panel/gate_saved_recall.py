#!/usr/bin/env python3
"""Saved recall gate: Up, Down and the grey suggestion of the command input offer the saved history too.

Usage: gate_saved_recall.py [--app PATH] [--fault NAME] [--only SR1,SR2] [--keep]

Each check opens its own window (gate_history_panel.history_window: a private Xvfb, scratch HOME and XDG folders) on a
history file with the rows it names, in ~/R. The user's history and session server are never touched.

What the checks read, from the landmark `command-input`: `text`, `ghost` (the grey text), `saved` (how many saved commands
the input knows, 0 until the list is read) and `saved_reads` (how many reads have ended, failed ones too).

The rows, by age; the actor is "you" unless named:
  echo rc-old 3d | echo rc-twice 2d | ls **** 5h (stars the user typed) | echo rc-mid 3h | echo rc-both 100m |
  echo rc-twice 1h | echo rc-new 10m | echo rc-both 5m, Claude Code
Newest first, each once, an agent's runs not counted:
  WALK = echo rc-new, echo rc-twice, echo rc-both, echo rc-mid, ls ****, echo rc-old

  SR1  walk           an empty input, nothing run yet: Up gives WALK, one per key; one more Up stays at the last; Down
                      gives it back the other way, and past the newest the input is empty again
  SR2  typed-filter   "echo rc-t" typed: Up gives echo rc-twice, Up again stays, Down gives back "echo rc-t"
  SR3  grey-text      "echo rc-" shows "new" grey, "echo rc-t" "wice", "ls " "****"; End takes it; "echo rc-n" and
                      Enter runs echo rc-n, not the suggestion
  SR4  masked         with a command saved masked (export API_TOKEN=<20 stars>, 10m) in the file: "export " shows no
                      grey text and Up leaves it as typed
  SR5  agents         with a command only an agent ran (cargo clippy --release, 11m) in the file, and one an agent runs
                      in this pane (echo rc-probe): "cargo c" and "echo rc-p" show no grey text, and Up leaves them
  SR6  own-first      echo rc-own runs here, then echo rc-other in a second tab: back here Up gives echo rc-own, then
                      echo rc-other, then echo rc-new
  SR7  fixed-walk     Up gives echo rc-new; echo rc-late runs in the second tab; the next Up gives echo rc-twice. After
                      Down to the empty input, Up gives echo rc-late
  SR8  key-time       five times Up, from the key to the new text: the median at most 300 ms
  SR9  locked         the history file locked: Up gives the command run in this window, within 1 s, and no notice says
                      anything; when the lock is gone and the window gets the focus again, Up reaches echo rc-new
  SR10 deleted        echo zzdelqx9c41 deleted in the Ctrl+R panel: "echo zzdel" shows no grey text any more and Up leaves
                      it; the neighbour echo zzkeepqx9c41 is still suggested
  SR11 history-off    `history` false with the file in place: `saved` stays 0, "echo rc-" shows no grey text, Up gives
                      only the command run in this window
  SR12 programs       in python3's prompt "echo rc-" shows no grey text, and Up gives none of WALK
  SR13 another-host   a window on another host: "echo host-o" shows "nly-7m" (the host's file), "echo here-o" nothing
                      (this computer's file holds echo here-only-4k)
  SR14 typed-secret   export RC_T=<a token> run here: Up gives it as typed. A new window on the same server: "export "
                      shows no grey text, and Up leaves it
  SR15 control        a saved command with control characters: Up gives it without them, and nothing runs
  SR16 nothing-runs   after SR1's walk the pane has run no command
  SR17 full-pane      scrollback_lines 200: after seq 600 has filled the pane, echo rc-full runs there. The file has it,
                      not marked as holding a secret; in a new window on the same server "echo rc-f" shows "ull" grey

  SR18 prompt-secret  as SR17, with a token in the prompt: echo rc-prompt is not marked, and a new window shows "rompt" grey
                      after "echo rc-p"
  SR19 key-lines      a made-up private key entered line by line (BEGIN, 64 letters, a short last line, END), then
                      echo rc-after, once in a new pane and once in a full one (SR17). The file has the four lines as
                      stars of their length, marked, and echo rc-after unmarked; list_blocks and the Ctrl+R panel of a
                      new window show no line of the key as a command; there Up gives echo rc-after and never a star
                      line (the full pane's seq 600 next, then echo rc-new)
  SR20 key-answers    after SR19's lines in a new pane, what the shell answered ("...: command not found") holds no line of
                      the key either, in list_blocks and in the file's output
  SR21 old-marks      a saved command marked as holding a secret that has no star in it (echo rc-mid): still marked once
                      this build has opened the file, "echo rc-m" shows no grey text, and Up leaves it out

Planted faults (BOLTTY_CONTROL_FAULT), and the checks each must fail:
  recall-saved-ignored      nothing saved is offered                      SR1 SR2 SR3 SR6 SR7 SR9 SR13 SR15
  recall-saved-first        the others come before this pane's own        SR6
  recall-repeats            a command in two lists comes twice            SR1
  recall-offers-masked      masked commands are offered                   SR4 SR14
  recall-offers-agents      agents' commands are offered                  SR5
  recall-remote-local-file  a window on a host reads this computer's file SR13
  recall-reads-on-key       each key reads the file while drawing, 600 ms SR8
  recall-keeps-deleted      a deleted command stays                       SR10
  recall-live-walk          a walk under way changes with the list        SR7
Without --only, --fault runs those checks; the run must say FAIL for each of them.

Prints "PASS SRn name" or "FAIL SRn name: why" per check, then "gate-saved-recall: PASS" (exit 0) or
"gate-saved-recall: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import contextlib
import os
import sqlite3
import statistics
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_history_panel as hp
from pane_gate_kit import Expect, PaneWindow, Suite, need, take_lock, wait

ROWS: list[hp.Row] = [
    ("echo rc-old", "O", 3 * hp.DAY, 0, "you"),
    ("echo rc-twice", "R", 2 * hp.DAY, 0, "you"),
    ("ls ****", "R", 5 * hp.HOUR, 0, "you"),
    ("echo rc-mid", "R-wt", 3 * hp.HOUR, 0, "you"),
    ("echo rc-both", "R", 100 * hp.MINUTE, 0, "you"),
    ("echo rc-twice", "R", hp.HOUR, 0, "you"),
    ("echo rc-new", "O", 10 * hp.MINUTE, 0, "you"),
    ("echo rc-both", "R", 5 * hp.MINUTE, 0, hp.CLAUDE),
]
WALK = ["echo rc-new", "echo rc-twice", "echo rc-both", "echo rc-mid", "ls ****", "echo rc-old"]
KEY_SECONDS = 0.3
KEY_ROUNDS = 5


# ---------------------------------------------------------------- the input


def field(win: Any, key: str) -> Any:
    return (win.landmark_lines("command-input").get(0) or {}).get(key)


def knows_saved(win: PaneWindow, seconds: float = 10) -> None:
    need(field(win, "saved") is not None, "the command-input landmark has no field `saved`")
    need(wait(lambda: field(win, "saved"), seconds), "the input never read the saved commands")
    time.sleep(0.3)


def press(win: PaneWindow, key: str) -> str:
    """The input's text after `key`; a key that changes nothing is given 0.7 s."""
    before = win.input_text()
    win.key(key)
    wait(lambda: win.input_text() != before, 0.7, 0.02)
    time.sleep(0.1)
    return win.input_text()


def walk(win: PaneWindow, key: str, count: int) -> list[str]:
    return [press(win, key) for _ in range(count)]


def clear(win: PaneWindow) -> None:
    # The cursor is at the end; Ctrl+A is the start of the line here, not everything.
    win.key("ctrl+u")
    need(wait(lambda: win.input_text() == "", 3), f"the input cannot be emptied: {win.input_text()!r}")
    time.sleep(0.2)


def grey(win: PaneWindow, expect: Expect, typed: str, want: str) -> None:
    """Types `typed` into an emptied input and reads the grey text after it."""
    clear(win)
    hp.type_input(win, typed)
    wait(lambda: field(win, "ghost") == want, 1.5)
    if not want:
        time.sleep(0.7)
    expect.equal(f"grey text after {typed!r}", field(win, "ghost"), want)


def not_offered(win: PaneWindow, expect: Expect, typed: str) -> None:
    grey(win, expect, typed, "")
    expect.equal(f"Up after {typed!r}", press(win, "Up"), typed)


def run_in(win: PaneWindow, tab: int, command: str) -> None:
    """Runs `command` in another tab's shell, typed there through the owner API, and waits for its block."""
    pane = win.pane_of(tab)
    count = len(hp.pane_api.blocks(win, pane))
    win.send(tab, command + "\r")
    need(wait(lambda: len(hp.pane_api.blocks(win, pane)) > count, 10), f"{command!r} did not run in tab {tab}")
    time.sleep(1.5)


def focus_again(win: PaneWindow) -> None:
    win.unfocus()
    time.sleep(0.5)
    win.focus_window()
    time.sleep(0.5)


# ---------------------------------------------------------------- the checks


def sr1(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        expect.equal("Up", walk(win, "Up", len(WALK)), WALK)
        expect.equal("Up past the oldest", press(win, "Up"), WALK[-1])
        expect.equal("Down", walk(win, "Down", len(WALK)), [*reversed(WALK[:-1]), ""])


def sr2(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        hp.type_input(win, "echo rc-t")
        expect.equal("Up twice", walk(win, "Up", 2), ["echo rc-twice"] * 2)
        expect.equal("Down", press(win, "Down"), "echo rc-t")


def sr3(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        grey(win, expect, "echo rc-t", "wice")
        grey(win, expect, "ls ", "****")
        grey(win, expect, "echo rc-", "new")
        expect.equal("End", press(win, "End"), "echo rc-new")
        grey(win, expect, "echo rc-n", "ew")
        win.key("Return")
        wait(lambda: hp.blocks(win), 5)
        expect.equal("Enter runs", hp.blocks(win), ["echo rc-n"])


def sr4(suite: Suite, expect: Expect) -> None:
    masked: hp.Row = (hp.EXPORT, "R", 10 * hp.MINUTE, 0, "you")
    with hp.history_window(suite, rows=[*ROWS, masked]) as win:
        knows_saved(win)
        not_offered(win, expect, "export ")


def sr5(suite: Suite, expect: Expect) -> None:
    agents: hp.Row = (hp.CLIPPY, "R", 11 * hp.MINUTE, 0, hp.CLAUDE)
    with hp.history_window(suite, rows=[*ROWS, agents]) as win:
        knows_saved(win)
        hp.agent_runs(win, "echo rc-probe")
        need(wait(win.at_prompt, 10), "no prompt after the agent's command")
        not_offered(win, expect, "cargo c")
        not_offered(win, expect, "echo rc-p")


def sr6(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        hp.run_input(win, "echo rc-own")
        win.open_tab("R")
        hp.run_input(win, "echo rc-other")
        win.show_tab(0)
        need(wait(win.at_prompt, 10), "the first tab's input takes the keys")
        expect.equal("Up in the first tab", walk(win, "Up", 3), ["echo rc-own", "echo rc-other", "echo rc-new"])


def sr7(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        win.open_tab("R")
        win.show_tab(0)
        need(wait(win.at_prompt, 10), "the first tab's input takes the keys")
        knows_saved(win)
        expect.equal("the first Up", press(win, "Up"), "echo rc-new")
        run_in(win, 1, "echo rc-late")
        expect.equal("Up after a command elsewhere", press(win, "Up"), "echo rc-twice")
        expect.equal("Down to the start", walk(win, "Down", 2), ["echo rc-new", ""])
        expect.equal("the next walk", press(win, "Up"), "echo rc-late")


def sr8(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        took = []
        for want in WALK[:KEY_ROUNDS]:
            started = time.monotonic()
            win.key("Up")
            need(wait(lambda want=want: win.input_text() == want, 5, 0.01), f"Up gives {win.input_text()!r}, not {want!r}")
            took.append(time.monotonic() - started)
            time.sleep(0.3)
        median = statistics.median(took)
        times = ", ".join(f"{seconds * 1000:.0f}" for seconds in took)
        expect.that(median <= KEY_SECONDS, f"from Up to its text: {times} ms, median over {KEY_SECONDS * 1000:.0f} ms")


def sr9(suite: Suite, expect: Expect) -> None:
    holders: list[sqlite3.Connection] = []
    try:
        with hp.history_window(suite, rows=ROWS, prepare=lambda path: holders.append(hp.lock(path))) as win:
            need(field(win, "saved") is not None, "the command-input landmark has no field `saved`")
            hp.run_input(win, "echo rc-here")
            started = time.monotonic()
            expect.equal("Up while the file is locked", press(win, "Up"), "echo rc-here")
            expect.that(time.monotonic() - started <= 1.0, "Up waited for the locked file")
            expect.equal("notice", win.notice(), "")
            clear(win)
            # The read must have failed by now, or the one after the lock would be the first.
            need(wait(lambda: field(win, "saved_reads"), 15), "no read of the locked file ended")
            expect.equal("saved while locked", field(win, "saved"), 0)
            holders.pop().close()
            focus_again(win)
            knows_saved(win, 15)
            expect.equal("Up after the lock", walk(win, "Up", 2), ["echo rc-here", "echo rc-new"])
    finally:
        for holder in holders:
            holder.close()


def sr10(suite: Suite, expect: Expect) -> None:
    with hp.delete_window(suite) as win:
        knows_saved(win)
        grey(win, expect, "echo zzdel", "qx9c41")
        clear(win)
        hp.open_panel(win)
        hp.search(win, "zzdelqx9c41")
        if not hp.asks(win, expect, 3):
            return
        win.key("shift+Delete")
        path = hp.database(win.work)
        need(wait(lambda: not any(row[0] == hp.DELETED for row in hp.saved(path)), 5), "the runs were not deleted")
        hp.close_panel(win)
        not_offered(win, expect, "echo zzdel")
        grey(win, expect, "echo zzkeep", "qx9c41")


def sr11(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS, config={"history": False}) as win:
        hp.run_input(win, "echo zzonly-window")
        focus_again(win)
        time.sleep(2)
        expect.equal("saved", field(win, "saved"), 0)
        grey(win, expect, "echo rc-", "")
        clear(win)
        expect.equal("Up twice", walk(win, "Up", 2), ["echo zzonly-window"] * 2)


def sr12(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        win.type("python3 -q")
        win.key("Return")
        need(wait(lambda: ">>>" in hp.screen_of(win) and win.at_prompt(), 10), "python3's prompt has no input")
        time.sleep(1)
        grey(win, expect, "echo rc-", "")
        clear(win)
        offered = [text for text in walk(win, "Up", 3) if text in WALK]
        expect.equal("saved shell commands offered in python3", offered, [])


def sr13(suite: Suite, expect: Expect) -> None:
    sys.path.insert(0, str(HERE.parent / "remote"))
    import gate_remote_history as remote_history
    from gate_remote_window import Suite as RemoteSuite

    far = RemoteSuite(argparse.Namespace(fault=suite.fault, keep=suite.keep, app=suite.app, server=None, cli=None))
    first = far.host
    try:
        # A host whose login shell is bash, as the remote history gate's checks have it.
        far.host = remote_history.new_host(far, "h1", far.server)
        scene = remote_history.Scene(far)
        # The scene fills both files after its window connected, so a window opened now is the one that reads them.
        scene.b.close()
        win = far.remote(scene.a)
        need(wait(lambda: remote_history.at_prompt(win), 20), "a prompt in the remote window")
        win.front()

        def now(key: str) -> Any:
            return remote_history.command_input(win).get(key)

        need(now("saved") is not None, "the command-input landmark has no field `saved`")
        need(wait(lambda: now("saved"), 25), "the input never read the host's saved commands")
        for typed, want in (("echo host-o", "nly-7m"), ("echo here-o", "")):
            # The cursor is at the end; Ctrl+A is the start of the line here, not everything.
            win.key("ctrl+u")
            need(wait(lambda: not now("text"), 3), f"the input cannot be emptied: {now('text')!r}")
            win.type(typed)
            need(wait(lambda typed=typed: now("text") == typed, 5), f"{typed!r} is not in the input")
            time.sleep(1)
            expect.equal(f"grey text after {typed!r}", now("ghost"), want)
    finally:
        if far.host is not first:
            first.close()
        far.close()


def sr14(suite: Suite, expect: Expect) -> None:
    command = f"export RC_T={hp.TOKEN}"
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        hp.run_input(win, command)
        expect.equal("Up in the window that ran it", press(win, "Up"), command)
        win.restart_window()
        need(wait(win.at_prompt, 20), "the new window's input takes the keys")
        knows_saved(win)
        not_offered(win, expect, "export ")


def sr15(suite: Suite, expect: Expect) -> None:
    control: hp.Row = (hp.CONTROL_COMMAND, "R", hp.MINUTE, 0, "you")
    with hp.history_window(suite, rows=[*ROWS, control]) as win:
        knows_saved(win)
        expect.equal("Up", press(win, "Up"), hp.STRIPPED)
        time.sleep(1)
        expect.equal("commands run", hp.blocks(win), [])
        hp.nothing_pwned(win, expect)


def sr16(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        knows_saved(win)
        walk(win, "Up", len(WALK))
        walk(win, "Down", 2)
        time.sleep(1)
        expect.equal("commands run", hp.blocks(win), [])


def last_saved(win: PaneWindow, count: int, last: str) -> list[tuple[str, int, str]]:
    """The file's newest `count` rows as (command, masked, output), oldest first, once `last` is the newest."""

    def newest() -> list[tuple[str, int, str]]:
        file = f"file:{hp.database(win.work)}?mode=ro"
        with contextlib.closing(sqlite3.connect(file, uri=True, timeout=5)) as saved:
            asked = "SELECT command, masked, coalesce(output, '') FROM commands ORDER BY started_at DESC, id DESC LIMIT ?"
            return saved.execute(asked, (count,)).fetchall()[::-1]

    need(wait(lambda: newest()[-1:] and newest()[-1][0] == last, 8), f"{last!r} is not the file's newest: {newest()}")
    return newest()


def new_window(win: PaneWindow) -> None:
    win.restart_window()
    need(wait(win.at_prompt, 20), "the new window's input takes the keys")
    knows_saved(win)


FULL = {"scrollback_lines": 200}
FILLS = "seq 600"


def sr17(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS, config=FULL) as win:
        hp.run_input(win, FILLS)
        hp.run_input(win, "echo rc-full")
        expect.equal("marked", [row[1] for row in last_saved(win, 1, "echo rc-full")], [0])
        new_window(win)
        grey(win, expect, "echo rc-f", "ull")


def sr18(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS, config=FULL) as win:
        hp.run_input(win, FILLS)
        hp.run_input(win, f"PS1='{hp.TOKEN} $ '")
        hp.run_input(win, "echo rc-prompt")
        expect.equal("marked", [row[1] for row in last_saved(win, 1, "echo rc-prompt")], [0])
        new_window(win)
        grey(win, expect, "echo rc-p", "rompt")


KEY_LINES = [
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    ("GATEKEYBODY" + "Ab3" * 20)[:64],
    # The plus keeps bash from taking the line for an assignment, which it would not answer.
    "GATEKEYLAST+123456789abc==",
    "-----END OPENSSH PRIVATE KEY-----",
]


def enter(win: PaneWindow, line: str) -> None:
    """Types `line`, which may begin with dashes, into the input and runs it."""
    need(wait(win.at_prompt, 10), "the command input takes the keys")
    count = len(hp.blocks(win))
    win.x("type", "--delay", "25", "--", line)
    need(wait(lambda: win.input_text() == line, 5), f"the input holds {win.input_text()!r}")
    win.key("Return")
    need(wait(lambda: len(hp.blocks(win)) > count, 10), f"{line[:20]!r} did not run")


def raw_lines(texts: list[str]) -> list[str]:
    """The lines of the key that `texts` hold; the first letters of the two in the middle are enough."""
    return [line for line in ("GATEKEYBODY", "GATEKEYLAST") if any(line in text for text in texts)]


def sr19(suite: Suite, expect: Expect) -> None:
    for label, config in (("a new pane", {}), ("a full pane", FULL)):
        with hp.history_window(suite, rows=ROWS, config=config) as win:
            if config:
                hp.run_input(win, FILLS)
            for line in [*KEY_LINES, "echo rc-after"]:
                enter(win, line)
            want = [("*" * len(line), 1) for line in KEY_LINES] + [("echo rc-after", 0)]
            expect.equal(f"{label}: saved", [row[:2] for row in last_saved(win, 5, "echo rc-after")], want)
            expect.equal(f"{label}: list_blocks' commands", raw_lines(hp.blocks(win)), [])
            new_window(win)
            older = [FILLS, "echo rc-new"] if config else ["echo rc-new"]
            expect.equal(f"{label}: Up", walk(win, "Up", 1 + len(older)), ["echo rc-after", *older])
            win.key("ctrl+u")
            hp.open_panel(win)
            time.sleep(1)
            need("echo rc-after" in hp.commands(win), f"{label}: the panel lists {hp.commands(win)[:6]}")
            expect.equal(f"{label}: the panel", raw_lines(hp.commands(win)), [])


def sr20(suite: Suite, expect: Expect) -> None:
    with hp.history_window(suite, rows=ROWS) as win:
        for line in [*KEY_LINES, "echo rc-after"]:
            enter(win, line)
        blocks = hp.pane_api.blocks(win, win.pane_of(0))[-5:-1]
        answers = [str(block.get("output")) for block in blocks]
        # 127 and some output: the shell found no such command and said so, whatever can be read of it.
        need([block.get("exit_code") for block in blocks] == [127] * 4 and all(answers), f"no answers: {blocks}")
        expect.equal("list_blocks' output", raw_lines(answers), [])
        expect.equal("the file's output", raw_lines([row[2] for row in last_saved(win, 5, "echo rc-after")]), [])


def sr21(suite: Suite, expect: Expect) -> None:
    def mark(path: Path) -> None:
        with contextlib.closing(sqlite3.connect(path)) as saved, saved:
            saved.execute("UPDATE commands SET masked = 1 WHERE command = 'echo rc-mid'")

    with hp.history_window(suite, rows=ROWS, prepare=mark) as win:
        knows_saved(win)
        with contextlib.closing(sqlite3.connect(f"file:{hp.database(win.work)}?mode=ro", uri=True)) as saved:
            marks = saved.execute("SELECT masked FROM commands WHERE command = 'echo rc-mid'").fetchall()
        expect.equal("marked", marks, [(1,)])
        not_offered(win, expect, "echo rc-m")
        clear(win)
        left = [command for command in WALK if command != "echo rc-mid"]
        expect.equal("Up", walk(win, "Up", len(left)), left)


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "SR1": ("walk", sr1),
    "SR2": ("typed-filter", sr2),
    "SR3": ("grey-text", sr3),
    "SR4": ("masked", sr4),
    "SR5": ("agents", sr5),
    "SR6": ("own-first", sr6),
    "SR7": ("fixed-walk", sr7),
    "SR8": ("key-time", sr8),
    "SR9": ("locked", sr9),
    "SR10": ("deleted", sr10),
    "SR11": ("history-off", sr11),
    "SR12": ("programs", sr12),
    "SR13": ("another-host", sr13),
    "SR14": ("typed-secret", sr14),
    "SR15": ("control", sr15),
    "SR16": ("nothing-runs", sr16),
    "SR17": ("full-pane", sr17),
    "SR18": ("prompt-secret", sr18),
    "SR19": ("key-lines", sr19),
    "SR20": ("key-answers", sr20),
    "SR21": ("old-marks", sr21),
}
FAULTS = {
    "recall-saved-ignored": ("SR1", "SR2", "SR3", "SR6", "SR7", "SR9", "SR13", "SR15"),
    "recall-saved-first": ("SR6",),
    "recall-repeats": ("SR1",),
    "recall-offers-masked": ("SR4", "SR14"),
    "recall-offers-agents": ("SR5",),
    "recall-remote-local-file": ("SR13",),
    "recall-reads-on-key": ("SR8",),
    "recall-keeps-deleted": ("SR10",),
    "recall-live-walk": ("SR7",),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(hp.REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", default="", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    chosen = [number for number in args.only.split(",") if number] or list(FAULTS.get(args.fault, CHECKS))
    if unknown := [number for number in chosen if number not in CHECKS]:
        parser.error(f"unknown checks: {', '.join(unknown)}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(args.app).resolve()
    if not app.is_file():
        print(f"gate-saved-recall: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, args.fault, args.keep, "sr")
    for number in chosen:
        suite.run(number, *CHECKS[number])
    return suite.finish("gate-saved-recall")


if __name__ == "__main__":
    sys.exit(main())
