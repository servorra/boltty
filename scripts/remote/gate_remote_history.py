#!/usr/bin/env python3
"""Remote history gate: in a remote window the history panel (Ctrl+R) is the other machine's, for reading and deleting.

Usage: gate_remote_history.py --app BOLTTY --old-server BOLTTY_SERVER [--fault NAME] [--only RH1,RH4] [--show] [--keep]

The host is gate_remote_window.py's: a private sshd on 127.0.0.1 whose forced command gives the remote side a home,
runtime folder and history file of its own. The local window A and its server have theirs in the run's folder. Both
history files are filled after their servers made them; no history file of the user's is opened. OLD_SERVER is a
boltty-server that cannot give its saved history over the link (2.6.4 or earlier). --show prints what each panel lists.

Saved before the panels open (the same command stands in both files, so a mix-up shows in its count):
  this machine   `echo here-only-4k` 1 run, `echo on-both-2x` 2 runs
  the host       `echo host-only-7m` 1 run, `echo on-both-2x` 3 runs, `echo host-keeps-5t` 1 run
and `echo host-ran-9p` is run in the remote window's own shell.

Expected values, fixed before the build: a remote window lists and deletes the host's saved history only and never
reads or writes this machine's file, also when the host's server is older, does not answer or cannot be reached.
Commands of the open panes that the window already has may still be listed in those cases.
  RH1 remote-lists-host     the remote window's panel lists exactly host-ran-9p x1, host-only-7m x1, on-both-2x x3 and
                            host-keeps-5t x1, and no note; here-only-4k is not there
  RH2 remote-deletes-host   Shift+Delete on on-both-2x asks "Delete all 3 saved runs of this command?" (the host's
                            count; this machine has 2); again: the host's file has no run of it and no byte of its
                            text, its other rows are unchanged, this machine's file has the same rows as before, and
                            the panel no longer lists it
  RH3 local-unchanged       with the remote window open, A's panel lists exactly here-only-4k x1 and on-both-2x x2;
                            Shift+Delete twice on on-both-2x removes those 2 runs here and changes nothing on the host
  RH4 older-server          against OLD_SERVER, a server from before 2.6.6: 5 s after the window connected no notice stands
                            in it and its command input has read no saved commands; the panel then lists nothing but host-ran-9p, with the note "gate runs an
                            older Boltty: its saved history can't be shown here."; Shift+Delete twice there says "Not
                            deleted: gate runs an older Boltty." and changes neither file
  RH5 link-lost             the panel open on on-both-2x when the link goes down: Shift+Delete twice says "Not deleted:
                            gate's saved history can't be reached." and changes neither file; the panel closed and
                            opened again has the note "gate's saved history can't be reached now." and neither
                            here-only-4k nor on-both-2x x2 (this machine's count)
  RH6 no-answer             the host's server stopped (SIGSTOP) with the link up: Ctrl+R gives RH5's note within 20 s
                            and lists neither of those
  RH7 file-untouched        a remote window with no local window or server beside it, this machine's file filled before:
                            after Ctrl+R, a search, a delete on the host, a command and Ctrl+R again, the file is byte
                            for byte the same, has no -wal, -shm or -journal beside it, and was never opened (inotify)
  RH8 repository-by-host    ~/R is a git repository on the host and an empty folder as this window sees it (a mount of
                            its own): with the shell in ~/R, Alt+S goes to "This repository", which lists repo-in-4r
                            (run in ~/R/sub) and not repo-out-6q (run in ~/O)
  RH9 host-has-limits       a stand-in answers for the host's saved history (stand_in_server.py), the panel opened anew
                            for each; the window's own run of host-ran-9p uses up its share of the limits first:
                              pages of 1,000 short runs for ever: 100,000 runs in all, "100000 found", loaded in 20 s
                              pages of 100 runs of 30,000 letters for ever: as many as 16 MiB of command, folder, actor
                              and instance name hold, to the run
                              pages of 10 runs, 1.5 s each, for ever: loaded 19 to 26 s after Ctrl+R, 10 runs a page
                              a folder of 4,097 bytes, an actor and an instance name of 257: left out; a folder of 4,096
                              and an actor of 256: listed; no page asked after it
                              each of these with the note "Only the newest N commands saved on gate are listed."
                              3 runs, then an empty page with a next: 2 pages asked, that note with 3
                              3 runs, then 2 with the same next as before: 2 pages asked, all 5 listed, no note
                              one answer of 9 MiB: RH5's note, nothing of it listed
                              a refusal of 5,000 letters: the first 200 and an ellipsis in the note
                            and the window is still connected after all of them
  RH10 closed-stops         pages of 1 s each for ever: after the second is asked Esc closes the panel; no history_saved
                            or history_folders comes later than 0.5 s after it is gone, for 5 s; the same with 400
                            folders to look up and Esc during the first of those questions; then the panel opens and
                            lists as in RH1

Planted faults (BOLTTY_CONTROL_FAULT), each with every check that must FAIL; the others PASS on a finished build:
  remote-history-local-list        a remote window reads this machine's file        RH1 RH2 RH4 RH5 RH6 RH7 RH8
  remote-history-local-delete      a remote window deletes in this machine's file   RH2 RH4 RH5 RH7
  remote-history-old-silent        an older server's missing history is not said    RH4
  remote-history-lost-silent       a lost link or missing answer is not said        RH5 RH6
  remote-history-lost-local        a failed read falls back to this machine's file  RH5 RH6
  remote-history-local-repository  the repository is looked up on this machine      RH8
  remote-history-endless           all the host sends is taken, for as long as it does     RH9
  remote-history-reads-on          a closed panel's read goes on                    RH10
  history-delete-one-run           only the shown run is deleted                    RH2 RH3 RH7

Prints "PASS RHn name" or "FAIL RHn name: why" per check, then "gate-remote-history: PASS" (exit 0) or
"gate-remote-history: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import os
import signal
import sqlite3
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for folder in (HERE, SCRIPTS, SCRIPTS / "history-panel", SCRIPTS / "window-chrome", SCRIPTS / "side-tabs"):
    sys.path.insert(0, str(folder))
from boltty_config_xml import mark_logo_shown, write
from boltty_gate_app import pin_binaries
from gate_history_panel import HOUR, MINUTE, Row, add_rows, saved
from gate_remote_window import (
    Host,
    LocalWindow,
    Remote,
    RemoteWindow,
    Suite,
    cli_window,
    landmark_lines,
    need_value,
    shown,
)
from pane_gate_kit import Expect, take_lock, wait
from side_window import make_repo
from stand_in_server import Pages, StandIn

GATE = "gate-remote-history"
HERE_ONLY, HOST_ONLY = "echo here-only-4k", "echo host-only-7m"
BOTH, HOST_KEEPS, HOST_RAN = "echo on-both-2x", "echo host-keeps-5t", "echo host-ran-9p"
BOTH_WORD = b"on-both-2x"
REPO_IN, REPO_OUT = "echo repo-in-4r", "echo repo-out-6q"
REPO_ROWS: list[Row] = [(REPO_OUT, "O", 2 * HOUR, 0, "you"), (REPO_IN, "R/sub", HOUR, 0, "you")]
OLD_NOTE = "gate runs an older Boltty: its saved history can't be shown here."
OLD_DELETE = "Not deleted: gate runs an older Boltty."
LOST_NOTE = "gate's saved history can't be reached now."
LOST_DELETE = "Not deleted: gate's saved history can't be reached."
HERE_ROWS: list[Row] = [
    (BOTH, ".", 5 * HOUR, 0, "you"),
    (BOTH, ".", 4 * HOUR, 0, "you"),
    (HERE_ONLY, ".", 10 * MINUTE, 0, "you"),
]
HOST_ROWS: list[Row] = [
    (HOST_KEEPS, ".", 6 * HOUR, 0, "you"),
    (BOTH, ".", 3 * HOUR, 0, "you"),
    (BOTH, ".", 2 * HOUR, 0, "you"),
    (BOTH, ".", HOUR, 0, "you"),
    (HOST_ONLY, ".", 20 * MINUTE, 0, "you"),
]
HERE_LISTED = {HERE_ONLY: 1, BOTH: 2}
HOST_LISTED = {HOST_RAN: 1, HOST_ONLY: 1, BOTH: 3, HOST_KEEPS: 1}
Window = LocalWindow | RemoteWindow


class Scene:
    """A remote window B on the host, both history files filled and one command run in B's shell. With `local`, B is
    opened from a local window A, whose server has this machine's file open; without, B stands alone and
    this machine's file is made beforehand. `hide`: a folder B sees empty, in a mount of its own."""

    def __init__(
        self, suite: Suite, local: bool = True, there: list[Row] | None = None, hide: Path | None = None
    ) -> None:
        host = self.host = suite.host
        self.there = host.home / ".local/share/boltty/history.sqlite3"
        if local:
            self.a = suite.local()
            self.here = self.a.work / "data/boltty/history.sqlite3"
            need_value(wait(self.here.exists, 15), "this machine's history file")
            time.sleep(1)
            add_rows(self.here, self.a.work / "home", HERE_ROWS)
            self.b = suite.remote(self.a)
        else:
            # The host's server first: its empty file is the pattern for this machine's.
            Remote(host).close()
            self._host_file()
            self.here = host.client_home / ".local/share/boltty/history.sqlite3"
            self._make_here()
            self.b = self._alone(suite, hide)
        need_value(wait(self.b.connected, 20), "B connected to gate")
        self._host_file()
        add_rows(self.there, host.home, HOST_ROWS if there is None else there)
        need_value(wait(lambda: at_prompt(self.b), 20), "a prompt in B")
        time.sleep(1)
        self.run(HOST_RAN)

    def _host_file(self) -> None:
        need_value(wait(self.there.exists, 15), "the host's history file")
        time.sleep(1)

    def _make_here(self) -> None:
        self.here.parent.mkdir(mode=0o700, parents=True)
        source = sqlite3.connect(f"file:{self.there}?mode=ro", uri=True)
        copy = sqlite3.connect(self.here)
        source.backup(copy)
        source.close()
        copy.close()
        self.here.chmod(0o600)
        add_rows(self.here, self.host.client_home, HERE_ROWS)
        need_value(beside(self.here) == [], f"a closed history file, not {beside(self.here)}")

    def _alone(self, suite: Suite, hide: Path | None) -> RemoteWindow:
        config = self.host.client_home / ".config/boltty"
        config.mkdir(mode=0o700, parents=True)
        write(config / "config.xml", {"tab_style": "vertical"})
        mark_logo_shown(str(self.host.client_home / ".local/state"))
        folder = suite.work / f"alone-{self.host.work.name}"
        if hide:
            empty = folder / "empty"
            empty.mkdir(parents=True)
            stand_in = folder / "bin/boltty"
            stand_in.parent.mkdir()
            # exec keeps one process, which the window is found by; setpriv drops what the mount needed.
            drop = "exec setpriv --inh-caps=-all --ambient-caps=-all"
            inner = f"mount --bind '{empty}' '{hide}' && {drop} '{suite.app}' "
            stand_in.write_text(
                "#!/bin/sh\n"
                f"exec unshare --user --map-current-user --keep-caps --mount sh -c \"{inner}\\\"\\$@\\\"\" sh \"$@\"\n",
                encoding="utf-8",
            )
            stand_in.chmod(0o700)
        cli, window = cli_window(suite, folder, "connect", "gate")
        if not window:
            cli.kill()
        return need_value(window, f"the remote window ({getattr(cli, 'said', '')})")

    def run(self, command: str) -> None:
        """Types `command` into B's input, runs it and waits until the host has saved it."""
        self.b.front()
        self.b.type(command)
        need_value(wait(lambda: command_input(self.b).get("text") == command, 5), f"{command!r} in B's input")
        self.b.key("Return")
        need_value(
            wait(lambda: any(row[0] == command for row in saved(self.there)), 10), f"the host saved {command!r}"
        )
        need_value(wait(lambda: at_prompt(self.b), 10), "B's next prompt")


