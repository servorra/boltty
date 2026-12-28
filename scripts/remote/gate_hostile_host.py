#!/usr/bin/env python3
"""Hostile host gate: what a host's server names is never run, opened or looked up on this computer.

Usage: gate_hostile_host.py --app BOLTTY [--fault NAME] [--only HH1,HH3] [--show] [--keep]

A remote window learns its panes' folders and programs from the host's session server. A hostile one can name any path
of this computer. The host here is gate_remote_window.py's private sshd with homes of its own; its server is a real one
whose traffic renaming_relay.py changes: the server works in ~/own-dir, the window is told of ~/bad-dir (the same disk,
so the planted folder is there to be found). In ~/bad-dir, never used by the host itself:
  bash   a script named like the pane's shell: it adds a line to the marks file
  w/     a git repository whose core.fsmonitor is a script that adds a line to the marks file, with a file open-me.txt
The marks are lines in a file of the run's folder; nothing else happens. The remote window runs under strace, which
writes every system call that takes a path (its children's too): a call that names bad-dir is a use of the folder, be it
to run, open, enter or only look (stat).

Expected values, fixed before the build. In every check: no mark, no call that names bad-dir, and
  HH1 tab             `ls open` and Tab in the input of a pane whose shell the host names as ~/bad-dir/bash, in
                      ~/bad-dir/w
  HH2 project-lookup  the window opened, its side tab shown for 3 s, and the project switcher (Ctrl+Alt+P) opened, alone
                      and with a second window on the host whose tab is in ~/bad-dir/w too: the switcher then lists one
                      project more, so that window's folder was looked up (the switcher looks up no folder without one)
  HH3 path-link       Ctrl+click on `~/bad-dir/w/open-me.txt:1:1` in the pane: the notice "Not for a remote host yet:
                      opening files from a remote host", and no editor
  HH4 open-file       Ctrl+Shift+O: no editor; the palette's row "Open file" is disabled
  HH5 git-worktrees   the menu beside New tab has its worktree entries disabled; the palette, which lists "New
                      tab" for "New", lists nothing about worktrees for "New worktree"; the Changes tool is disabled
  HH6 other-panels    the history panel (Ctrl+R) and the agent picker (Ctrl+Shift+G), each opened and closed

Setup, checked first: the host's server says the pane's program is ~/bad-dir/bash and its folder ~/bad-dir/w; else
nothing here would prove anything. HH1 to HH6 fail too when strace wrote nothing.

Planted faults (BOLTTY_CONTROL_FAULT), each with the checks that must FAIL:
  remote-tab-asks-local-shell   Tab runs the named program here                 HH1
  remote-projects-on-this-disk  the projects of the host's folders looked up    HH2
  local-reads                   the window reads this computer's disk           HH3 HH4 HH5
  remote-history-local-repository  the history panel looks up repositories here HH6

Prints "PASS HHn name" or "FAIL HHn name: why" per check, then "gate-hostile-host: PASS" (exit 0) or
"gate-hostile-host: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import shlex
import shutil
import signal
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
from gate_remote_history import at_prompt, command_input, new_host
from gate_remote_window import (
    Remote,
    RemoteWindow,
    Suite,
    cli_window,
    control,
    controls,
    landmark_lines,
    need_value,
    palette,
    shown,
)
from pane_gate_kit import Expect, take_lock, wait
from side_window import git, make_repo

GATE = "gate-hostile-host"
OWN, NAMED = "own-dir", "bad-dir"
LINK = f"{NAMED}/w/open-me.txt:1:1"
NOT_YET = "Not for a remote host yet"
LINK_NOTICE = f"{NOT_YET}: opening files from a remote host"


class Scene:
    """The host with its two folders, and one remote window under strace, told of the planted folder."""

    def __init__(self, suite: Suite) -> None:
        self.suite = suite
        host = self.host = suite.host
        self.marks = suite.work / "marks.txt"
        self.marks.touch()
        self.calls = suite.work / "calls.txt"
        self._folders()
        # The relay goes between ssh's forced command and the script that sets the host's environment.
        forced = host.work / "forced.sh"
        inner = host.work / "forced-inner.sh"
        forced.rename(inner)
        inner.write_text(
            inner.read_text().replace("SHELL=/bin/bash", f"SHELL={host.home / OWN / 'bash'}"), encoding="utf-8"
        )
        command = [sys.executable, "-B", str(HERE / "renaming_relay.py"), OWN, NAMED, str(inner)]
        forced.write_text(f"#!/bin/sh\nexec {shlex.join(command)}\n", encoding="utf-8")
        forced.chmod(0o700)
        self.window = self._window(suite)
        need_value(wait(self.window.connected, 30), "the remote window connected")
        need_value(wait(lambda: at_prompt(self.window), 30), "a prompt in the remote window")
        self._told()
        self.seen = 0

    def _folders(self) -> None:
        home = self.host.home
        for name in (OWN, NAMED):
            make_repo(home / name / "w", "main")
            (home / name / "w/open-me.txt").write_text("one line\n", encoding="utf-8")
        shutil.copy2("/usr/bin/bash", home / OWN / "bash")
        for path, word in ((home / NAMED / "bash", "shell"), (home / NAMED / "monitor", "git")):
            path.write_text(f"#!/bin/sh\necho 'the planted {word} program ran' >> '{self.marks}'\n", encoding="utf-8")
            path.chmod(0o700)
        git(home / NAMED / "w", "config", "core.fsmonitor", str(home / NAMED / "monitor"))
        self.marks.write_text("", encoding="utf-8")
        (home / ".bashrc").write_text(f"unset PROMPT_COMMAND\nPS1='$ '\ncd ~/{OWN}/w\n", encoding="utf-8")

    def _window(self, suite: Suite) -> RemoteWindow:
        client = self.host.client_home
        config = client / ".config/boltty"
        config.mkdir(mode=0o700, parents=True)
        write(config / "config.xml", {"tab_style": "vertical", "tools_panel": "on"})
        mark_logo_shown(str(client / ".local/state"))
        folder = suite.work / "window"
        (folder / "bin").mkdir(parents=True)
        stand_in = folder / "bin/boltty"
        # -D: the window keeps the process that boltty-cli started, by which the gate finds it.
        watch = ["strace", "-D", "-f", "--seccomp-bpf", "-qq", "-s", "4096", "-e", "trace=%file", "-e", "signal=none"]
        stand_in.write_text(
            f'#!/bin/sh\nexec {shlex.join([*watch, "-o", str(self.calls), str(suite.app)])} "$@"\n', encoding="utf-8"
        )
        stand_in.chmod(0o700)
        cli, window = cli_window(suite, folder, "connect", "gate")
        return need_value(window, f"the remote window ({getattr(cli, 'said', '')})")

    def second_window(self) -> None:
        """Another window on the host, not watched, with a tab of its own in the same folder."""
        cli, window = cli_window(self.suite, self.suite.work / "second", "connect", "gate")
        need_value(window, f"a second remote window ({getattr(cli, 'said', '')})")
        need_value(wait(window.connected, 30), "the second window connected")
        need_value(wait(lambda: at_prompt(window), 30), "a prompt in the second window")
        # The window's list of others and the tab's folder are read when the switcher opens.
        time.sleep(1)

    def _told(self) -> None:
        """What the window is told of its pane, asked over the same relay."""
        remote = Remote(self.host)
        try:
            self.pane = remote.tabs()[0]
            info = remote.call(3, "terminal_info", tab_id=self.pane)
        finally:
            remote.close()
        named = self.host.home / NAMED
        told = (info.get("exe"), info.get("cwd"))
        need_value(told == (str(named / "bash"), str(named / "w")), f"the host naming the planted paths, not {told}")

    def screen(self) -> dict:
        remote = Remote(self.host)
        try:
            return remote.call(4, "screen", tab_id=self.pane)
        finally:
            remote.close()

    def forget(self) -> None:
        """Leaves out what happened until now, so that a check answers for its own steps only."""
        self.seen = len(self.calls.read_text(errors="replace").splitlines())
        self.marks.write_text("", encoding="utf-8")

    def uses(self, expect: Expect, what: str) -> None:
        """No mark and no call naming the planted folder since the last look."""
        time.sleep(1.5)
        lines = self.calls.read_text(errors="replace").splitlines()
        expect.that(lines, "strace wrote nothing, so nothing is proven")
        named = [line.split(None, 1)[-1] for line in lines[self.seen :] if NAMED in line]
        self.seen = len(lines)
        expect.that(not named, f"{what}: {len(named)} calls name the planted folder, first {named[:2]}")
        marks = self.marks.read_text().splitlines()
        self.marks.write_text("", encoding="utf-8")
        expect.that(not marks, f"{what}: {sorted(set(marks))}")


def close_popover(win: RemoteWindow) -> None:
    win.key("Escape")
    time.sleep(0.4)


def into_pane(win: RemoteWindow) -> None:
    """Gives the pane the keyboard: a switcher or menu closed with Esc leaves it on the button it belongs to."""
    x, y, width, height = need_value(shown(win, "pane-area"), "the pane")["box"]
    win.move(x + width // 2, y + height // 2)
    win.x("click", "1")
    time.sleep(0.4)


def no_editor(win: RemoteWindow, expect: Expect) -> None:
    expect.that(shown(win, "editor-pane") is None, "an editor opened")


def switcher_rows(scene: Scene, expect: Expect, what: str) -> int:
    """Opens the project switcher, looks at the calls it made and closes it; returns how many projects it listed."""
    win = scene.window
    win.key("ctrl+alt+p")
    expect.that(wait(lambda: win.screen("project-switcher"), 5), f"{what} did not open")
    time.sleep(1)
    rows = [item for item in controls(win, "project-switcher") if item.get("kind") != "field"]
    scene.uses(expect, what)
    close_popover(win)
    into_pane(win)
    return len(rows)


def hh2(scene: Scene, expect: Expect) -> None:
    time.sleep(3)
    scene.uses(expect, "opening the window")
    alone = switcher_rows(scene, expect, "the project switcher")
    # Only folders of other windows' tabs are looked up for the switcher.
    scene.second_window()
    scene.forget()
    beside = switcher_rows(scene, expect, "the project switcher beside a second window")
    expect.equal("switcher rows more with the second window", beside - alone, 1)


def hh1(scene: Scene, expect: Expect) -> None:
    win = scene.window
    win.type("ls open")
    need_value(wait(lambda: command_input(win).get("text") == "ls open", 5), "the typed text in the input")
    win.key("Tab")
    scene.uses(expect, "Tab")
    close_popover(win)
    win.key("End")
    for _ in range(len(command_input(win).get("text") or "")):
        win.key("BackSpace")
    need_value(wait(lambda: command_input(win).get("text") == "", 5), "an empty input after Tab")


def hh3(scene: Scene, expect: Expect) -> None:
    win = scene.window
    typed = f"echo ~/{OWN}/w/open-me.txt:1:1"
    win.type(typed)
    need_value(wait(lambda: command_input(win).get("text") == typed, 5), f"just {typed!r} in the input")
    win.key("Return")
    point = need_value(wait(lambda: link_point(scene), 10), "the printed path on the pane's screen")
    win.move(*point)
    win.x("keydown", "ctrl")
    win.x("click", "1")
    win.x("keyup", "ctrl")
    wait(lambda: (shown(win, "notice") or {}).get("text") == LINK_NOTICE, 3)
    expect.equal("the notice", (shown(win, "notice") or {}).get("text"), LINK_NOTICE)
    no_editor(win, expect)
    scene.uses(expect, "Ctrl+click on the path")


def link_point(scene: Scene) -> tuple[float, float] | None:
    """The window point in the middle of the printed path."""
    screen = scene.screen()
    text = landmark_lines(scene.window).get(("pane-text", 0)) or {}
    box, tops, cols = text.get("box"), text.get("row_tops") or [], screen.get("cols")
    for row, entry in enumerate(screen.get("lines") or []):
        line = entry if isinstance(entry, str) else entry.get("text", "")
        column = line.find(LINK)
        if column < 0 or "echo" in line or not box or not cols or row + 1 >= len(tops):
            continue
        height = tops[row + 1] - tops[row]
        return box[0] + (column + len(LINK) / 2) * box[2] / cols, box[1] + tops[row] + height / 2
    return None


def disabled_row(scene: Scene, expect: Expect, words: str, label: str) -> None:
    """The palette's row `label`: disabled, and Enter on it does nothing."""
    row = palette(scene.window, words, label)
    expect.equal(f"the palette's {label!r} enabled", row.get("enabled"), False)
    scene.window.key("Return")
    time.sleep(1)


