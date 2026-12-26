#!/usr/bin/env python3
"""History panel gate: Ctrl+R's panel in the new window, as drawn in the approved mockup and its rules.

Usage: gate_history_panel.py [--app PATH] [--fault NAME] [--only HP1,HK2] [--keep]

Each check opens its own boltty window (--app, else $BOLTTY_BIN, else target/release/boltty, copied
first) in pane_gate_kit.PaneWindow: a private Xvfb, scratch HOME and XDG folders, xdotool and stand-in programs.
The user's history, config and session server are never touched. The gate runs under the window-gate lock and
installs nothing.

The saved history: one window's server creates the file, then the gate adds the rows below to a copy, which a check
places in its window's data folder before the window starts. R is a git repository, R-wt a worktree of it beside
it, O a folder outside any repository, all under HOME. The actor is "you" unless named.

  h1  grep Cargo.toml                          R      3d       0
  h2  journalctl --user -n 200                 O      2d       0
  h3  cargo tree -i gix                        R      1d       0
  h4  cargo watch -x check                     R/sub  5h     130
  h5  cargo build --release                    R-wt   3h       0
  h6  cargo test -p boltty-state               R      2h       0
  h7  python3 gate-controls.py                 R      90m      1
  h8  for f in themes/*.json; do / jq -r .name "$f" / done      (3 lines)   R  1h  0
  h9  cargo test -p boltty-state               O      30m      0
  h10 cargo test -p boltty-state               R      20m      0   Claude Code
  h11 cargo clippy --release                   R      11m      0   Claude Code
  h12 export API_TOKEN=******************** (stored masked)   R  10m  0
  h13 curl -H 'Authorization: Bearer ****************' localhost    O  6m  0
  h14 git status --short                       R      4m       0
  h15 cargo test -p boltty-state               R      2m     101
  h16 find . -name '********'  (stars the user typed)  R     7m       0

The server marks a command whose text its masker changed in the column commands.masked. h12 and h13 are added with
masked 1 and every other row with 0 (a file of a build without the column takes the rows without it).

What the gate reads from the control record (the panel must record these):
  landmark history-panel (index 0), drawn while the panel is open, with the fields query, scope ("Everywhere",
      "This repository" or "This folder"), footer ("N found · K with hidden secrets not listed"), detail (all text
      under the list: the whole command, then "Last run AGO ago in FOLDER · ...", or the delete question), empty
      (the empty list's text, else null) and note (the off or unreadable note, else null)
  landmark history-row, index 0 = the newest match, the one beside the field: command (as drawn, on one line, a
      line break drawn " ⏎ "), exit (number or null), folder ("~/R"), ago ("2m"), times (runs in the scope),
      agent (name or null), selected
  the Settings row history_ctrl_r on the Terminal page, its options in group "row:history_ctrl_r"
  the palette entry "Search history"; the existing command-input and notice landmarks

Setup (must PASS on every build, old ones included; a failure means the gate cannot judge the build):
  F1 the server opens the placed history file and the added rows are in it
  F2 the stand-ins for a shell's own Ctrl+R (bash bind -x, a zsh widget, a fish bind, fzf's bindings), pressed in
      the classic input, get the typed line
  F3 the exclusive lock the gate holds makes another reader fail with "database is locked"
  F4 a command with the gate's token, run from the input, is saved masked
  F5 a command an agent client pastes and runs is saved with the client's name
  F6 a read with echo off is shown as a secret, and Ctrl+R reaches it as 0x12
The panel (lists are newest first, as indexed):
  HP1 in R with "cargo" in the input, Ctrl+R: query "cargo"; test, build, watch, tree, grep; footer
      "5 found · 2 with hidden secrets not listed"; the terminal keeps its size; nothing reaches the shell
  HP2 with an empty input: test, git status, find, loop, python3, build, watch, tree, journalctl, grep
  HP3 "Cargo": grep only. "gix cargo": tree only. "crgbd": build only. "ct": test, python3, watch, tree,
      journalctl, grep (by time, though journalctl holds "ct" unbroken)
  HP4 the test row: exit 101, ~/R, 2m, 3 runs, selected; detail holds the command and "Last run 2m ago in ~/R ·
      exit 101"; the loop's row shows " ⏎ " and its detail all three lines
  HP5 Alt+S: This repository: test (2 runs), build, watch, tree, grep; This folder: test, tree, grep; then
      Everywhere. In O, This folder: only test, exit 0, 1 run. The scope is kept after reopening; a new window
      starts Everywhere
  HP6 Alt+F: build, tree, grep. Alt+F again, then Alt+A: test (4 runs), clippy (Claude Code), build, watch, tree,
      grep
  HP7 Ctrl+R and Up step older, Down newer, both stopping at the ends; Esc closes, the input keeps "cargo" and the
      caret its place
  HP8 Enter puts the whole command in the input and runs nothing; one Ctrl+Z gives the old text back; a click only
      selects; a double click does what Enter does
  HP9 Ctrl+Enter runs the command exactly once
  HP10 typing, Ctrl+C, Ctrl+D, Ctrl+L in the panel, and Enter with no match, reach the shell not at all
  HP11 no match: This folder: "No command matches in this folder." and "Alt+S searches more widely.";
      Everywhere: "No command matches" and "Erase a word to see more."
Secrets, agents, sources:
  HS1 "export", "Bearer" (only h13 holds it) and "API_TOKEN" (only h12) find nothing; the footer counts the 2
      hidden commands; "find '" lists only h16
  HS2 an export of the gate's token run from this window is never listed, in neither history setting; the token is
      nowhere in the panel's record, a piece of it finds nothing, and the footer counts it
  HS3 run from this window, the token's export is saved with masked 1 and "echo '********'" (typed stars) with
      masked 0; the panel lists the second and not the first
  HS4 a file of today's layout (user_version 1, no masked column) with "echo zzplain", "ls *******" (7 stars),
      "echo ********" (8), an export and a curl line with 20 and 16 stars: once this build has opened it, masked is
      0, 0, 1, 1, 1; the panel lists "echo zzplain" and "ls *******" and the footer counts 3 hidden
  HG1 an agent client's command is absent until Alt+A, then marked with its name, in both history settings
  HG2 a command run once by you and once by the agent shows 1 run; 2 with Alt+A
  HW1 a command run twice in this window is one row with 2 runs
  HW2 "history": false: note "History is not saved, so only commands from this window are listed.", only this
      window's commands, no history file
  HW3 the file held by an exclusive lock: a typed letter shows in the field within 0.5 s while the read waits; within
      3 s the note "Saved history could not be read: database is locked. Showing this window's commands."; this
      window's command is listed
  HW4 100000 saved rows: rows within 2 s, a typed letter within 0.5 s, and the oldest command found
A saved command never presses keys. Row hc is "echo A" ESC "[201~" 0x03 CR "touch PWNED" 0x7f U+009B "31m" 0x08
"B"; S = "echo A[201~touch PWNED31mB" is it without its controls:
  HC1 its row shows the control pictures U+241B U+2403 U+240D U+2421 U+FFFD U+2408 and no control character;
      Enter puts exactly S in the input and runs nothing
  HC2 Ctrl+Enter runs exactly S, once; no file PWNED appears
  HC3 classic input, the palette's "Search history", Enter: nothing runs until the user's own Enter, which runs
      exactly S; no file PWNED
Delete. "echo zzdelqx9c41" (its output "zzoutqx9c41") saved three times, two by you in R and O, one by Claude Code,
and a neighbour "echo zzkeepqx9c41":
  HD1 Shift+Delete asks "Delete all 3 saved runs of this command? Shift+Delete again deletes; any other key keeps
      them."; Down, a letter and Esc each only cancel the question; the rows are unchanged and the panel stays
  HD2 after one more run in this window the question says 4; the second Shift+Delete leaves no row of that command,
      every other row unchanged; neither unique word is in the bytes of the database, -wal or -shm while the server
      runs; reopened, it is gone and the neighbour is there
  HD3 a file marked as written by a newer Boltty: the delete is refused with a message naming "newer", rows unchanged
Which Ctrl+R ("stand-in": a shell's own Ctrl+R that saves the line it was given):
  HK1 bash with its default binding: the panel; nothing reaches the shell
  HK2 the stand-in in .bashrc, "cargo 5" typed: it gets exactly "cargo 5"; no panel; the input steps aside;
      nothing ran. Enter runs the stand-in's new line; at the next prompt the input takes keys and is empty
  HK3 fzf's real bindings (when installed): fzf opens with the query "cargo"; else the gate prints SKIP
  HK4 Ctrl+R bound to a macro: the macro's text follows the typed line; no panel
  HK5 bound to beginning-of-line, then "echo " typed before it and Enter: prints the typed line
  HK6 the stand-in bound during the session: handed over at the next prompt; restored to reverse-search-history:
      the panel again
  HK7 zsh: its default gives the panel; bound to the stand-in widget it gets exactly the line
  HK8 stand-in bound, two lines in the input: the panel; nothing reaches the shell
  HK9 stand-in bound, a tab in the input: the stand-in gets the tab as text
  HK10 stand-in bound, "touch RAN", Ctrl+R, Ctrl+C: no file RAN; the input is back and empty
  HK11 a nested bash without marks that the input serves, stand-in bound there: no panel; it gets the typed line
  HK12 a password read: no panel; Ctrl+R and the typed text reach the read
  HK13 a raw program, a full-screen program, the fake agent: no panel; each gets exactly 0x12
  HK14 the classic input: bash shows its reverse-i-search; no panel
  HK17 fish, which reports through a script of Boltty's whether Ctrl+R is still its history pager (Marc, Y140): with
      its default binding the panel opens and the shell's screen is unchanged; with a stand-in bound the stand-in
      gets exactly the typed line and no panel opens
  HK15 the palette's "Search history" with the stand-in bound: the panel; nothing reaches the shell
  HK16 the palette's "Search history" over a raw program and over a password read: Enter and Ctrl+Enter send the
      program nothing
  HY1 Settings > Terminal: the row history_ctrl_r, default "panel_unless_bound", shows "Panel unless the shell
      binds it" and offers the three options; choosing "Always the panel" writes "panel" to the config file and
      "Always the shell" writes "shell"; Reset to default leaves no key
  HY2 "panel" with the stand-in bound: the panel; the stand-in gets nothing
  HY3 "shell" with the default binding: bash's reverse-i-search; no panel
  HY4 Reset to default from "panel": the key leaves the config file; Ctrl+R reaches the stand-in again

Planted faults (a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each with every check that must
FAIL; all others must PASS on a finished build:
  history-enter-runs           Enter also runs                               HP8 HC1 HC3
  history-ignores-binding      the panel opens whatever the shell binds      HK2 HK3 HK4 HK5 HK6 HK7 HK9 HK10 HK17
                                                                             HY4
  history-handover-enter       every handed-over line is sent with Enter     HK2 HK3 HK4 HK5 HK6 HK7 HK9 HK10 HK11
                                                                             HK17 HY4
  history-grabs-programs       Ctrl+R opens the panel over any program       HK11 HK12 HK13
  history-fish-unreported      fish's script reports nothing, so fish counts HK17, and only its part (a): the
                               as bound                                      panel does not open over fish's default
  history-lists-secrets        masked and secret commands are listed         HP1 HP2 HP3 HS1 HS2 HS3 HS4
  history-hides-by-stars       commands are hidden by "****" in their text,  HP1 HP2 HS1 HS2 HS3 HS4
                               not by the masked column
  history-shows-agents         agents' commands are listed from the start    HP1 HP2 HP4 HP5 HP6 HG1 HG2
  history-starts-in-repository the first scope is This repository            HP1 HP2 HP3 HP4 HP5 HP6 HS1 HS2
  history-ranks-matches        unbroken matches are listed first             HP3
  history-counts-twice         a run in the file and in memory counts twice  HW1 HG2
  history-reads-on-draw-thread the file is read while drawing                HW3 HW4
  history-presses-keys         control characters go into the input          HC1 HC2 HC3
  history-delete-leaves-text   rows are deleted, nothing overwritten         HD2
  history-delete-one-run       only the shown run is deleted                 HD2

On v2.0.0-dev.40 (no panel): F1 to F6, HK12, HK13 and HK14 PASS (today's behaviour they must keep), every other
check FAILs (HK17 too: no panel over fish), and no line says HARNESS ERROR.

The header, the buttons, the key line and "This server only", from mockups/history-panel.html and
mockups/history-server-filter.html (its sample history, its rules and texts). The history file's column `instance`
names the server of each run; the window is on `main`. Every button's box must also hold ink: a label recorded and
not drawn fails.
  HB1 the header says "History"; Everywhere pressed, "Hide failed" and "Agents' too" off; no "This server only" with
      one server; the key line, all drawn
  HB2 a click on each scope lists its rows, presses it alone, selects the newest match and leaves the field typing;
      Alt+S presses the next
  HB3 "Hide failed" and "Agents' too" switch their lists on and off by click and by Alt+F and Alt+A
  HV1 one server only: no button, no mark, no Alt+V in the key line, Alt+V changes nothing
  HV2 two servers, switch off: button, key line, footer, "on work" on the rows last run there and under the list
  HV3 Alt+V and the button: this server's runs only, counted, timed and hidden-secret counted from them; off again
  HV4 with This folder and Alt+F the latest run on this server is judged; Alt+A adds only this server's agent runs
  HV5 kept while the window is open; a second window starts with it off
  HV6 nothing found because of the switch: the page's three texts and Alt+V; otherwise the old texts
  HV7 the delete question says "on every server" when some runs are elsewhere; the delete removes every server's
  HV8 a name over 12 characters is cut with "…" in the row and whole under the list
  HR1 a window on another host marks and filters the host's runs
  HR2 a window on another host whose history has one server has no button, whatever this computer's file holds

Their planted faults, and the checks each must fail:
  history-buttons-dead         a click on a header button does nothing       HB2 HB3 HV3
  history-server-ignored       "This server only" does not filter            HV3 HV4 HV6 HR1
  history-server-unmarked      no row says where else it ran                 HV2 HV8 HR1
  history-server-always        the button shows with one server only         HV1 HR2
  history-server-delete-silent the delete question leaves "on every server" out  HV7

Ctrl+K Ctrl+R in the code editor stays covered by scripts/editor/gate_git.py G2.

Prints "PASS Xn name" or "FAIL Xn name: why" per check, then "gate-history-panel: PASS" (exit 0) or
"gate-history-panel: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import os
import shutil
import sqlite3
import sys
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from functools import partial
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "terminal-pane"))
sys.path.insert(0, str(HERE.parent / "sessions"))
import pane_api
from pane_gate_kit import (
    AGENT,
    Conn,
    Expect,
    Fail,
    PaneWindow,
    Program,
    Suite,
    need,
    take_lock,
    wait,
)
from side_window import git, make_repo

TEST = "cargo test -p boltty-state"
BUILD = "cargo build --release"
WATCH = "cargo watch -x check"
TREE = "cargo tree -i gix"
GREP = "grep Cargo.toml"
CLIPPY = "cargo clippy --release"
STATUS = "git status --short"
PYTHON3 = "python3 gate-controls.py"
JOURNAL = "journalctl --user -n 200"
LOOP = 'for f in themes/*.json; do\n  jq -r .name "$f"\ndone'
LOOP_SHOWN = 'for f in themes/*.json; do ⏎ jq -r .name "$f" ⏎ done'
EXPORT = "export API_TOKEN=" + "*" * 20
CURL = "curl -H 'Authorization: Bearer " + "*" * 16 + "' localhost"
STARS = "find . -name '********'"
CLAUDE = "Claude Code"
MINUTE, HOUR, DAY = 60, 3600, 86400
Row = tuple[str, str, int, int, str]  # command, folder under HOME, seconds ago, exit, actor
FIXTURE: list[Row] = [
    (GREP, "R", 3 * DAY, 0, "you"),
    (JOURNAL, "O", 2 * DAY, 0, "you"),
    (TREE, "R", DAY, 0, "you"),
    (WATCH, "R/sub", 5 * HOUR, 130, "you"),
    (BUILD, "R-wt", 3 * HOUR, 0, "you"),
    (TEST, "R", 2 * HOUR, 0, "you"),
    (PYTHON3, "R", 90 * MINUTE, 1, "you"),
    (LOOP, "R", HOUR, 0, "you"),
    (TEST, "O", 30 * MINUTE, 0, "you"),
    (TEST, "R", 20 * MINUTE, 0, CLAUDE),
    (CLIPPY, "R", 11 * MINUTE, 0, CLAUDE),
    (EXPORT, "R", 10 * MINUTE, 0, "you"),
    (CURL, "O", 6 * MINUTE, 0, "you"),
    (STATUS, "R", 4 * MINUTE, 0, "you"),
    (TEST, "R", 2 * MINUTE, 101, "you"),
    (STARS, "R", 7 * MINUTE, 0, "you"),
]
MASKED = {EXPORT, CURL}  # the rows the server's masker changed
HIDDEN = len(MASKED)
CONTROL_COMMAND = "echo A\x1b[201~\x03\rtouch PWNED\x7f\u009b31m\x08B"
STRIPPED = "echo A[201~touch PWNED31mB"
PICTURES = "\u241b\u2403\u240d\u2421\ufffd\u2408"
DELETED, KEPT = "echo zzdelqx9c41", "echo zzkeepqx9c41"
DELETED_WORDS = (b"zzdelqx9c41", b"zzoutqx9c41")
DELETE_ROWS: list[Row] = [
    (DELETED, "R", 3 * HOUR, 0, "you"),
    (DELETED, "O", 2 * HOUR, 0, "you"),
    (DELETED, "R", HOUR, 0, CLAUDE),
    (KEPT, "R", 30 * MINUTE, 0, "you"),
]
# A token the masker hides, put together here so no scanner takes this file for holding one.
TOKEN = "ghp_" + "0123456789abcdefghijABCDEFGHIJ012345"
PASSWORD_READ = "stty -echo; printf 'Password: '; read -r x; stty echo; printf %s \"$x\" > ~/pw.out"
NOTE_OFF = "History is not saved, so only commands from this window are listed."
NOTE_LOCKED = "Saved history could not be read: database is locked. Showing this window's commands."
CTRL_R_OPTIONS = ("Panel unless the shell binds it", "Always the panel", "Always the shell")
FZF = Path("/usr/share/fzf/key-bindings.bash")
BASH_PROBE = (
    "__gate_probe() { printf '%s' \"$READLINE_LINE\" > ~/probe.out; READLINE_LINE='echo picked'; "
    "READLINE_POINT=${#READLINE_LINE}; }\n"
    "bind -x '\"\\C-r\": __gate_probe'\n"
)
ZSH_RC = "cd ~/HIH\n"
ZSH_PROBE = ZSH_RC + (
    "gate-probe() { print -rn -- \"$BUFFER\" > ~/probe.out; BUFFER='echo picked'; CURSOR=$#BUFFER }\n"
    "zle -N gate-probe\nbindkey '^R' gate-probe\n"
)
FISH_DEFAULT = "cd ~/HIH\n"
FISH_CONFIG = FISH_DEFAULT + "bind ctrl-r 'commandline > ~/fish.out'\n"


# ---------------------------------------------------------------- the saved history


def database(work: Path) -> Path:
    return work / "data/boltty/history.sqlite3"


def connect(path: Path) -> sqlite3.Connection:
    connection = sqlite3.connect(path, timeout=5)
    connection.execute("PRAGMA secure_delete=ON")
    return connection


def template(suite: Suite) -> Path:
    """An empty history file as this build's own server creates it, made once per run."""
    path = suite.work / "template.sqlite3"
    if path.exists():
        return path
    with suite.window() as win:
        source = database(win.work)

        def made() -> bool:
            if not source.exists():
                return False
            with connect(source) as connection:
                return connection.execute("PRAGMA user_version").fetchone()[0] >= 1

        need(wait(made, 15), "the server made no history file")
        copy = sqlite3.connect(path)
        with connect(source) as connection:
            connection.backup(copy)
        copy.execute("DELETE FROM commands")
        copy.commit()
        copy.close()
    return path