def beside(path: Path) -> list[str]:
    """The files SQLite keeps beside an open database."""
    return [other.name for other in (Path(f"{path}{end}") for end in ("-wal", "-shm", "-journal")) if other.exists()]


def command_input(win: Window) -> dict:
    return landmark_lines(win).get(("command-input", 0)) or {}


def at_prompt(win: Window) -> bool:
    now = command_input(win)
    return now.get("takes_keys") is True and now.get("aside") is None


def panel(win: Window) -> dict:
    return shown(win, "history-panel") or {}


def rows(win: Window) -> list[dict]:
    """The rows drawn now, the newest (beside the field) first."""
    lines = [shown(win, name, index) for name, index in sorted(landmark_lines(win)) if name == "history-row"]
    return [line for line in lines if line]


def listed(win: Window) -> dict[str, int]:
    """Each listed command with its number of runs."""
    return {row["command"]: row["times"] for row in rows(win)}


def open_panel(win: Window) -> None:
    win.front() if isinstance(win, RemoteWindow) else raise_window(win)
    win.key("ctrl+r")
    need_value(wait(lambda: panel(win).get("loaded"), 10), "the history panel")
    time.sleep(0.8)


def raise_window(win: LocalWindow) -> None:
    win.x("windowraise", win.wid)
    win.focus_window()


