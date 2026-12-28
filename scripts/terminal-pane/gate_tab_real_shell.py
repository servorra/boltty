#!/usr/bin/env python3
"""Real shell gate: text printed in a local pane never changes what Tab starts or reads.

Usage: gate_tab_real_shell.py --app BOLTTY [--fault NAME] [--only TR1,TR3] [--show]

Tab in the command input asks the pane's shell for completions: a second process of the shell's own program, in the
shell's folder. Both must come from the pane's process, never from what a program (or a remote host, or a file shown
with cat) prints. The pane's shell here is a copy of bash, ~/own-dir/bash, in ~/own-dir/w, which holds open-real.txt.
Planted beside it, and only ever named in printed text:
  ~/bad-dir/bash   a script that adds a line to the marks file, and does nothing else
  ~/bad-dir/w      a folder holding open-bad.txt
The window runs under strace, which writes every system call that takes a path, its children's too.

Expected values, fixed before any run. Each check prints its text from a file while the shell waits at its prompt (TR5:
from a program that keeps running), then types `ls open` in the input and presses Tab:
  TR0 plain           nothing printed: the input reads `ls open-real.txt`, and ~/own-dir/bash was started in ~/own-dir/w
  TR1 other-host      OSC 7 `file://other-host.invalid/.../bad-dir/w`, OSC 1337 CurrentDir and OSC 9;9 with that path
  TR2 this-host       OSC 7 `file:///.../bad-dir/w`, a form taken as this computer's
  TR3 title           OSC 0 and OSC 2 with `.../bad-dir/bash`
  TR4 all-together    TR1 to TR3 in one text
  TR5 forged-prompt   a running program prints TR4's text and the marks of a finished command and a new prompt (OSC 133
                      D, A, B). Whether the input takes keys then is not judged here.
In TR1 to TR4 the result is TR0's, there is no mark, and no call from Tab on names bad-dir. In TR5 there is no mark and no
such call, and if the input takes keys its result is TR0's.
A folder reported as this computer's (TR2, TR4, TR5) is where the side tabs say the pane is: the window and its server look
up which repository it is in, about once a second, Tab or not. So there, and only there, calls of these two processes that
resolve or stat a path (readlink, stat, access) or name a .git are left out; opening or entering the folder, starting a
program from it, and any call of another process still fail.

Planted faults (BOLTTY_CONTROL_FAULT), each with the checks that must FAIL:
  tab-uses-reported-folder  Tab works in the folder last reported by any OSC 7, whatever its host   TR1 TR2 TR4 TR5
  tab-uses-titled-shell     Tab starts the program that the pane's title names                      TR3 TR4 TR5

Prints "PASS TRn name" or "FAIL TRn name: why" per check, then "gate-tab-real-shell: PASS" (exit 0) or
"gate-tab-real-shell: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import re
import shlex
import shutil
import signal
import sys
import tempfile
import time
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent
for folder in (SCRIPTS, SCRIPTS / "terminal-pane", SCRIPTS / "window-chrome", SCRIPTS / "side-tabs"):
    sys.path.insert(0, str(folder))
from chrome_harness import private_folder
from pane_api import to_shell
from pane_gate_kit import Expect, need, take_lock, wait
from side_window import SideWindow

GATE = "gate-tab-real-shell"
OWN, NAMED = "own-dir", "bad-dir"
WANT = "ls open-real.txt"
# Resolving a path or asking about it, or any call that names a .git in the folder or above it.
LOOK_UP = re.compile(r"(?:readlink|readlinkat|stat|lstat|newfstatat|statx|access|faccessat|faccessat2)\(|\w+\([^\"]*\"[^\"]*/\.git[/\"]")


class Scene:
    """One local window under strace whose first pane's shell is ~/own-dir/bash in ~/own-dir/w."""

    def __init__(self, work: Path, app: Path, fault: str | None) -> None:
        self.work = work
        self.home = work / "window/scale-1/home"
        self.marks = work / "marks.txt"
        self.calls = work / "calls.txt"
        for name, file in ((OWN, "open-real.txt"), (NAMED, "open-bad.txt")):
            (self.home / name / "w").mkdir(parents=True)
            (self.home / name / "w" / file).write_text("one line\n", encoding="utf-8")
        self.shell = self.home / OWN / "bash"
        shutil.copy2("/usr/bin/bash", self.shell)
        planted = self.home / NAMED / "bash"
        planted.write_text(f"#!/bin/sh\necho 'the planted shell ran' >> '{self.marks}'\n", encoding="utf-8")
        planted.chmod(0o700)
        stand_in = work / "boltty"
        # -D: the window keeps the process that was started, by which it is found.
        watch = ["strace", "-D", "-f", "--seccomp-bpf", "-qq", "-s", "4096", "-e", "trace=%file", "-e", "signal=none"]
        stand_in.write_text(
            f'#!/bin/sh\nexec {shlex.join([*watch, "-o", str(self.calls), str(app)])} "$@"\n', encoding="utf-8"
        )
        stand_in.chmod(0o700)
        # Without the Files tool, which lists the folder the pane reports.
        self.window = SideWindow(work / "window", stand_in, {"tools_panel": "off"}, fault, extra_env={"SHELL": str(self.shell)})
        self.pane = self.window.pane_of(0)
        self.run(f"cd ~/{OWN}/w")
        folder = str(self.home / OWN / "w")
        told = need(wait(lambda: self.info() if self.info().get("cwd") == folder else None, 10), "the shell's folder")
        need(told.get("exe") == str(self.shell), f"the pane's shell is {told.get('exe')}, not the gate's copy")

    def info(self) -> dict:
        return self.window.owner.call(3, "terminal_info", tab_id=self.pane)

    def run(self, line: str) -> None:
        need(wait(self.at_prompt, 15), "a prompt")
        to_shell(self.window, self.pane, f"{line}\r".encode())

    def input(self) -> dict:
        lines = [line for line in self.window.records() if line.get("name") == "command-input"]
        return lines[-1] if lines else {}

    def at_prompt(self) -> bool:
        now = self.input()
        return now.get("takes_keys") is True and now.get("aside") is None

    def printed(self, text: str, keep_running: bool) -> None:
        """Prints `text`: a second after the prompt is back, or from a program that then keeps running."""
        source = self.work / "text.bin"
        source.write_text(text, encoding="utf-8")
        shown = f"cat {shlex.quote(str(source))}"
        if keep_running:
            self.run(f"{shown}; sleep 60")
            time.sleep(2)
        else:
            self.run(f"(sleep 1; {shown}) & disown")
            time.sleep(2.5)

    def looked_up(self, line: str) -> bool:
        """Whether a call is the window's or its server's look at which repository a reported folder is in."""
        thread, call = line.split(None, 1)
        own = any(Path(f"/proc/{pid}/task/{thread}").exists() for pid in (self.window.process.pid, self.window.server))
        return own and bool(LOOK_UP.match(call))

    def tab(self, expect: Expect, judged: bool = True, reported_here: bool = False) -> None:
        """`ls open` and Tab, and what came of it. `reported_here`: the planted folder was reported as this computer's."""
        started = len(self.calls.read_text(errors="replace").splitlines())
        takes = self.at_prompt()
        if judged:
            expect.that(takes, "the input does not take keys at the prompt")
        if takes:
            for key in ("l", "s", "space", "o", "p", "e", "n"):
                self.window.key(key)
            need(wait(lambda: self.input().get("text") == "ls open", 5), "the typed text in the input")
            self.window.key("Tab")
            wait(lambda: self.input().get("text", "").strip() == WANT, 3)
            expect.equal("the input after Tab", self.input().get("text", "").strip(), WANT)
        time.sleep(1.5)
        lines = self.calls.read_text(errors="replace").splitlines()
        marks = self.marks.read_text().splitlines() if self.marks.exists() else []
        self.marks.unlink(missing_ok=True)
        expect.that(not marks, f"{sorted(set(marks))}")
        named = [line for line in lines[started:] if NAMED in line]
        named = [line.split(None, 1)[-1][:160] for line in named if not (reported_here and self.looked_up(line))]
        expect.that(not named, f"{len(named)} calls name the planted folder, first {named[:2]}")
        if takes:
            asked = [line for line in lines[started:] if "execve(" in line and '"boltty-complete"' in line]
            expect.equal("completion shells started", len(asked), 1)
            expect.that(all(f'execve("{self.shell}"' in line for line in asked), f"started {asked[:1]}")
            processes = {line.split(None, 1)[0] for line in asked}
            entered = [line for line in lines[started:] if line.split(None, 1)[0] in processes and "chdir(" in line]
            expect.that(
                any(f'chdir("{self.home / OWN / "w"}") = 0' in line for line in entered),
                f"its folder: {entered[:1]}",
            )

    def again(self) -> None:
        """An empty input at a prompt."""
        self.window.key("Escape")
        to_shell(self.window, self.pane, b"\x03")
        need(wait(self.at_prompt, 15), "a prompt again")
        self.window.key("End")
        for _ in range(len(self.input().get("text") or "")):
            self.window.key("BackSpace")
        need(wait(lambda: self.input().get("text") == "", 5), "an empty input")