def columns(path: Path) -> list[str]:
    connection = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)
    try:
        return [row[1] for row in connection.execute("PRAGMA table_info(commands)")]
    finally:
        connection.close()


def add_rows(path: Path, home: Path, rows: list[Row], output: str = "") -> None:
    """Adds `rows` as one finished session; each started its age plus 5 s ago, so an age never ticks over during a
    check that reads it at once. With the masked column, the rows in MASKED get 1."""
    now = int(time.time() * 1000)
    marking = "masked" in columns(path)
    connection = connect(path)
    with connection:
        session = connection.execute(
            "INSERT INTO sessions (started_at, ended_at, host, version) VALUES (?, ?, 'gate', 'gate')",
            (now - 4 * DAY * 1000, now - 1000),
        ).lastrowid
        connection.executemany(
            "INSERT INTO commands (session_id, tab_id, started_at, cwd, actor, command, exit_code, duration_ms,"
            " complete, output, output_truncated) VALUES (?, 't0', ?, ?, ?, ?, ?, 5, 1, ?, 0)",
            [
                (session, now - (age + 5) * 1000, str(home / folder), actor, command, code,
                 output if command == DELETED else "")
                for command, folder, age, code, actor in rows
            ],
        )
        if marking:
            connection.executemany(
                "UPDATE commands SET masked = ? WHERE command = ?",
                [(int(command in MASKED), command) for command, *_ in rows],
            )
    connection.close()


def saved(path: Path) -> list[tuple[str, str, str]]:
    """Every saved row as (command, cwd, actor), oldest first."""
    connection = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)
    try:
        return connection.execute("SELECT command, cwd, actor FROM commands ORDER BY started_at, id").fetchall()
    finally:
        connection.close()


def folders(home: Path) -> None:
    make_repo(home / "R", "main")
    (home / "R/sub").mkdir(exist_ok=True)
    git(home / "R", "worktree", "add", "-q", "-b", "side", str(home / "R-wt"))
    (home / "O").mkdir(exist_ok=True)