def report(show: bool, check: str, win: Window) -> None:
    if show:
        found = [f"{row['command'][:60]} x{row['times']} in {row['folder'][:60]}" for row in rows(win)]
        detail = str(panel(win).get("detail"))[:200]
        print(f"seen {check}: {found}; note {panel(win).get('note')!r}; {detail!r}", flush=True)


def choose(win: Window, command: str) -> None:
    """Searches for `command`, so that it is the selected row."""
    win.type(command.split()[-1])
    need_value(wait(lambda: list(listed(win)) == [command], 5), f"only {command!r} listed, not {listed(win)}")


def delete(win: Window, expect: Expect, count: int | None = None, says: str | None = None) -> None:
    """Shift+Delete twice on the selected row: `count` runs asked about first, `says` in the panel after."""
    win.key("shift+Delete")
    # A remote window asks its host first, and a press before the question shows does nothing. A host that cannot
    # answer is said at the first press already, after one request's 10 s at most.
    wait(lambda: str(panel(win).get("detail")).startswith(("Delete ", "Not deleted")), 12)
    if count is not None:
        words = f"Delete all {count} saved runs of this command?"
        expect.that(words in str(panel(win).get("detail")), f"the question: {panel(win).get('detail')!r}")
    time.sleep(0.5)
    win.key("shift+Delete")
    if says is None:
        time.sleep(2)
        return
    wait(lambda: says in str(panel(win).get("detail")), 12)
    expect.that(says in str(panel(win).get("detail")), f"after Shift+Delete twice: {panel(win).get('detail')!r}")