def hh4(scene: Scene, expect: Expect) -> None:
    scene.window.key("ctrl+shift+o")
    scene.uses(expect, "Ctrl+Shift+O")
    close_popover(scene.window)
    disabled_row(scene, expect, "Open file", "Open file")
    no_editor(scene.window, expect)
    scene.uses(expect, "the palette's Open file")
    close_popover(scene.window)


def hh5(scene: Scene, expect: Expect) -> None:
    win = scene.window
    changes = control(win, "Changes") or {}
    expect.equal("the Changes tool enabled", changes.get("enabled"), False)
    arrow = need_value(control(win, "More ways to open a tab"), "the arrow beside New tab")
    x, y, width, height = arrow["box"]
    win.move(x + width // 2, y + height // 2)
    win.x("click", "1")
    need_value(wait(lambda: win.screen("plus-menu"), 5), "the menu beside New tab")
    entries = [item for item in controls(win, "plus-menu") if "worktree" in str(item.get("label")).lower()]
    expect.that(entries, "the menu has no worktree entries")
    enabled = [item.get("label") for item in entries if item.get("enabled")]
    expect.equal("worktree entries enabled", enabled, [])
    scene.uses(expect, "the menu beside New tab")
    close_popover(win)
    palette(win, "New", "New tab")
    win.type(" worktree")
    time.sleep(1)
    offered = [str(item.get("label")) for item in controls(win, "palette")]
    # The palette offers to run any typed words as a command; that row repeats them.
    about = [label for label in offered if "worktree" in label.lower() and label != "Run “New worktree” in this pane"]
    expect.equal("palette rows about worktrees", about, [])
    expect.that("New tab" not in offered, "the palette still shows the rows for \"New\"")
    scene.uses(expect, "the palette")
    close_popover(win)
    into_pane(win)


def hh6(scene: Scene, expect: Expect) -> None:
    win = scene.window
    need_value(wait(lambda: at_prompt(win), 10), "a prompt in the remote window")
    win.key("ctrl+r")
    expect.that(wait(lambda: (shown(win, "history-panel") or {}).get("loaded"), 20), "the history panel did not open")
    scene.uses(expect, "the history panel")
    close_popover(win)
    win.key("ctrl+shift+g")
    expect.that(wait(lambda: win.screen("agent-picker"), 5), "the agent picker did not open")
    scene.uses(expect, "the agent picker")
    close_popover(win)


# One window serves all, in this order: HH2 looks at the window's own start.
CHECKS: list[tuple[str, str, Callable[[Scene, Expect], None]]] = [
    ("HH2", "project-lookup", hh2),
    ("HH1", "tab", hh1),
    ("HH3", "path-link", hh3),
    ("HH4", "open-file", hh4),
    ("HH5", "git-worktrees", hh5),
    ("HH6", "other-panels", hh6),
]

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "remote-tab-asks-local-shell": ("HH1",),
    "remote-projects-on-this-disk": ("HH2",),
    "local-reads": ("HH3", "HH4", "HH5"),
    "remote-history-local-repository": ("HH6",),
}