@contextmanager
def history_window(
    suite: Suite,
    rows: list[Row] | None = FIXTURE,
    start: str = "R",
    config: dict | None = None,
    files: dict[str, str] | None = None,
    output: str = "",
    prepare: Callable[[Path], None] | None = None,
    prompt: bool = True,
    extra_env: dict[str, str] | None = None,
) -> Iterator[PaneWindow]:
    """A window whose first shell is in ~/`start`, with `rows` saved before it starts (None: no file placed).
    `prepare(path)` may change or lock the placed file."""
    source = template(suite) if rows is not None else None
    folder = suite.folder()
    home = folder / "scale-1/home"

    def before(work: Path) -> None:
        folders(work / "home")
        if start != "HIH":
            (work / "home/start-dir").write_text(str(work / "home" / start), encoding="utf-8")
        for name in ("fish/config.fish",):
            if files and name in files:
                (work / "config/fish").mkdir(parents=True, exist_ok=True)
                (work / "config" / name).write_text(files[name], encoding="utf-8")
        if source is not None and rows is not None:
            target = database(work)
            target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
            os.chmod(target.parent, 0o700)
            shutil.copyfile(source, target)
            os.chmod(target, 0o600)
            add_rows(target, home, rows, output)
            if prepare:
                prepare(target)

    plain = {name: text for name, text in (files or {}).items() if not name.startswith("fish/")}
    win = PaneWindow(folder, suite.app, config or {}, fault=suite.fault, keep=suite.keep, files=plain,
                     before_start=before, extra_env=extra_env)
    try:
        pane = win.pane_of(0)
        need(wait(lambda: win.cwd(pane).endswith("/" + start), 20), f"the first shell is not in ~/{start}")
        if prompt:
            need(wait(win.at_prompt, 20), "the command input takes the keys")
        time.sleep(1.0)
        yield win
    finally:
        win.close()
        if not suite.keep:
            shutil.rmtree(folder, ignore_errors=True)


# ---------------------------------------------------------------- the panel and the shell


def panel(win: PaneWindow) -> dict | None:
    return win.line_of("history-panel")


def of(win: PaneWindow, key: str):
    line = panel(win)
    return line.get(key) if line else None


def rows(win: PaneWindow) -> list[dict]:
    return win.lines_of("history-row")


def commands(win: PaneWindow) -> list[str]:
    return [str(row.get("command")) for row in rows(win)]


def row_for(win: PaneWindow, command: str) -> dict:
    return need(next((row for row in rows(win) if row.get("command") == command), None),
                f"no row {command!r} in {commands(win)[:8]}")


def selected(win: PaneWindow) -> int | None:
    return next((index for index, row in enumerate(rows(win)) if row.get("selected")), None)


def opens(win: PaneWindow, seconds: float = 3) -> None:
    need(wait(lambda: panel(win), seconds), "no history panel")
    time.sleep(0.8)


def open_panel(win: PaneWindow, typed: str = "") -> None:
    """`typed` into the input, then Ctrl+R and the panel."""
    if typed:
        type_input(win, typed)
    win.key("ctrl+r")
    opens(win)


def close_panel(win: PaneWindow) -> None:
    win.key("Escape")
    need(wait(lambda: panel(win) is None, 3), "Esc does not close the panel")
    time.sleep(0.3)


def no_panel(win: PaneWindow, expect: Expect, label: str = "", seconds: float = 1.5) -> None:
    time.sleep(seconds)
    expect.that(panel(win) is None, f"{label}the panel opened")


def search(win: PaneWindow, query: str) -> None:
    """Replaces the field's text with `query` and waits for the list to follow."""
    win.key("ctrl+a", "BackSpace")
    if query:
        win.type(query)
    need(wait(lambda: of(win, "query") == query, 3), f"the field holds {of(win, 'query')!r}, not {query!r}")
    time.sleep(0.8)


def lists(win: PaneWindow, expect: Expect, label: str, want: list[str]) -> None:
    wait(lambda: commands(win) == want, 3)
    expect.equal(label, commands(win), want)


def scope_to(win: PaneWindow, scope: str) -> None:
    for _ in range(4):
        if of(win, "scope") == scope:
            time.sleep(0.6)
            return
        win.key("alt+s")
        time.sleep(0.5)
    raise Fail(f"Alt+S never reaches {scope!r} (it shows {of(win, 'scope')!r})")


def type_input(win: PaneWindow, text: str) -> None:
    win.type(text)
    need(wait(lambda: win.input_text() == text, 5), f"the input holds {win.input_text()!r}")
    time.sleep(0.3)


def input_is(win: PaneWindow, expect: Expect, want: str, label: str = "the input") -> None:
    wait(lambda: win.input_text() == want, 3)
    expect.equal(label, win.input_text(), want)


def screen_of(win: PaneWindow) -> str:
    return win.pane_text(win.pane_of(win.workspace().get("active") or 0))


def printed(win: PaneWindow, line: str, seconds: float = 5) -> bool:
    """Whether a line of the pane's text is exactly `line`."""
    return bool(wait(lambda: any(text.strip() == line for text in screen_of(win).split("\n")), seconds))


def blocks(win: PaneWindow) -> list[str]:
    """The commands of the active pane's blocks, oldest first, from the server."""
    pane = win.pane_of(win.workspace().get("active") or 0)
    return [str(block.get("command")) for block in pane_api.blocks(win, pane)]


def run_input(win: PaneWindow, command: str) -> None:
    """Runs `command` from the input and waits for the next prompt."""
    need(wait(win.at_prompt, 10), "the command input takes the keys")
    type_input(win, command)
    count = len(blocks(win))
    win.key("Return")
    need(wait(lambda: len(blocks(win)) > count, 10), f"{command!r} did not run")
    need(wait(win.at_prompt, 15), "no prompt after the command")
    time.sleep(1.0)


def agent_runs(win: PaneWindow, command: str, name: str = "probe-agent") -> None:
    """An agent client pastes `command` into the first pane and presses Enter."""
    pane = win.pane_of(0)
    win.owner.call(3, "permission_set", tab_id=pane, allow_agent=True)
    agent = Conn(win.work / "window.sock")
    agent.call(4, "hello", client_name=name)
    count = len(blocks(win))
    agent.call(4, "paste", tab_id=pane, text=command)
    agent.call(4, "send_key", tab_id=pane, key="Enter")
    need(wait(lambda: len(blocks(win)) > count, 10), f"the agent's {command!r} did not run")
    time.sleep(1.5)


def probe(win: PaneWindow, seconds: float = 5) -> str | None:
    """What the stand-in saved, or None when it did not run."""
    path = win.home / "probe.out"
    wait(path.exists, seconds)
    time.sleep(0.3)
    return path.read_text(encoding="utf-8") if path.exists() else None


def password_read(win: PaneWindow) -> None:
    need(wait(win.at_prompt, 10), "the command input takes the keys")
    win.type(PASSWORD_READ)
    win.key("Return")
    need(wait(lambda: win.command_input()["aside"] == "secret", 10), f"no secret aside: {win.command_input()}")
    time.sleep(0.5)


def password_got(win: PaneWindow) -> bytes | None:
    path = win.home / "pw.out"
    wait(path.exists, 5)
    time.sleep(0.2)
    return path.read_bytes() if path.exists() else None


def reverse_search(win: PaneWindow, expect: Expect, label: str) -> None:
    expect.that(wait(lambda: "(reverse-i-search)" in screen_of(win), 5),
                f"{label}: no reverse-i-search on the screen")


# ---------------------------------------------------------------- setup checks


def f1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        path = database(win.work)
        expect.equal("saved rows", [row[0] for row in saved(path)], [row[0] for row in sorted(
            FIXTURE, key=lambda row: -row[2])])
        with connect(path) as connection:
            sessions = connection.execute("SELECT count(*) FROM sessions WHERE host != 'gate'").fetchone()[0]
        expect.that(sessions >= 1, "the server did not open the placed file")


def classic(suite: Suite, **options):
    options.setdefault("config", {"command_input": "classic"})
    return history_window(suite, rows=None, start="HIH", prompt=False, **options)


def classic_ctrl_r(win: PaneWindow) -> None:
    time.sleep(1.5)
    win.type("cargo 5")
    time.sleep(0.5)
    win.key("ctrl+r")


def zsh_window(suite: Suite, rc: str, config: dict | None = None):
    return history_window(suite, rows=None, start="HIH", config=config, files={".zshrc": rc},
                          extra_env={"SHELL": "/bin/zsh"}, prompt=bool(not config))


def fish_window(suite: Suite, config: dict | None = None, rc: str = FISH_CONFIG):
    """A window whose shell is fish; by default with the stand-in bound to Ctrl+R: it saves the command line it was
    given."""
    return history_window(suite, rows=None, start="HIH", config=config, files={"fish/config.fish": rc},
                          extra_env={"SHELL": "/usr/bin/fish"}, prompt=False)


def fish_gets_it(win: PaneWindow, expect: Expect, label: str) -> None:
    """Types a line, presses Ctrl+R and checks the stand-in in fish was given exactly that line."""
    time.sleep(2.5)
    win.type("cargo 5")
    time.sleep(0.7)
    win.key("ctrl+r")
    path = win.home / "fish.out"
    wait(path.exists, 5)
    time.sleep(0.3)
    got = path.read_text(encoding="utf-8").strip() if path.exists() else None
    expect.equal(f"{label}: fish's stand-in got", got, "cargo 5")


def f2(suite: Suite, expect: Expect) -> None:
    with classic(suite, files={"bashrc-extra": BASH_PROBE}) as win:
        classic_ctrl_r(win)
        expect.equal("bash stand-in", probe(win), "cargo 5")
    with zsh_window(suite, ZSH_PROBE, {"command_input": "classic"}) as win:
        classic_ctrl_r(win)
        expect.equal("zsh stand-in", probe(win), "cargo 5")
    with fish_window(suite, {"command_input": "classic"}) as win:
        fish_gets_it(win, expect, "fish stand-in")
    if FZF.exists():
        with classic(suite, files={"bashrc-extra": f". {FZF}\n"}) as win:
            classic_ctrl_r(win)
            expect.that(wait(lambda: "> cargo 5" in screen_of(win), 8), "fzf did not open with the typed line")


def lock(path: Path) -> sqlite3.Connection:
    """An exclusive lock on the history file that no reader gets past, held until the connection closes."""
    holder = sqlite3.connect(path, isolation_level=None, check_same_thread=False)
    holder.execute("PRAGMA locking_mode=EXCLUSIVE")
    holder.execute("BEGIN EXCLUSIVE")
    holder.execute("COMMIT")
    holder.execute("SELECT count(*) FROM commands").fetchone()
    return holder


def f3(suite: Suite, expect: Expect) -> None:
    path = suite.work / "lock-check.sqlite3"
    shutil.copyfile(template(suite), path)
    holder = lock(path)
    try:
        reader = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=0.2)
        try:
            reader.execute("SELECT count(*) FROM commands").fetchone()
            expect.that(False, "a second reader got past the lock")
        except sqlite3.OperationalError as error:
            expect.that("locked" in str(error), f"the reader failed with {error}")
        finally:
            reader.close()
    finally:
        holder.close()