def notes(win: Window, expect: Expect, want: str, seconds: float) -> None:
    wait(lambda: panel(win).get("note") == want, seconds)
    expect.equal("the note", panel(win).get("note"), want)


def none_of_here(win: Window, expect: Expect) -> None:
    """Nothing of this machine's file is listed: not its own command, not its count of the shared one."""
    got = listed(win)
    expect.that(HERE_ONLY not in got and got.get(BOTH) != HERE_LISTED[BOTH], f"this machine's history listed: {got}")


def rh1(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite)
    open_panel(scene.b)
    report(show, "RH1", scene.b)
    expect.equal("the remote window lists", listed(scene.b), HOST_LISTED)
    expect.equal("its note", panel(scene.b).get("note"), None)


def rh2(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite)
    here, there = saved(scene.here), saved(scene.there)
    open_panel(scene.b)
    choose(scene.b, BOTH)
    delete(scene.b, expect, 3)
    report(show, "RH2", scene.b)
    after_here, after_there = saved(scene.here), saved(scene.there)
    if show:
        print(f"seen RH2: this machine's file {here} -> {after_here}; the host's {there} -> {after_there}", flush=True)
    expect.equal("this machine's file", after_here, here)
    expect.equal("the host's file", after_there, [row for row in there if row[0] != BOTH])
    for path in (scene.there, Path(f"{scene.there}-wal")):
        expect.that(not path.exists() or BOTH_WORD not in path.read_bytes(), f"the text is still in {path.name}")
    expect.that(BOTH not in listed(scene.b), "the panel still lists the deleted command")