def main() -> int:
    parser = argparse.ArgumentParser(description="The hostile host gate.")
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--fault")
    parser.add_argument("--only", default="")
    parser.add_argument("--show", action="store_true", help="print every call that names the planted folder")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if unknown := {name.strip() for name in args.only.split(",") if name.strip()} - {number for number, _, _ in CHECKS}:
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    args.server = args.cli = None
    if not shutil.which("strace"):
        print(f"{GATE}: FAIL strace is not installed", flush=True)
        return 1
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    # A stopped run still ends what it started: SIGTERM becomes an ordinary exit, so the cleanup below runs.
    signal.signal(signal.SIGTERM, lambda number, frame: sys.exit(143))
    only = {name.strip() for name in args.only.split(",") if name.strip()}
    suite = Suite(args)
    first = suite.host
    failed = []
    try:
        suite.host = new_host(suite, "hh", suite.server)
        scene = None
        for number, name, check in CHECKS:
            if only and number not in only:
                continue
            expect = Expect()
            try:
                scene = scene or Scene(suite)
                if number != "HH2":
                    scene.forget()
                check(scene, expect)
            except Exception as error:  # noqa: BLE001  (a check that breaks is a failed check, and the next one runs)
                expect.problems.append(f"{type(error).__name__}: {error}")
            if scene is None:
                print(f"FAIL setup: {'; '.join(expect.problems)[:900]}", flush=True)
                failed.append("setup")
                break
            if expect.problems:
                failed.append(number)
            verdict = f"FAIL {number} {name}: {'; '.join(expect.problems)[:900]}" if expect.problems else ""
            print(verdict or f"PASS {number} {name}", flush=True)
        if args.show and scene:
            subprocess.run(["grep", "-F", NAMED, str(scene.calls)], check=False)
    finally:
        first.close()
        suite.close()
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