def f4(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        run_input(win, f"export GATE_TOKEN={TOKEN}")
        path = database(win.work)
        wait(lambda: any("GATE_TOKEN" in row[0] for row in saved(path)), 5)
        found = [row[0] for row in saved(path) if "GATE_TOKEN" in row[0]]
        expect.that(found and all("****" in command and TOKEN not in command for command in found),
                    f"saved as {found}")


def f5(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        agent_runs(win, "echo zzagentf5")
        path = database(win.work)
        wait(lambda: any(row[0] == "echo zzagentf5" for row in saved(path)), 5)
        expect.equal("saved as", [row[2] for row in saved(path) if row[0] == "echo zzagentf5"], ["probe-agent"])


def f6(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        password_read(win)
        win.key("ctrl+r")
        win.type("pw1")
        win.key("Return")
        expect.equal("the read got", password_got(win), b"\x12pw1")


# ---------------------------------------------------------------- the panel


CARGO = [TEST, BUILD, WATCH, TREE, GREP]
EVERYTHING = [TEST, STATUS, STARS, LOOP_SHOWN, PYTHON3, BUILD, WATCH, TREE, JOURNAL, GREP]


def terminal_size(win: PaneWindow) -> tuple:
    info = win.owner.call(3, "terminal_info", tab_id=win.pane_of(0))
    return info.get("rows"), info.get("cols")


def hp1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        type_input(win, "cargo")
        before, size = screen_of(win), terminal_size(win)
        open_panel(win)
        expect.equal("the field", of(win, "query"), "cargo")
        lists(win, expect, "rows", CARGO)
        expect.equal("footer", of(win, "footer"), f"5 found · {HIDDEN} with hidden secrets not listed")
        expect.equal("terminal size", terminal_size(win), size)
        expect.equal("the shell's screen", screen_of(win), before)


def hp2(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win)
        lists(win, expect, "rows", EVERYTHING)


def hp3(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win)
        for query, want in (("Cargo", [GREP]), ("gix cargo", [TREE]), ("crgbd", [BUILD]),
                            ("ct", [TEST, PYTHON3, WATCH, TREE, JOURNAL, GREP])):
            search(win, query)
            lists(win, expect, repr(query), want)


def row_is(expect: Expect, row: dict, label: str, **want) -> None:
    expect.equal(label, {key: row.get(key) for key in want}, want)


def hp4(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "cargo")
        row_is(expect, row_for(win, TEST), "the test row", exit=101, folder="~/R", ago="2m", times=3,
               agent=None, selected=True)
        detail = str(of(win, "detail"))
        expect.that(TEST in detail and "Last run 2m ago in ~/R · exit 101" in detail, f"detail: {detail!r}")
        search(win, "jq")
        lists(win, expect, "'jq'", [LOOP_SHOWN])
        detail = str(of(win, "detail"))
        expect.that(LOOP in detail, f"the loop's detail: {detail!r}")


def hp5(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "cargo")
        expect.equal("first scope", of(win, "scope"), "Everywhere")
        win.key("alt+s")
        wait(lambda: of(win, "scope") == "This repository", 3)
        expect.equal("after one Alt+S", of(win, "scope"), "This repository")
        lists(win, expect, "This repository", CARGO)
        row_is(expect, row_for(win, TEST), "repository test row", times=2)
        win.key("alt+s")
        wait(lambda: of(win, "scope") == "This folder", 3)
        lists(win, expect, "This folder", [TEST, TREE, GREP])
        win.key("alt+s")
        wait(lambda: of(win, "scope") == "Everywhere", 3)
        expect.equal("after three", of(win, "scope"), "Everywhere")
        scope_to(win, "This folder")
        close_panel(win)
        open_panel(win)
        expect.equal("reopened", of(win, "scope"), "This folder")
        close_panel(win)
        win.key("ctrl+c")
        win.open_tab("O")
        open_panel(win, "cargo")
        scope_to(win, "This folder")
        lists(win, expect, "in O, This folder", [TEST])
        row_is(expect, row_for(win, TEST), "O's test row", exit=0, times=1)
        close_panel(win)
        win.restart_window()
        win.key("ctrl+c")
        time.sleep(0.5)
        open_panel(win)
        expect.equal("a new window", of(win, "scope"), "Everywhere")


def hp6(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "cargo")
        win.key("alt+f")
        lists(win, expect, "Alt+F", [BUILD, TREE, GREP])
        win.key("alt+f")
        lists(win, expect, "Alt+F again", CARGO)
        win.key("alt+a")
        lists(win, expect, "Alt+A", [TEST, CLIPPY, BUILD, WATCH, TREE, GREP])
        row_is(expect, row_for(win, TEST), "test row with agents", times=4)
        row_is(expect, row_for(win, CLIPPY), "clippy row", agent=CLAUDE)


def at_row(win: PaneWindow, index: int) -> bool:
    return selected(win) == index


def hp7(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        type_input(win, "cargo")
        win.key("Left", "Left")
        open_panel(win)
        last = len(rows(win)) - 1
        expect.equal("at open", selected(win), 0)
        for key, want in (("ctrl+r", 1), ("Up", 2), ("Down", 1), ("Down", 0), ("Down", 0)):
            win.key(key)
            wait(partial(at_row, win, want), 2)
            expect.equal(f"after {key}", selected(win), want)
        for _ in range(last + 3):
            win.key("Up")
        time.sleep(0.5)
        expect.equal("past the oldest", selected(win), last)
        close_panel(win)
        input_is(win, expect, "cargo")
        win.type("X")
        input_is(win, expect, "carXgo", "typing after Esc")


def pick(win: PaneWindow, command: str) -> None:
    """Moves the selection with Up and Down to the row holding `command`."""
    want = next((i for i, row in enumerate(rows(win)) if row.get("command") == command), None)
    if want is None:  # index 0 is the newest row, so a plain truth test would turn it away
        raise Fail(f"no row {command!r} in {commands(win)[:8]}")
    for _ in range(40):
        now = selected(win)
        if now == want:
            return
        win.key("Up" if now is None or now < want else "Down")
        time.sleep(0.2)
    raise Fail(f"the selection never reaches {command!r}")


def takes(win: PaneWindow, expect: Expect, key: str, command: str, label: str) -> None:
    """`key` on the selected row puts `command` in the input and runs nothing."""
    count, before = len(blocks(win)), screen_of(win)
    if key == "double":
        box = row_for(win, command.replace("\n", " ⏎ "))["box"]
        win.move(box[0] + box[2] // 3, box[1] + box[3] // 2)
        time.sleep(0.2)
        win.x("click", "--repeat", "2", "--delay", "80", "1")
    else:
        win.key(key)
    expect.that(wait(lambda: panel(win) is None, 3), f"{label}: the panel stays open")
    input_is(win, expect, command, f"{label}: the input")
    time.sleep(2)
    expect.equal(f"{label}: blocks run", len(blocks(win)), count)
    expect.equal(f"{label}: the shell's screen", screen_of(win), before)


def hp8(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "cargo")
        pick(win, BUILD)
        takes(win, expect, "Return", BUILD, "Enter")
        win.key("ctrl+z")
        input_is(win, expect, "cargo", "after one Ctrl+Z")
        open_panel(win)
        box = row_for(win, TREE)["box"]
        win.click_box(box)
        time.sleep(0.8)
        expect.that(panel(win) is not None, "one click closed the panel")
        expect.that(row_for(win, TREE).get("selected"), "one click does not select")
        close_panel(win)
        open_panel(win)
        takes(win, expect, "double", TREE, "double click")


def hp9(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "git status")
        pick(win, STATUS)
        count = len(blocks(win))
        win.key("ctrl+Return")
        wait(lambda: len(blocks(win)) > count, 8)
        time.sleep(2)
        expect.equal("run", blocks(win)[count:], [STATUS])


def hp10(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        before, count = screen_of(win), len(blocks(win))
        open_panel(win)
        win.type("abc")
        win.key("ctrl+c", "ctrl+d", "ctrl+l")
        if panel(win) is None:
            open_panel(win)
        search(win, "zzznomatch")
        win.key("Return")
        time.sleep(2)
        expect.equal("the shell's screen", screen_of(win), before)
        expect.equal("blocks", len(blocks(win)), count)


def hp11(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win)
        search(win, "rsync")
        for scope, texts in (("This folder", ("No command matches in this folder.", "Alt+S searches more widely.")),
                             ("Everywhere", ("No command matches", "Erase a word to see more."))):
            scope_to(win, scope)
            empty = str(of(win, "empty"))
            for text in texts:
                expect.that(text in empty, f"{scope}: {text!r} not in {empty!r}")
            expect.equal(f"{scope}: rows", commands(win), [])


# ---------------------------------------------------------------- secrets, agents, sources


def hs1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win)
        for query in ("export", "Bearer", "API_TOKEN"):
            search(win, query)
            lists(win, expect, repr(query), [])
            expect.that(f"{HIDDEN} with hidden secrets not listed" in str(of(win, "footer")),
                        f"footer: {of(win, 'footer')!r}")
        search(win, "find '")
        lists(win, expect, "the user's own stars", [STARS])


def panel_text(win: PaneWindow, mark: int) -> str:
    """Everything the record said about the panel since line `mark`."""
    return "\n".join(str(line) for line in win.records()[mark:]
                     if str(line.get("name", "")).startswith("history-"))


def hs2(suite: Suite, expect: Expect) -> None:
    for label, config, seeded in (("saved history", {}, FIXTURE), ("history off", {"history": False}, None)):
        with history_window(suite, rows=seeded, config=config) as win:
            run_input(win, f"export GATE_TOKEN={TOKEN}")
            mark = len(win.records())
            open_panel(win)
            expect.that(not any("GATE_TOKEN" in command for command in commands(win)),
                        f"{label}: listed {commands(win)[:4]}")
            search(win, TOKEN[4:14])
            lists(win, expect, f"{label}: a piece of the token", [])
            search(win, "GATE")
            lists(win, expect, f"{label}: its name", [])
            count = (HIDDEN if seeded else 0) + 1
            expect.that(f"{count} with hidden secrets not listed" in str(of(win, "footer")),
                        f"{label}: footer {of(win, 'footer')!r}, want {count} hidden")
            text = panel_text(win, mark)
            expect.that(TOKEN not in text, f"{label}: the token is in the panel's record")


def marked(path: Path, part: str) -> list[int]:
    """The masked values of the saved commands that hold `part`."""
    connection = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)
    try:
        query = "SELECT masked FROM commands WHERE instr(command, ?) > 0 ORDER BY started_at, id"
        return [row[0] for row in connection.execute(query, (part,))]
    finally:
        connection.close()


def hs3(suite: Suite, expect: Expect) -> None:
    stars = "echo '********' # zzown"
    with history_window(suite, rows=None) as win:
        run_input(win, f"export GATE_TOKEN={TOKEN}")
        run_input(win, stars)
        path = database(win.work)
        wait(lambda: any(row[0] == stars for row in saved(path)), 5)
        need("masked" in columns(path), "the history file has no masked column")
        expect.equal("masked, the token's export", marked(path, "GATE_TOKEN"), [1])
        expect.equal("masked, the typed stars", marked(path, "zzown"), [0])
        open_panel(win)
        search(win, "zzown")
        lists(win, expect, "the typed stars", [stars])
        search(win, "GATE")
        lists(win, expect, "the token's export", [])


# The layout of a history file made before the masked column (user_version 1).
OLD_SCHEMA = """
CREATE TABLE sessions (
  id INTEGER PRIMARY KEY, started_at INTEGER NOT NULL, ended_at INTEGER, host TEXT NOT NULL,
  version TEXT NOT NULL
);
CREATE TABLE commands (
  id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  tab_id TEXT NOT NULL, started_at INTEGER NOT NULL, cwd TEXT, actor TEXT NOT NULL, command TEXT,
  exit_code INTEGER, duration_ms INTEGER, complete INTEGER NOT NULL, output TEXT NOT NULL,
  output_truncated INTEGER NOT NULL
);
CREATE TABLE agent_events (
  id INTEGER PRIMARY KEY, session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  at INTEGER NOT NULL, agent TEXT NOT NULL, tab_id TEXT, action TEXT NOT NULL, detail TEXT NOT NULL,
  result TEXT, command_id INTEGER REFERENCES commands(id) ON DELETE CASCADE
);
CREATE INDEX commands_started ON commands(started_at);
CREATE INDEX commands_session ON commands(session_id);
CREATE INDEX agent_events_at ON agent_events(at);
CREATE INDEX agent_events_command ON agent_events(command_id);
CREATE INDEX agent_events_open ON agent_events(session_id, tab_id) WHERE command_id IS NULL;
CREATE VIRTUAL TABLE commands_fts USING fts5(command, output, content='commands', content_rowid='id');
CREATE TRIGGER commands_fts_insert AFTER INSERT ON commands BEGIN
  INSERT INTO commands_fts(rowid, command, output) VALUES (new.id, new.command, new.output);
END;
CREATE TRIGGER commands_fts_delete AFTER DELETE ON commands BEGIN
  INSERT INTO commands_fts(commands_fts, rowid, command, output) VALUES ('delete', old.id, old.command, old.output);
END;
CREATE TRIGGER commands_fts_update AFTER UPDATE OF command, output ON commands BEGIN
  INSERT INTO commands_fts(commands_fts, rowid, command, output) VALUES ('delete', old.id, old.command, old.output);
  INSERT INTO commands_fts(rowid, command, output) VALUES (new.id, new.command, new.output);
END;
PRAGMA user_version = 1;
"""
PLAIN, SEVEN, EIGHT = "echo zzplain", "ls " + "*" * 7, "echo " + "*" * 8
OLD_ROWS: list[Row] = [
    (PLAIN, "R", 3 * MINUTE, 0, "you"),
    (SEVEN, "R", 4 * MINUTE, 0, "you"),
    (EIGHT, "R", 5 * MINUTE, 0, "you"),
    (EXPORT, "R", 6 * MINUTE, 0, "you"),
    (CURL, "R", 7 * MINUTE, 0, "you"),
]


def old_file(path: Path, home: Path) -> None:
    """Replaces the placed file with one of the old layout holding OLD_ROWS."""
    path.unlink()
    connection = sqlite3.connect(path)
    connection.execute("PRAGMA journal_mode=WAL")
    connection.executescript(OLD_SCHEMA)
    connection.close()
    os.chmod(path, 0o600)
    add_rows(path, home, OLD_ROWS)


def hs4(suite: Suite, expect: Expect) -> None:
    def prepare(path: Path) -> None:
        old_file(path, path.parents[2] / "home")

    with history_window(suite, rows=[], prepare=prepare) as win:
        path = database(win.work)
        expect.that(wait(lambda: "masked" in columns(path), 10), "the old file got no masked column")
        if "masked" in columns(path):
            got = [marked(path, command) for command, *_ in OLD_ROWS]
            expect.equal("masked after the upgrade", got, [[0], [0], [1], [1], [1]])
        open_panel(win)
        lists(win, expect, "listed", [PLAIN, SEVEN])
        expect.that("3 with hidden secrets not listed" in str(of(win, "footer")), f"footer: {of(win, 'footer')!r}")


def hg1(suite: Suite, expect: Expect) -> None:
    for label, config, seeded in (("saved history", {}, FIXTURE), ("history off", {"history": False}, None)):
        with history_window(suite, rows=seeded, config=config) as win:
            agent_runs(win, "echo zzagent-hg1")
            open_panel(win)
            search(win, "zzagent-hg1")
            lists(win, expect, f"{label}: before Alt+A", [])
            win.key("alt+a")
            lists(win, expect, f"{label}: after Alt+A", ["echo zzagent-hg1"])
            if commands(win):
                expect.equal(f"{label}: marked", rows(win)[0].get("agent"), "probe-agent")


def hg2(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        run_input(win, "echo zzboth-hg2")
        agent_runs(win, "echo zzboth-hg2")
        open_panel(win)
        search(win, "zzboth-hg2")
        lists(win, expect, "listed", ["echo zzboth-hg2"])
        row_is(expect, row_for(win, "echo zzboth-hg2"), "yours", times=1, agent=None)
        win.key("alt+a")
        time.sleep(0.8)
        row_is(expect, row_for(win, "echo zzboth-hg2"), "with agents", times=2)


def hw1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        for _ in range(2):
            run_input(win, "true # zzhw1")
        time.sleep(2)
        open_panel(win)
        search(win, "zzhw1")
        lists(win, expect, "rows", ["true # zzhw1"])
        row_is(expect, row_for(win, "true # zzhw1"), "runs", times=2)


def hw2(suite: Suite, expect: Expect) -> None:
    with history_window(suite, rows=None, config={"history": False}) as win:
        run_input(win, "echo zzonly-window")
        open_panel(win)
        expect.equal("note", of(win, "note"), NOTE_OFF)
        lists(win, expect, "rows", ["echo zzonly-window"])
        expect.that(not database(win.work).exists(), "a history file was made")


def field_follows(win: PaneWindow, expect: Expect, letter: str, label: str) -> None:
    started = time.monotonic()
    win.x("type", "--delay", "0", letter)
    ok = wait(lambda: str(of(win, "query")).endswith(letter), 3, 0.02)
    took = time.monotonic() - started
    expect.that(ok and took <= 0.5, f"{label}: {letter!r} shown after {took:.2f} s" if ok else
                f"{label}: {letter!r} never shown")


def hw3(suite: Suite, expect: Expect) -> None:
    holders: list[sqlite3.Connection] = []
    try:
        with history_window(suite, prepare=lambda path: holders.append(lock(path))) as win:
            run_input(win, "echo zzlockwin")
            win.key("ctrl+r")
            need(wait(lambda: panel(win), 1.0, 0.02), "no panel within 1 s while the file is locked")
            field_follows(win, expect, "e", "while the read waits")
            wait(lambda: of(win, "note") == NOTE_LOCKED, 3)
            expect.equal("note", of(win, "note"), NOTE_LOCKED)
            search(win, "zzlockwin")
            lists(win, expect, "this window's command", ["echo zzlockwin"])
    finally:
        for holder in holders:
            holder.close()


def hw4(suite: Suite, expect: Expect) -> None:
    bulk: list[Row] = [(f"echo bulk-{i:06d}", "R", 60 + i, 0, "you") for i in range(99999)]
    bulk.append(("echo zzoldest-qx", "R", 80 * DAY, 0, "you"))
    with history_window(suite, rows=bulk) as win:
        time.sleep(3)
        started = time.monotonic()
        win.key("ctrl+r")
        need(wait(lambda: panel(win), 2), "no panel")
        field_follows(win, expect, "b", "while loading")
        expect.that(wait(lambda: rows(win), 2) and time.monotonic() - started <= 3, "rows came too late")
        search(win, "zzoldest-qx")
        wait(lambda: commands(win) == ["echo zzoldest-qx"], 5)
        expect.equal("the oldest command", commands(win), ["echo zzoldest-qx"])


# ---------------------------------------------------------------- saved control characters


CONTROL_ROWS: list[Row] = [*FIXTURE, (CONTROL_COMMAND, "R", MINUTE, 0, "you")]


def control_row(win: PaneWindow, expect: Expect) -> None:
    search(win, "touch PWNED")
    need(wait(lambda: len(rows(win)) == 1, 3), f"rows {commands(win)}")
    shown_text = str(rows(win)[0].get("command"))
    expect.that(not any(c for c in shown_text if not c.isprintable()), f"drawn raw: {shown_text!r}")
    expect.that(all(c in shown_text for c in PICTURES), f"no marks: {shown_text!r}")


def nothing_pwned(win: PaneWindow, expect: Expect) -> None:
    expect.that(not list(win.home.rglob("PWNED")), "the file PWNED was made")


def hc1(suite: Suite, expect: Expect) -> None:
    with history_window(suite, rows=CONTROL_ROWS) as win:
        open_panel(win)
        control_row(win, expect)
        takes(win, expect, "Return", STRIPPED, "Enter")
        nothing_pwned(win, expect)


def hc2(suite: Suite, expect: Expect) -> None:
    with history_window(suite, rows=CONTROL_ROWS) as win:
        open_panel(win)
        search(win, "touch PWNED")
        count = len(blocks(win))
        win.key("ctrl+Return")
        wait(lambda: len(blocks(win)) > count, 8)
        time.sleep(2)
        expect.equal("run", blocks(win)[count:], [STRIPPED])
        nothing_pwned(win, expect)


def hc3(suite: Suite, expect: Expect) -> None:
    with history_window(suite, rows=CONTROL_ROWS, config={"command_input": "classic"}, prompt=False) as win:
        time.sleep(2)
        count = len(blocks(win))
        win.palette_run("Search history")
        opens(win)
        search(win, "touch PWNED")
        win.key("Return")
        time.sleep(2.5)
        expect.equal("run before the user's Enter", blocks(win)[count:], [])
        win.key("Return")
        wait(lambda: len(blocks(win)) > count, 8)
        time.sleep(1.5)
        expect.equal("run after it", blocks(win)[count:], [STRIPPED])
        nothing_pwned(win, expect)


# ---------------------------------------------------------------- delete


def delete_window(suite: Suite, **options):
    return history_window(suite, rows=[*FIXTURE, *DELETE_ROWS], output="zzoutqx9c41\n", **options)


def question(count: int) -> str:
    return (f"Delete all {count} saved runs of this command? Shift+Delete again deletes; "
            "any other key keeps them.")


def asks(win: PaneWindow, expect: Expect, count: int) -> bool:
    win.key("shift+Delete")
    wait(lambda: question(count) in str(of(win, "detail")), 3)
    return expect.that(question(count) in str(of(win, "detail")), f"detail: {of(win, 'detail')!r}")


def hd1(suite: Suite, expect: Expect) -> None:
    with delete_window(suite) as win:
        path = database(win.work)
        before = saved(path)
        open_panel(win)
        search(win, "zzdelqx9c41")
        for key in ("Down", "k", "Escape"):
            if not asks(win, expect, 3):
                break
            query = of(win, "query")
            win.key(key)
            wait(lambda: "Delete all" not in str(of(win, "detail")), 3)
            expect.that(panel(win) is not None, f"{key} closed the panel")
            expect.that("Delete all" not in str(of(win, "detail")), f"{key} did not cancel")
            expect.equal(f"{key}: the field", of(win, "query"), query)
        time.sleep(1)
        expect.equal("saved rows", saved(path), before)


def hd2(suite: Suite, expect: Expect) -> None:
    with delete_window(suite) as win:
        path = database(win.work)
        run_input(win, DELETED)
        wait(lambda: sum(row[0] == DELETED for row in saved(path)) == 4, 8)
        kept = [row for row in saved(path) if row[0] != DELETED]
        open_panel(win)
        search(win, "zzdelqx9c41")
        if not asks(win, expect, 4):
            return
        win.key("shift+Delete")
        wait(lambda: not any(row[0] == DELETED for row in saved(path)), 5)
        time.sleep(2)
        left = saved(path)
        expect.equal("runs of the command left", sum(row[0] == DELETED for row in left), 0)
        expect.equal("every other row", [row for row in left if row[0] != DELETED], kept)
        for file in (path, Path(f"{path}-wal"), Path(f"{path}-shm")):
            data = file.read_bytes() if file.exists() else b""
            for word in DELETED_WORDS:
                expect.that(word not in data, f"{word.decode()} is still in {file.name}")
        close_panel(win)
        open_panel(win)
        search(win, "zzdelqx9c41")
        lists(win, expect, "reopened", [])
        search(win, "zzkeepqx9c41")
        lists(win, expect, "the neighbour", [KEPT])


def mark_newer(path: Path) -> None:
    connection = connect(path)
    connection.execute("PRAGMA user_version = 99")
    connection.commit()
    connection.close()


def hd3(suite: Suite, expect: Expect) -> None:
    with delete_window(suite, prepare=mark_newer) as win:
        path = database(win.work)
        before = saved(path)
        open_panel(win)
        search(win, "zzdelqx9c41")
        need(rows(win), "the newer file's rows are not listed")
        win.key("shift+Delete")
        time.sleep(1)
        win.key("shift+Delete")
        time.sleep(2)
        said = " ".join(str(of(win, key)) for key in ("note", "detail", "footer")) + win.notice()
        expect.that("newer" in said, f"no message naming a newer Boltty: {said!r}")
        expect.equal("saved rows", saved(path), before)


# ---------------------------------------------------------------- which Ctrl+R


def bound(suite: Suite, rc: str = BASH_PROBE, config: dict | None = None):
    return history_window(suite, config=config, files={"bashrc-extra": rc})


def handed_over(win: PaneWindow, expect: Expect, line: str, label: str = "the stand-in got") -> None:
    expect.equal(label, probe(win), line)
    no_panel(win, expect)


def hk1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        before = screen_of(win)
        open_panel(win)
        time.sleep(1)
        expect.equal("the shell's screen", screen_of(win), before)


def hk2(suite: Suite, expect: Expect) -> None:
    with bound(suite) as win:
        count = len(blocks(win))
        type_input(win, "cargo 5")
        win.key("ctrl+r")
        handed_over(win, expect, "cargo 5")
        expect.that(win.command_input()["takes_keys"] is False, f"the input: {win.command_input()}")
        expect.equal("blocks run", len(blocks(win)), count)
        win.key("Return")
        expect.that(printed(win, "picked"), "Enter did not run the stand-in's line")
        need(wait(win.at_prompt, 10), "the input does not come back")
        input_is(win, expect, "")


def hk3(suite: Suite, expect: Expect) -> None:
    if not FZF.exists():
        print("SKIP HK3: fzf's key bindings are not on this machine", flush=True)
        return
    with bound(suite, f". {FZF}\n") as win:
        type_input(win, "cargo")
        win.key("ctrl+r")
        expect.that(wait(lambda: any(line.strip().startswith("> cargo") for line in screen_of(win).split("\n")), 8),
                    "fzf did not open with the query cargo")
        no_panel(win, expect)


def hk4(suite: Suite, expect: Expect) -> None:
    with bound(suite, "bind '\"\\C-r\": \"zzmacro\"'\n") as win:
        type_input(win, "echo hk4 ")
        win.key("ctrl+r")
        no_panel(win, expect)
        win.key("Return")
        expect.that(printed(win, "hk4 zzmacro"), "the macro did not follow the typed line")


def hk5(suite: Suite, expect: Expect) -> None:
    with bound(suite, "bind '\"\\C-r\": beginning-of-line'\n") as win:
        count = len(blocks(win))
        type_input(win, "cargo 5")
        win.key("ctrl+r")
        no_panel(win, expect)
        win.type("echo ")
        time.sleep(0.5)
        win.key("Return")
        expect.that(printed(win, "cargo 5"), "the typed line was not handed to the shell's own key")
        # A line that ran is echoed on the screen too, so the blocks say what ran: only "echo cargo 5".
        wait(lambda: len(blocks(win)) > count, 5)
        expect.equal("what ran", blocks(win)[count:], ["echo cargo 5"])


def hk6(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        run_input(win, "__p() { printf %s \"$READLINE_LINE\" > ~/probe.out; }; bind -x '\"\\C-r\": __p'")
        type_input(win, "cargo 5")
        win.key("ctrl+r")
        handed_over(win, expect, "cargo 5")
        win.key("ctrl+c")
        need(wait(win.at_prompt, 10), "Ctrl+C gives no prompt with the input")
        run_input(win, "bind -r '\\C-r'; bind '\"\\C-r\": reverse-search-history'")
        open_panel(win)


def hk7(suite: Suite, expect: Expect) -> None:
    with zsh_window(suite, ZSH_RC) as win:
        open_panel(win, "cargo")
    with zsh_window(suite, ZSH_PROBE) as win:
        type_input(win, "cargo 5")
        win.key("ctrl+r")
        handed_over(win, expect, "cargo 5")


def hk8(suite: Suite, expect: Expect) -> None:
    with bound(suite) as win:
        win.type("echo a")
        win.key("shift+Return")
        win.type("echo b")
        input_is(win, expect, "echo a\necho b")
        before = screen_of(win)
        open_panel(win)
        expect.equal("the stand-in got", probe(win, 1), None)
        expect.equal("the shell's screen", screen_of(win), before)


def hk9(suite: Suite, expect: Expect) -> None:
    with bound(suite) as win:
        win.set_clipboard("a\tb")
        win.key("ctrl+shift+v")
        input_is(win, expect, "a\tb")
        win.key("ctrl+r")
        handed_over(win, expect, "a\tb")


def hk10(suite: Suite, expect: Expect) -> None:
    with bound(suite) as win:
        count = len(blocks(win))
        type_input(win, "touch RAN")
        win.key("ctrl+r")
        need(probe(win) is not None, "the stand-in did not run")
        win.key("ctrl+c")
        need(wait(win.at_prompt, 10), "Ctrl+C gives no prompt with the input")
        time.sleep(1)
        expect.that(not list(win.home.rglob("RAN")), "the handed-over line ran")
        input_is(win, expect, "")
        expect.that("touch RAN" not in blocks(win)[count:], "the handed-over line is a block")


def hk11(suite: Suite, expect: Expect) -> None:
    rc = "PS1='nested$ '\n" + BASH_PROBE
    with history_window(suite, files={"probe.rc": rc}) as win:
        type_input(win, "bash --rcfile ~/probe.rc")
        win.key("Return")
        need(wait(lambda: not win.at_prompt(), 5), "the nested bash did not start")
        need(wait(win.at_prompt, 10), "the input does not serve the nested bash")
        time.sleep(1.5)
        type_input(win, "cargo 5")
        win.key("ctrl+r")
        handed_over(win, expect, "cargo 5", "the nested bash's stand-in got")


def hk12(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        password_read(win)
        win.key("ctrl+r")
        no_panel(win, expect)
        win.type("pw1")
        win.key("Return")
        expect.equal("the read got", password_got(win), b"\x12pw1")


def hk13(suite: Suite, expect: Expect) -> None:
    for command in ("rawprog", "rawprog2 --alt", AGENT):
        with history_window(suite) as win:
            program: Program = win.start(command)
            mark = program.mark()
            win.key("ctrl+r")
            expect.equal(f"{command} got", program.got_since(mark, 0, 1.5), b"\x12")
            no_panel(win, expect, f"{command}: ", 0.2)


def hk14(suite: Suite, expect: Expect) -> None:
    with history_window(suite, config={"command_input": "classic"}, prompt=False) as win:
        time.sleep(2)
        win.key("ctrl+r")
        reverse_search(win, expect, "classic bash")
        no_panel(win, expect, "classic bash: ")


def hk17(suite: Suite, expect: Expect) -> None:
    with fish_window(suite, rc=FISH_DEFAULT) as win:
        need(wait(win.at_prompt, 20), "the command input does not take the keys over fish")
        time.sleep(2)
        before = screen_of(win)
        open_panel(win)
        time.sleep(1)
        expect.equal("fish's default binding: the shell's screen", screen_of(win), before)
        expect.that(not (win.home / "fish.out").exists(), "fish's default binding: the stand-in ran")
    with fish_window(suite) as win:
        need(wait(win.at_prompt, 20), "the command input does not take the keys over fish")
        fish_gets_it(win, expect, "fish with its binding changed")
        no_panel(win, expect, "fish with its binding changed: ")


def hk15(suite: Suite, expect: Expect) -> None:
    with bound(suite) as win:
        before = screen_of(win)
        win.palette_run("Search history")
        opens(win)
        expect.equal("the stand-in got", probe(win, 1), None)
        expect.equal("the shell's screen", screen_of(win), before)


def hk16(suite: Suite, expect: Expect) -> None:
    for take in ("Return", "ctrl+Return"):
        with history_window(suite) as win:
            program = win.start("rawprog")
            mark = program.mark()
            win.palette_run("Search history")
            opens(win)
            win.key(take)
            expect.equal(f"{take}: the program got", program.got_since(mark), b"")
        with history_window(suite) as win:
            password_read(win)
            win.palette_run("Search history")
            opens(win)
            win.key(take)
            time.sleep(2)
            expect.that(not (win.home / "pw.out").exists(), f"{take}: the panel sent a line to the password read")
            if panel(win) is not None:
                close_panel(win)
            win.type("pw1")
            win.key("Return")
            expect.equal(f"{take}: the read got", password_got(win), b"pw1")


# ---------------------------------------------------------------- the setting


def written(win: PaneWindow, key: str, value: object) -> bool:
    return win.config_values().get(key) == value


def removed(win: PaneWindow, key: str) -> bool:
    return key not in win.config_values()


def setting_row(win: PaneWindow) -> tuple[dict, list[dict]]:
    win.open_settings("Terminal")
    return need(win.settings_row("history_ctrl_r"), "no row history_ctrl_r on the Terminal page")


def hy1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        line, controls = setting_row(win)
        expect.equal("default", line.get("default"), "panel_unless_bound")
        expect.equal("value, as the row shows it", line.get("value"), CTRL_R_OPTIONS[0])
        labels = [str(c.get("label")) for c in controls]
        for label in CTRL_R_OPTIONS:
            expect.that(label in labels, f"no option {label!r} in {labels}")
        chosen = [c.get("label") for c in controls if c.get("checked")]
        expect.equal("chosen", chosen, [CTRL_R_OPTIONS[0]])
        for label, want in ((CTRL_R_OPTIONS[1], "panel"), (CTRL_R_OPTIONS[2], "shell")):
            option = next((c for c in controls if c.get("label") == label), None)
            if option is None:
                continue
            win.click_control(option)
            wait(partial(written, win, "history_ctrl_r", want), 5)
            expect.equal(f"{label}: the config file", win.config_values().get("history_ctrl_r"), want)
            time.sleep(1)
            line, controls = need(win.settings_row("history_ctrl_r"), "the row is gone after a change")
            expect.equal(f"{label}: the row shows", line.get("value"), label)
        reset = next((c for c in controls if str(c.get("label", "")).startswith("Reset")), None)
        if reset is None:
            expect.that(False, "no Reset to default after a change")
        else:
            win.click_control(reset)
            wait(partial(removed, win, "history_ctrl_r"), 5)
            expect.that(removed(win, "history_ctrl_r"), "Reset leaves the key in the config file")


def hy2(suite: Suite, expect: Expect) -> None:
    with bound(suite, config={"history_ctrl_r": "panel"}) as win:
        open_panel(win, "cargo 5")
        expect.equal("the stand-in got", probe(win, 1), None)


def hy3(suite: Suite, expect: Expect) -> None:
    with history_window(suite, config={"history_ctrl_r": "shell"}) as win:
        win.key("ctrl+r")
        reverse_search(win, expect, "setting shell")
        no_panel(win, expect)


def hy4(suite: Suite, expect: Expect) -> None:
    with bound(suite, config={"history_ctrl_r": "panel"}) as win:
        _, controls = setting_row(win)
        reset = need(next((c for c in controls if str(c.get("label", "")).startswith("Reset")), None),
                     "no Reset to default")
        win.click_control(reset)
        wait(lambda: "history_ctrl_r" not in win.config_values(), 5)
        expect.that("history_ctrl_r" not in win.config_values(), "the key stays in the config file")
        win.key("Escape")
        need(wait(win.at_prompt, 5), "the input does not come back after Settings")
        time.sleep(1)
        type_input(win, "cargo 5")
        win.key("ctrl+r")
        handed_over(win, expect, "cargo 5")


# ---------------------------------------------------------------- header, buttons, key line, this server only


# The sample history of mockups/history-server-filter.html: command, folder under HOME (R is the repository, "." is
# HOME), minutes ago, exit, server, actor. The two secrets are stored masked.
WORK, LONG_NAME = "work", "build-runner-nightly-arm64"
PYTEST, SCRIPT = "uv run pytest tests -q", "python3 scripts/gate.py"
SERVERS: list[tuple[str, str, int, int, str, str]] = [
    (TEST, "R", 2, 101, "main", "you"),
    (STATUS, "R", 4, 0, WORK, "you"),
    (CURL, ".", 6, 0, WORK, "you"),
    (EXPORT, "R", 10, 0, "main", "you"),
    (CLIPPY, "R", 11, 0, WORK, CLAUDE),
    (BUILD, "R", 26, 0, WORK, "you"),
    (TEST, "R", 30, 0, WORK, "you"),
    (STATUS, "R", 40, 0, "main", "you"),
    (SCRIPT, "R", 90, 1, "main", "you"),
    (PYTEST, "O", 180, 0, WORK, "you"),
    (WATCH, "R/sub", 300, 130, WORK, "you"),
    (TREE, "R", 1440, 0, "main", "you"),
    (JOURNAL, ".", 2880, 0, "main", "you"),
    # Not in the drawing: a command with two runs that are both this server's.
    (JOURNAL, ".", 4320, 0, "main", "you"),
]
ALL_SERVERS = [TEST, STATUS, BUILD, SCRIPT, PYTEST, WATCH, TREE, JOURNAL]
MAIN_ONLY = [TEST, STATUS, SCRIPT, TREE, JOURNAL]
KEYS = ["Enter to the input", "Ctrl+Enter run", "Ctrl+R older", "Alt+S scope", "Alt+F failed", "Alt+A agents",
        "Shift+Del delete", "Esc close"]
KEYS_SERVERS = [*KEYS[:6], "Alt+V this server", *KEYS[6:]]
SCOPE_NAMES = ["Everywhere", "This repository", "This folder"]
THIS_SERVER = "This server only"


def fill_servers(rename: dict[str, str]) -> Callable[[Path], None]:
    """Puts SERVERS in the placed history file, each run with its server; `rename` changes a server's name."""

    def prepare(path: Path) -> None:
        home = path.parents[2] / "home"
        add_rows(path, home, [(command, folder, ago * MINUTE, code, actor)
                              for command, folder, ago, code, _, actor in SERVERS])
        connection = connect(path)
        with connection:
            for command, folder, ago, _, server, _ in SERVERS:
                connection.execute(
                    "UPDATE commands SET instance = ? WHERE command = ? AND cwd = ? AND started_at ="
                    " (SELECT started_at FROM commands WHERE command = ? AND cwd = ? ORDER BY ABS(started_at - ?)"
                    " LIMIT 1)",
                    (rename.get(server, server), command, str(home / folder), command, str(home / folder),
                     int(time.time() * 1000) - (ago * MINUTE + 5) * 1000),
                )
        connection.close()

    return prepare


@contextmanager
def server_window(suite: Suite, rename: dict[str, str] | None = None) -> Iterator[PaneWindow]:
    """A window of server `main` whose history holds SERVERS."""
    with history_window(suite, rows=[], prepare=fill_servers(rename or {})) as win:
        yield win


def buttons_of(win: PaneWindow, label: str) -> dict | None:
    """The drawn control labelled `label` on the panel's screen."""
    controls = (win.screen("history-panel") or {}).get("controls", [])
    return next((c for c in controls if c.get("label") == label and any(c.get("box") or [])), None)


def press(win: PaneWindow, label: str) -> None:
    win.click_box(need(buttons_of(win, label), f"no button {label!r}")["box"])
    time.sleep(0.8)


def pressed(win: PaneWindow, label: str) -> object:
    control = buttons_of(win, label)
    return None if control is None else bool(control.get("checked"))


def inked(image, box: list[int]) -> int:
    """Pixels inside `box` that differ clearly from its commonest colour: a drawn label, not an empty rectangle."""
    left, top, width, height = box
    crop = image[top + 3:top + height - 3, left + 3:left + width - 3].reshape(-1, 3)
    if crop.size == 0:
        return 0
    colours, counts = np.unique(crop, axis=0, return_counts=True)
    ground = colours[counts.argmax()]
    return int((np.abs(crop - ground).sum(axis=1) > 60).sum())


def drawn(win: PaneWindow, expect: Expect, labels: list[str]) -> None:
    """Each button's box holds ink, and so does the header left of the first scope button (the word History) and the
    card below the search field (the key line)."""
    image = win.shot("history-ink")
    for label in labels:
        control = buttons_of(win, label)
        if not expect.that(control, f"no button {label!r}"):
            continue
        count = inked(image, control["box"])
        expect.that(count >= 15, f"{label!r} is drawn with {count} pixels of text")
    card = popover_box(win)
    first = buttons_of(win, SCOPE_NAMES[0])
    field = buttons_of(win, "Search history")
    if card and first and field:
        header = [card[0] + 6, first["box"][1], first["box"][0] - card[0] - 12, first["box"][3]]
        expect.that(header[2] > 6 and inked(image, header) >= 15, "nothing is drawn where the header says History")
        bottom = field["box"][1] + field["box"][3]
        below = [card[0] + 3, bottom, card[2] - 6, card[1] + card[3] - bottom]
        expect.that(below[3] > 8 and inked(image, below) >= 60, "no key line is drawn under the search field")
    else:
        expect.that(False, f"no panel, scope switcher or search field: {bool(card)}, {bool(first)}, {bool(field)}")


def popover_box(win: PaneWindow) -> list[int] | None:
    latest = {line.get("index", 0): line.get("box") for line in win.records()
              if line.get("record") == "surface" and line.get("name") == "popover"}
    return next((box for _, box in sorted(latest.items()) if box and any(box)), None)


def times_of(win: PaneWindow) -> dict[str, int]:
    return {str(row.get("command")): row.get("times") for row in rows(win)}


def names_of(win: PaneWindow) -> dict[str, object]:
    """Each row's server name as drawn, None where the row names none."""
    return {str(row.get("command")): row.get("server") for row in rows(win)}


def row_text(win: PaneWindow, command: str) -> str:
    control = buttons_of(win, command)
    return str((control or {}).get("keys"))


def alt_v(win: PaneWindow) -> None:
    win.key("alt+v")
    time.sleep(0.8)


def hb1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win)
        expect.equal("title", of(win, "title"), "History")
        for label in SCOPE_NAMES:
            expect.equal(f"{label!r} pressed", pressed(win, label), label == "Everywhere")
        for label in ("Hide failed", "Agents' too"):
            expect.equal(f"{label!r} pressed", pressed(win, label), False)
        expect.equal("a button for this server, with one server", buttons_of(win, THIS_SERVER), None)
        expect.equal("key line", of(win, "keys"), KEYS)
        drawn(win, expect, [*SCOPE_NAMES, "Hide failed", "Agents' too"])


def hb2(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "cargo")
        win.key("Up", "Up")
        time.sleep(0.5)
        for label, want in (("This repository", [TEST, BUILD, WATCH, TREE, GREP]),
                            ("This folder", [TEST, TREE, GREP]), ("Everywhere", CARGO)):
            press(win, label)
            expect.equal(f"{label}: scope", of(win, "scope"), label)
            for other in SCOPE_NAMES:
                expect.equal(f"{label}: {other!r} pressed", pressed(win, other), other == label)
            lists(win, expect, f"{label}: rows", want)
            expect.equal(f"{label}: the newest match is selected", selected(win), 0)
        press(win, "This folder")
        win.type("tree")
        wait(lambda: of(win, "query") == "cargotree", 3)
        expect.equal("the field takes the keys after a click", of(win, "query"), "cargotree")
        for _ in range(4):
            win.key("BackSpace")
        time.sleep(0.6)
        win.key("alt+s")
        time.sleep(0.8)
        expect.equal("Alt+S presses the next scope", pressed(win, "Everywhere"), True)


def hb3(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win, "cargo")
        for label, key, on in (("Hide failed", "alt+f", [BUILD, TREE, GREP]),
                               ("Agents' too", "alt+a", [TEST, CLIPPY, BUILD, WATCH, TREE, GREP])):
            win.key("Up")
            time.sleep(0.4)
            press(win, label)
            expect.equal(f"{label}: pressed", pressed(win, label), True)
            lists(win, expect, f"{label}: rows", on)
            expect.equal(f"{label}: the newest match is selected", selected(win), 0)
            press(win, label)
            expect.equal(f"{label}: released", pressed(win, label), False)
            lists(win, expect, f"{label}: rows after", CARGO)
            win.key(key)
            time.sleep(0.8)
            expect.equal(f"{key}: the button is pressed", pressed(win, label), True)
            win.key(key)
            time.sleep(0.8)
        press(win, "Agents' too")
        win.type("x")
        wait(lambda: of(win, "query") == "cargox", 3)
        expect.equal("the field takes the keys after a click", of(win, "query"), "cargox")


def hv1(suite: Suite, expect: Expect) -> None:
    with history_window(suite) as win:
        open_panel(win)
        expect.equal("servers", of(win, "servers"), False)
        expect.equal("the button", buttons_of(win, THIS_SERVER), None)
        expect.equal("key line", of(win, "keys"), KEYS)
        lists(win, expect, "rows", EVERYTHING)
        expect.equal("rows naming a server", {k: v for k, v in names_of(win).items() if v}, {})
        expect.that(not any("· on " in str(c.get("keys")) for c in (win.screen("history-panel") or {}).get(
            "controls", [])), "a row's text names a server")
        alt_v(win)
        lists(win, expect, "Alt+V changes nothing: rows", EVERYTHING)
        expect.equal("Alt+V: this_server", of(win, "this_server"), False)
        expect.that("this server only" not in str(of(win, "status")), f"status: {of(win, 'status')!r}")


def hv2(suite: Suite, expect: Expect) -> None:
    with server_window(suite) as win:
        open_panel(win)
        lists(win, expect, "rows", ALL_SERVERS)
        expect.equal("servers", of(win, "servers"), True)
        expect.equal("the button", pressed(win, THIS_SERVER), False)
        expect.equal("key line", of(win, "keys"), KEYS_SERVERS)
        expect.equal("footer", of(win, "footer"), "8 found · 2 with hidden secrets not listed")
        expect.equal("status", of(win, "status"), "Everywhere · 8 found · 2 with hidden secrets not listed")
        expect.equal("rows naming a server", names_of(win), {
            TEST: None, STATUS: WORK, BUILD: WORK, SCRIPT: None, PYTEST: WORK, WATCH: WORK, TREE: None, JOURNAL: None})
        for command, want in ((TEST, "101 · ~/R · 2m · ×2"), (STATUS, "0 · ~/R · 4m · ×2 · on work"),
                              (BUILD, "0 · ~/R · 26m · on work"), (TREE, "0 · ~/R · 1d")):
            expect.equal(f"{command}: the row's text", row_text(win, command), want)
        expect.that(" · on " not in str(of(win, "detail")), f"main's row: {of(win, 'detail')!r}")
        search(win, "status")
        expect.that(str(of(win, "detail")).endswith("Last run 4m ago in ~/R · exit 0 · on work"),
                    f"the line under the list: {of(win, 'detail')!r}")
        search(win, "")
        win.key("alt+a")
        time.sleep(0.8)
        expect.equal("an agent's row from another server", row_text(win, CLIPPY),
                     "0 · ~/R · 11m · Claude Code · on work")
        drawn(win, expect, [*SCOPE_NAMES, "Hide failed", "Agents' too", THIS_SERVER])


def hv3(suite: Suite, expect: Expect) -> None:
    with server_window(suite) as win:
        open_panel(win)
        for how, turn in (("Alt+V", alt_v), ("the button", lambda w: press(w, THIS_SERVER))):
            turn(win)
            lists(win, expect, f"{how}: rows", MAIN_ONLY)
            expect.equal(f"{how}: pressed", pressed(win, THIS_SERVER), True)
            expect.equal(f"{how}: this_server", of(win, "this_server"), True)
            expect.equal(f"{how}: status", of(win, "status"),
                         "Everywhere · 5 found · 1 with hidden secrets not listed · this server only")
            expect.equal(f"{how}: runs counted", times_of(win), {TEST: 1, STATUS: 1, SCRIPT: 1, TREE: 1, JOURNAL: 2})
            expect.equal(f"{how}: the row of this server's run", row_text(win, STATUS), "0 · ~/R · 40m")
            expect.equal(f"{how}: rows naming a server", {k: v for k, v in names_of(win).items() if v}, {})
            turn(win)
            lists(win, expect, f"{how} again: rows", ALL_SERVERS)
            expect.equal(f"{how} again: pressed", pressed(win, THIS_SERVER), False)


def hv4(suite: Suite, expect: Expect) -> None:
    with server_window(suite) as win:
        open_panel(win)
        alt_v(win)
        scope_to(win, "This folder")
        win.key("alt+f")
        lists(win, expect, "This folder, hide failed, this server: rows", [STATUS, TREE])
        expect.equal("status", of(win, "status"),
                     "This folder · 2 found · 1 with hidden secrets not listed · last run succeeded · this server only")
        win.key("alt+f")
        win.key("alt+a")
        time.sleep(0.8)
        expect.that(CLIPPY not in commands(win), f"another server's agent run is listed: {commands(win)}")
        alt_v(win)
        scope_to(win, "Everywhere")
        expect.that(CLIPPY in commands(win), f"the switch off and Alt+A on: no agent row: {commands(win)}")


def hv5(suite: Suite, expect: Expect) -> None:
    from gate_sessions_p1 import second_window

    with server_window(suite) as win:
        open_panel(win)
        alt_v(win)
        close_panel(win)
        open_panel(win)
        expect.equal("kept after the panel closes", of(win, "this_server"), True)
        lists(win, expect, "kept: rows", MAIN_ONLY)
        close_panel(win)
        other = second_window(win)
        need(wait(other.at_prompt, 20), "the second window's input takes the keys")
        open_panel(other)
        expect.equal("a new window starts with it off", of(other, "this_server"), False)


def nothing(win: PaneWindow, expect: Expect, query: str, want: str) -> None:
    search(win, query)
    wait(lambda: of(win, "empty") == want, 3)
    expect.equal(f"nothing found for {query!r}", of(win, "empty"), want)
    expect.equal(f"{query!r}: rows", commands(win), [])


def hv6(suite: Suite, expect: Expect) -> None:
    with server_window(suite) as win:
        open_panel(win)
        alt_v(win)
        nothing(win, expect, "pytest", "No command matches on this server.\nAlt+V searches every server.")
        nothing(win, expect, "zzzz", "No command matches\nErase a word to see more.")
        scope_to(win, "This folder")
        nothing(win, expect, "build", "No command matches in this folder on this server.\nAlt+V searches every server.")
        nothing(win, expect, "pytest", "No command matches in this folder.\nAlt+S searches more widely.")
        search(win, "")
        scope_to(win, "This repository")
        nothing(win, expect, "watch",
                "No command matches in this repository on this server.\nAlt+V searches every server.")


def question_for(win: PaneWindow, query: str) -> str:
    search(win, query)
    win.key("shift+Delete")
    wait(lambda: str(of(win, "detail")).startswith("Delete "), 5)
    asked = str(of(win, "detail"))
    win.key("Escape")
    time.sleep(0.5)
    return asked


def hv7(suite: Suite, expect: Expect) -> None:
    everywhere = ("Delete all 2 saved runs of this command, on every server? Shift+Delete again deletes; any other key "
                  "keeps them.")
    with server_window(suite) as win:
        open_panel(win)
        expect.equal("runs on both servers", question_for(win, "status"), everywhere)
        expect.equal("two runs on this server", question_for(win, "journalctl"),
                     "Delete all 2 saved runs of this command? Shift+Delete again deletes; any other key keeps them.")
        expect.equal("one run", question_for(win, "tree"),
                     "Delete the 1 saved run of this command? Shift+Delete again deletes; any other key keeps it.")
        alt_v(win)
        expect.equal("the switch on", question_for(win, "status"), everywhere)
        search(win, "status")
        win.key("shift+Delete")
        time.sleep(0.8)
        win.key("shift+Delete")
        path = database(win.work)
        wait(lambda: not any(row[0] == STATUS for row in saved(path)), 5)
        expect.equal("runs of it left, every server", [row for row in saved(path) if row[0] == STATUS], [])


def hv8(suite: Suite, expect: Expect) -> None:
    with server_window(suite, {WORK: LONG_NAME}) as win:
        open_panel(win)
        expect.equal("the row's name", names_of(win).get(STATUS), "build-runner\u2026")
        expect.equal("the row's text", row_text(win, STATUS), "0 · ~/R · 4m · ×2 · on build-runner\u2026")
        search(win, "status")
        expect.that(str(of(win, "detail")).endswith(f"exit 0 · on {LONG_NAME}"),
                    f"the line under the list: {of(win, 'detail')!r}")


@contextmanager
def remote_scene(suite: Suite, host_work: list[str], here_work: list[str]):
    """A window on another host, as the remote history gate makes it: the rows of the commands in `host_work` in the
    host's history are another server's, and those in `here_work` in this computer's file."""
    sys.path.insert(0, str(HERE.parent / "remote"))
    import gate_remote_history as remote_history
    from gate_remote_window import Suite as RemoteSuite

    far = RemoteSuite(argparse.Namespace(fault=suite.fault, keep=suite.keep, app=suite.app, server=None, cli=None))
    first = far.host
    try:
        # A host whose login shell is bash, as each of the remote history gate's checks has it.
        far.host = remote_history.new_host(far, "h1", far.server)
        scene = remote_history.Scene(far)
        for path, names in ((scene.there, host_work), (scene.here, here_work)):
            connection = connect(path)
            with connection:
                for name in names:
                    connection.execute("UPDATE commands SET instance = 'work' WHERE command = ?", (name,))
            connection.close()
        yield remote_history, scene
    finally:
        if far.host is not first:
            first.close()
        far.close()


def hr1(suite: Suite, expect: Expect) -> None:
    with remote_scene(suite, ["echo host-only-7m"], []) as (remote_history, scene):
        win = scene.b
        remote_history.open_panel(win)
        line = remote_history.panel(win)
        expect.equal("servers", line.get("servers"), True)
        names = {row["command"]: row.get("server") for row in remote_history.rows(win)}
        expect.equal("rows naming a server", names, {
            "echo host-ran-9p": None, "echo host-only-7m": "work", "echo on-both-2x": None,
            "echo host-keeps-5t": None})
        win.key("alt+v")
        time.sleep(1.0)
        expect.equal("Alt+V: rows", sorted(remote_history.listed(win)),
                     sorted(["echo host-ran-9p", "echo on-both-2x", "echo host-keeps-5t"]))
        expect.equal("Alt+V: this_server", remote_history.panel(win).get("this_server"), True)


def hr2(suite: Suite, expect: Expect) -> None:
    with remote_scene(suite, [], ["echo here-only-4k", "echo on-both-2x"]) as (remote_history, scene):
        win = scene.b
        remote_history.open_panel(win)
        line = remote_history.panel(win)
        expect.equal("servers: the host has one, whatever this computer's file holds", line.get("servers"), False)
        expect.equal("key line", line.get("keys"), KEYS)
        controls = (win.screen("history-panel") or {}).get("controls", [])
        expect.equal("the button", [c for c in controls if c.get("label") == THIS_SERVER and any(c.get("box"))], [])


CHECKS = {
    "F1": ("history-file", f1), "F2": ("shell-stand-ins", f2), "F3": ("lock", f3), "F4": ("token-masked", f4),
    "F5": ("agent-actor", f5), "F6": ("password-read", f6),
    "HP1": ("open", hp1), "HP2": ("empty-search", hp2), "HP3": ("matching", hp3), "HP4": ("rows", hp4),
    "HP5": ("scopes", hp5), "HP6": ("filters", hp6), "HP7": ("moving", hp7), "HP8": ("enter", hp8),
    "HP9": ("ctrl-enter", hp9), "HP10": ("keys-stay", hp10), "HP11": ("no-match", hp11),
    "HS1": ("masked-rows", hs1), "HS2": ("secret-this-window", hs2), "HS3": ("masked-column", hs3),
    "HS4": ("old-file", hs4), "HG1": ("agent-hidden", hg1),
    "HG2": ("agent-count", hg2), "HW1": ("counted-once", hw1), "HW2": ("history-off", hw2),
    "HW3": ("locked", hw3), "HW4": ("large", hw4), "HC1": ("controls-enter", hc1),
    "HC2": ("controls-run", hc2), "HC3": ("controls-classic", hc3), "HD1": ("delete-asks", hd1),
    "HD2": ("delete-all", hd2), "HD3": ("delete-newer", hd3),
    "HK1": ("default-binding", hk1), "HK2": ("bound-bash", hk2), "HK3": ("fzf", hk3), "HK4": ("macro", hk4),
    "HK5": ("readline-function", hk5), "HK6": ("bound-later", hk6), "HK7": ("zsh", hk7),
    "HK8": ("two-lines", hk8), "HK9": ("tab", hk9), "HK10": ("nothing-runs", hk10),
    "HK11": ("served-program", hk11), "HK12": ("password", hk12), "HK13": ("programs", hk13),
    "HK14": ("classic-bash", hk14), "HK15": ("palette", hk15), "HK16": ("palette-over-program", hk16),
    "HK17": ("fish", hk17),
    "HY1": ("setting", hy1), "HY2": ("always-panel", hy2), "HY3": ("always-shell", hy3),
    "HY4": ("reset", hy4),
    "HB1": ("header", hb1), "HB2": ("scope-buttons", hb2), "HB3": ("switch-buttons", hb3),
    "HV1": ("one-server", hv1), "HV2": ("two-servers", hv2), "HV3": ("this-server", hv3),
    "HV4": ("with-scope-and-switches", hv4), "HV5": ("per-window", hv5), "HV6": ("nothing-here", hv6),
    "HV7": ("delete-everywhere", hv7), "HV8": ("long-name", hv8),
    "HR1": ("another-host", hr1), "HR2": ("another-host-one-server", hr2),
}
FAULTS = (
    "history-enter-runs", "history-ignores-binding", "history-handover-enter", "history-grabs-programs",
    "history-fish-unreported", "history-lists-secrets", "history-hides-by-stars", "history-shows-agents", "history-starts-in-repository", "history-ranks-matches",
    "history-counts-twice", "history-reads-on-draw-thread", "history-presses-keys",
    "history-delete-leaves-text", "history-delete-one-run",
    "history-buttons-dead", "history-server-ignored", "history-server-unmarked", "history-server-always",
    "history-server-delete-silent",
)


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"gate-history-panel: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, arguments.fault, arguments.keep, "hp")
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish("gate-history-panel")


if __name__ == "__main__":
    sys.exit(main())