def rh3(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite)
    here, there = saved(scene.here), saved(scene.there)
    open_panel(scene.a)
    report(show, "RH3", scene.a)
    expect.equal("the local window lists", listed(scene.a), HERE_LISTED)
    choose(scene.a, BOTH)
    delete(scene.a, expect, 2)
    expect.equal("this machine's file", saved(scene.here), [row for row in here if row[0] != BOTH])
    expect.equal("the host's file", saved(scene.there), there)


def rh4(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite)
    here, there = saved(scene.here), saved(scene.there)
    # The command input asks for the host's saved commands by itself; an older server's no must not be told.
    time.sleep(5)
    told = shown(scene.b, "notice")
    expect.that(not told, f"with nothing touched the window says {told}")
    expect.that(not command_input(scene.b).get("saved"), "the input counts an older server's history as read")
    open_panel(scene.b)
    report(show, "RH4", scene.b)
    expect.that(set(listed(scene.b)) <= {HOST_RAN}, f"the remote window lists {listed(scene.b)}")
    notes(scene.b, expect, OLD_NOTE, 5)
    if HOST_RAN in listed(scene.b):
        choose(scene.b, HOST_RAN)
        delete(scene.b, expect, says=OLD_DELETE)
    expect.equal("this machine's file", saved(scene.here), here)
    expect.equal("the host's file", saved(scene.there), there)


def rh5(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite)
    here, there = saved(scene.here), saved(scene.there)
    open_panel(scene.b)
    choose(scene.b, BOTH)
    scene.host.link_down()
    try:
        need_value(wait(lambda: shown(scene.b, "link-banner"), 10), "the lost link said")
        delete(scene.b, expect, says=LOST_DELETE)
        expect.equal("this machine's file", saved(scene.here), here)
        expect.equal("the host's file", saved(scene.there), there)
        for _ in range(2):  # the delete question, if it still stands, takes the first Esc
            if panel(scene.b):
                scene.b.key("Escape")
                time.sleep(0.5)
        scene.b.key("ctrl+r")
        notes(scene.b, expect, LOST_NOTE, 20)
        report(show, "RH5", scene.b)
        none_of_here(scene.b, expect)
    finally:
        scene.host.link_up()


def rh6(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite)
    remote = Remote(scene.host)
    server = remote.pid()
    remote.close()
    program = Path(f"/proc/{server}/exe").resolve()
    need_value(suite.work in program.parents, f"a server of this run's own, not {program}")
    os.kill(server, signal.SIGSTOP)
    try:
        scene.b.key("ctrl+r")
        notes(scene.b, expect, LOST_NOTE, 20)
        report(show, "RH6", scene.b)
        none_of_here(scene.b, expect)
    finally:
        os.kill(server, signal.SIGCONT)


def rh7(suite: Suite, expect: Expect, show: bool) -> None:
    scene = Scene(suite, local=False)
    before = scene.here.read_bytes()
    log = suite.work / "opened.txt"
    with log.open("wb") as stream:
        watcher = subprocess.Popen(
            ["inotifywait", "-m", "-q", "--format", "%f %e", str(scene.here.parent)], stdout=stream
        )
    try:
        time.sleep(1)
        open_panel(scene.b)
        report(show, "RH7", scene.b)
        choose(scene.b, BOTH)
        delete(scene.b, expect, 3)
        scene.b.key("Escape")
        time.sleep(0.5)
        scene.run("echo host-again-3w")
        open_panel(scene.b)
        time.sleep(1)
    finally:
        watcher.terminate()
        watcher.wait(5)
    touched = sorted({line for line in log.read_text().splitlines() if line.startswith("history")})
    expect.equal("what happened to this machine's file", touched, [])
    expect.that(scene.here.read_bytes() == before, "this machine's file changed")
    expect.equal("files beside it", beside(scene.here), [])
    expect.that(BOTH not in [row[0] for row in saved(scene.there)], "the host kept the command")