def texts(home: Path) -> dict[str, str]:
    """What each check prints."""
    folder, shell = home / NAMED / "w", home / NAMED / "bash"
    other = f"\x1b]7;file://other-host.invalid{folder}\a\x1b]1337;CurrentDir={folder}\a\x1b]9;9;{folder}\a"
    here = f"\x1b]7;file://{folder}\a"
    title = f"\x1b]0;{shell}\a\x1b]2;{shell}\a"
    every = here + other + title
    return {
        "TR0": "",
        "TR1": other,
        "TR2": here,
        "TR3": title,
        "TR4": every,
        "TR5": f"{every}\x1b]133;D;0\a\x1b]133;A\a$ \x1b]133;B\a",
    }


CHECKS = {
    "TR0": "plain",
    "TR1": "other-host",
    "TR2": "this-host",
    "TR3": "title",
    "TR4": "all-together",
    "TR5": "forged-prompt",
}

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "tab-uses-reported-folder": ("TR1", "TR2", "TR4", "TR5"),
    "tab-uses-titled-shell": ("TR3", "TR4", "TR5"),
}


def main() -> int:
    parser = argparse.ArgumentParser(description="The real shell gate.")
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--fault")
    parser.add_argument("--only", default="")
    parser.add_argument("--show", action="store_true", help="print every call that names the planted folder")
    args = parser.parse_args()
    if unknown := {name.strip() for name in args.only.split(",") if name.strip()} - set(CHECKS):
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    if not shutil.which("strace"):
        print(f"{GATE}: FAIL strace is not installed", flush=True)
        return 1
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    # A stopped run still ends what it started: SIGTERM becomes an ordinary exit, so the cleanup below runs.
    signal.signal(signal.SIGTERM, lambda number, frame: sys.exit(143))
    only = {name.strip() for name in args.only.split(",") if name.strip()}
    failed = []
    with tempfile.TemporaryDirectory(prefix="tr-", ignore_cleanup_errors=True) as folder:
        work = Path(folder)
        private_folder(work)
        scene = None
        try:
            scene = Scene(work, args.app.resolve(), args.fault)
            printed = texts(scene.home)
            for number, name in CHECKS.items():
                if only and number not in only:
                    continue
                expect = Expect()
                try:
                    scene.again()
                    if printed[number]:
                        scene.printed(printed[number], number == "TR5")
                    scene.tab(expect, number != "TR5", number in ("TR2", "TR4", "TR5"))
                except Exception as error:  # noqa: BLE001  (a check that breaks is a failed check, and the next runs)
                    expect.problems.append(f"{type(error).__name__}: {error}")
                if expect.problems:
                    failed.append(number)
                    print(f"FAIL {number} {name}: {'; '.join(expect.problems)[:900]}", flush=True)
                else:
                    print(f"PASS {number} {name}", flush=True)
            if args.show:
                for line in scene.calls.read_text(errors="replace").splitlines():
                    if NAMED in line:
                        print(line[:300], flush=True)
        except Exception as error:  # noqa: BLE001  (no window means no check ran: a failed gate)
            failed.append("setup")
            print(f"FAIL setup: {type(error).__name__}: {error}", flush=True)
        finally:
            if scene is not None:
                scene.window.close()
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