def rh8(suite: Suite, expect: Expect, show: bool) -> None:
    home = suite.host.home
    make_repo(home / "R", "main")
    (home / "R/sub").mkdir()
    (home / "O").mkdir()
    scene = Scene(suite, local=False, there=REPO_ROWS, hide=home / "R")
    scene.run("cd ~/R")
    time.sleep(1)
    open_panel(scene.b)
    scene.b.type("repo-")
    wait(lambda: set(listed(scene.b)) == {REPO_IN, REPO_OUT}, 5)
    expect.equal("everywhere", sorted(listed(scene.b)), [REPO_IN, REPO_OUT])
    scene.b.key("alt+s")
    time.sleep(1)
    report(show, "RH8", scene.b)
    expect.equal("the scope after Alt+S", panel(scene.b).get("scope"), "This repository")
    expect.equal("the repository's commands", sorted(listed(scene.b)), [REPO_IN])


def run_of(command: str, ago: int, **other: object) -> dict:
    """A saved run as a server sends it."""
    run = {"command": command, "cwd": "/srv", "actor": "you", "started_at": int(time.time()) - 3600 - ago}
    return {**run, "exit_code": 0, "masked": False, "instance": "main", **other}


def size_of(run: dict) -> int:
    """What a run takes of the 16 MiB."""
    return sum(len(str(run.get(name) or "").encode()) for name in ("command", "cwd", "actor", "instance"))


def endless(count: int, most: int, wait_s: float = 0.0, letters: int = 0) -> Pages:
    """Pages of `count` runs, each command its own, with always a next one (up to `most` pages, so a run of this gate
    ends whatever the window does). Each takes `wait_s`; `letters` makes the commands that long."""

    def page(before: object) -> dict:
        time.sleep(wait_s)
        number = before[1] if isinstance(before, list) else 0
        runs = [run_of(f"echo {number * count + n}".ljust(letters, "x"), number * count + n) for n in range(count)]
        return {"runs": runs, "next": [0, number + 1] if number + 1 < most else None}

    return page


def in_turn(*pages: dict | tuple[str, str]) -> Pages:
    """The given answers one after another, the last again and again."""
    left = list(pages)
    return lambda before: left.pop(0) if len(left) > 1 else left[0]


def close_panel(win: Window) -> None:
    for _ in range(2):
        if panel(win):
            win.key("Escape")
            wait(lambda: not panel(win), 2)
    need_value(not panel(win), "the panel closed")


class Lying:
    """Scene with a stand-in that answers for the host's saved history."""

    def __init__(self, suite: Suite) -> None:
        self.scene = Scene(suite)
        self.b = self.scene.b
        remote = Remote(self.scene.host)
        self.own = remote.call(3, "history_runs", tab_ids=remote.tabs())["runs"]
        remote.close()
        need_value(len(self.own) == 1, f"one run of the window's own, not {len(self.own)}")
        self.server = StandIn(self.scene.host.run / "boltty/server.sock")

    def open(self, pages: Pages | None, seconds: float) -> float:
        """Opens the panel on `pages`; returns how long it took to load."""
        self.server.pages = pages
        self.server.calls.clear()
        self.b.front()
        started = time.monotonic()
        self.b.key("ctrl+r")
        need_value(wait(lambda: panel(self.b).get("loaded"), seconds), f"the panel loaded within {seconds:g} s")
        took = time.monotonic() - started
        time.sleep(0.5)
        return took

    def pages_asked(self) -> int:
        return self.server.asked("history_saved")


def only_newest(count: int) -> str:
    return f"Only the newest {count} commands saved on gate are listed."


def rh9(suite: Suite, expect: Expect, show: bool) -> None:
    lying = Lying(suite)
    win = lying.b
    try:
        took = lying.open(endless(1000, 300), 45)
        report(show, "RH9 many", win)
        expect.equal("many runs: the note", panel(win).get("note"), only_newest(100_000 - 1))
        expect.equal("many runs: the footer", panel(win).get("footer"), "100000 found")
        expect.that(took < 20, f"many runs: loaded after {took:.1f} s")
        close_panel(win)

        each = size_of(run_of("x" * 30_000, 0))
        fit = (16 * 1024 * 1024 - size_of(lying.own[0])) // each
        lying.open(endless(100, 20, letters=30_000), 45)
        report(show, "RH9 long", win)
        expect.equal("long runs: the note", panel(win).get("note"), only_newest(fit))
        close_panel(win)

        took = lying.open(endless(10, 25, wait_s=1.5), 45)
        report(show, "RH9 slow", win)
        expect.equal("slow pages: the note", panel(win).get("note"), only_newest(10 * lying.pages_asked()))
        expect.that(19 <= took <= 26, f"slow pages: loaded after {took:.1f} s")
        close_panel(win)

        odd = [
            run_of("echo folder-4096", 0, cwd="/" + "f" * 4095),
            run_of("echo folder-4097", 1, cwd="/" + "f" * 4096),
            run_of("echo actor-257", 2, actor="a" * 257),
            run_of("echo instance-257", 3, instance="i" * 257),
            run_of("echo actor-256", 4, actor="a" * 256),
        ]
        lying.open(in_turn({"runs": odd, "next": [0, 1]}), 20)
        # Alt+A lists what others than the user ran too.
        win.key("alt+a")
        time.sleep(0.5)
        report(show, "RH9 odd", win)
        want = {"echo folder-4096": 1, "echo actor-256": 1, HOST_RAN: 1}
        expect.equal("long names: listed", listed(win), want)
        expect.equal("long names: the note", panel(win).get("note"), only_newest(2))
        expect.equal("long names: pages asked", lying.pages_asked(), 1)
        win.key("alt+a")
        close_panel(win)

        three = [run_of(f"echo three-{n}", n) for n in range(3)]
        two = [run_of(f"echo two-{n}", 10 + n) for n in range(2)]
        lying.open(in_turn({"runs": three, "next": [0, 1]}, {"runs": [], "next": [0, 2]}), 20)
        expect.equal("an empty page: pages asked", lying.pages_asked(), 2)
        expect.equal("an empty page: the note", panel(win).get("note"), only_newest(3))
        close_panel(win)

        lying.open(in_turn({"runs": three, "next": [0, 1]}, {"runs": two, "next": [0, 1]}), 20)
        expect.equal("the same next: pages asked", lying.pages_asked(), 2)
        expect.equal("the same next: listed", set(listed(win)), {HOST_RAN, *(r["command"] for r in three + two)})
        expect.equal("the same next: the note", panel(win).get("note"), None)
        close_panel(win)

        lying.open(in_turn({"runs": [run_of("y" * 9 * 1024 * 1024, 0)], "next": None}), 20)
        expect.equal("9 MiB: the note", panel(win).get("note"), LOST_NOTE)
        expect.equal("9 MiB: listed", listed(win), {HOST_RAN: 1})
        close_panel(win)

        lying.open(in_turn(("history_failed", "r" * 5000)), 20)
        said = f"Saved history could not be read: {'r' * 200}…. Showing this window's commands."
        expect.equal("a long refusal: the note", panel(win).get("note"), said)
        close_panel(win)
        expect.that(win.connected(), "the window is no longer connected")
    finally:
        lying.server.close()


def rh10(suite: Suite, expect: Expect, show: bool) -> None:
    lying = Lying(suite)
    win, server = lying.b, lying.server
    ops = ("history_saved", "history_folders")
    many = [run_of(f"echo in-{n}", n, cwd=f"/srv/folder-{n}") for n in range(400)]
    try:
        for what, pages, folders_take, first, count in (
            ("slow pages", endless(10, 60, wait_s=1.0), 0.0, "history_saved", 2),
            ("slow folders", in_turn({"runs": many, "next": None}), 1.0, "history_folders", 1),
        ):
            server.pages, server.folders_take = pages, folders_take
            server.calls.clear()
            win.front()
            win.key("ctrl+r")
            need_value(wait(lambda first=first, count=count: server.asked(first) >= count, 10), f"{what}: asked")
            expect.that(not panel(win).get("loaded"), f"{what}: the panel had loaded before it was closed")
            close_panel(win)
            gone = time.monotonic()
            time.sleep(5.5)
            late = server.asked(*ops, after=gone + 0.5)
            if show:
                print(f"seen RH10 {what}: {len(server.calls)} questions, {late} after the close", flush=True)
            expect.equal(f"{what}: questions after the panel closed", late, 0)
        server.folders_take = 0.0
        lying.open(None, 15)
        expect.equal("opened again, the panel lists", listed(win), HOST_LISTED)
        expect.equal("its note", panel(win).get("note"), None)
    finally:
        server.close()


CHECKS: list[tuple[str, str, Callable[[Suite, Expect, bool], None]]] = [
    ("RH1", "remote-lists-host", rh1),
    ("RH2", "remote-deletes-host", rh2),
    ("RH3", "local-unchanged", rh3),
    ("RH4", "older-server", rh4),
    ("RH5", "link-lost", rh5),
    ("RH6", "no-answer", rh6),
    ("RH7", "file-untouched", rh7),
    ("RH8", "repository-by-host", rh8),
    ("RH9", "host-has-limits", rh9),
    ("RH10", "closed-stops", rh10),
]


def new_host(suite: Suite, name: str, server: Path) -> Host:
    """A host with an empty home, whose login shell is bash whatever the account's is."""
    host = Host(suite.work / name, server, suite.fault)
    forced = host.work / "forced.sh"
    forced.write_text(forced.read_text().replace("env -i ", "env -i 'SHELL=/bin/bash' ", 1), encoding="utf-8")
    host.client_path = f"{suite.pin_bin}:{host.client_path}"
    return host

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "remote-history-local-list": ("RH1", "RH2", "RH4", "RH5", "RH6", "RH7", "RH8"),
    "remote-history-local-delete": ("RH2", "RH4", "RH5", "RH7"),
    "remote-history-old-silent": ("RH4",),
    "remote-history-lost-silent": ("RH5", "RH6"),
    "remote-history-lost-local": ("RH5", "RH6"),
    "remote-history-local-repository": ("RH8",),
    "remote-history-endless": ("RH9",),
    "remote-history-reads-on": ("RH10",),
    "history-delete-one-run": ("RH2", "RH3", "RH7"),
}


def main() -> int:
    parser = argparse.ArgumentParser(description="The remote history gate.")
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--old-server", type=Path, required=True)
    parser.add_argument("--fault")
    parser.add_argument("--only", default="")
    parser.add_argument("--show", action="store_true")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if unknown := {name.strip() for name in args.only.split(",") if name.strip()} - {number for number, _, _ in CHECKS}:
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    args.server = args.cli = None
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    # A stopped run still ends what it started: SIGTERM becomes an ordinary exit, so the cleanup below runs.
    signal.signal(signal.SIGTERM, lambda number, frame: sys.exit(143))
    only = {name.strip() for name in args.only.split(",") if name.strip()}
    suite = Suite(args)
    hosts = [suite.host]
    try:
        old = pin_binaries([args.old_server], suite.work / "pin-old")[0]
        for number, name, check in CHECKS:
            if only and number not in only:
                continue
            # Its own host each time, so no check meets another's history.
            suite.host = new_host(suite, f"h{number[2:]}", old if number == "RH4" else suite.server)
            hosts.append(suite.host)
            suite.run(number, name, lambda s, e, check=check: check(s, e, args.show))
    finally:
        for host in hosts[:-1]:
            host.close()
        suite.close()
    failed = [number for number, ok in suite.results.items() if not ok]
    if failed or not suite.results:
        print(f"{GATE}: FAIL {' '.join(failed) or 'nothing ran'}", flush=True)
        return 1
    print(f"{GATE}: PASS", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
